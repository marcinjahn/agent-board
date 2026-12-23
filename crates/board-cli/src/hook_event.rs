//! Reducing the JSON a hook receives on stdin to the session event posted to the server, which
//! holds nothing private: of the free text in an input only what a tool call says it is for and
//! the subject of a created task are taken, each as one short line, of a command and its output
//! only the address of a pull request it opened or found open, and of a submitted prompt only
//! the delivery marks in it.

use std::io::Read;

use board_core::delivery_mark;
use board_core::session_event::{HookEvent, Line, SessionEvent};
use jiff::Timestamp;
use serde_json::{Map, Value};

use crate::{hook_input, pull_request_call};

/// How the prompt that reports a finished background task begins.
const TASK_REPORT_PREFIX: &str = "<task-notification>";
/// The tools whose finished call the board tells apart: each of them waits for the user.
const ASKING_TOOLS: [&str; 2] = ["AskUserQuestion", "ExitPlanMode"];
/// The tools whose calls say what they are for.
const DESCRIBED_TOOLS: [&str; 2] = ["Bash", "Agent"];

/// What one hook input tells the board.
#[derive(Debug, PartialEq, Eq)]
pub struct HookReport {
    /// The session the input is about.
    pub sid: String,
    /// The session's working directory, which registering it needs. Not part of the event.
    pub cwd: Option<String>,
    /// The event to post.
    pub event: SessionEvent,
}

/// Reads the hook input of the session called `name`, whose hook started at `at`. The working
/// directory is the input's, or else the one `current_dir` gives. `further_command` is the
/// command a hook entry of a further command names, `None` for any other entry.
///
/// `None` for input that is too long, is not a JSON object, or lacks a valid `session_id` or the
/// name of its event.
#[must_use]
pub fn read(
    stdin: impl Read,
    name: &str,
    further_command: Option<&str>,
    at: Timestamp,
    current_dir: impl FnOnce() -> Option<String>,
) -> Option<HookReport> {
    let mut fields = hook_input::read_fields(stdin)?;
    let sid = hook_input::valid_session_id(&mut fields)?;
    let event = reduce(&fields, name, further_command, at)?;
    let cwd = hook_input::working_directory(&mut fields, current_dir);
    Some(HookReport { sid, cwd, event })
}

fn reduce(
    fields: &Map<String, Value>,
    name: &str,
    further_command: Option<&str>,
    at: Timestamp,
) -> Option<SessionEvent> {
    let text = |field: &str| fields.get(field).and_then(Value::as_str);
    let mut event = SessionEvent::new(name, text("hook_event_name")?, at);
    event.agent_id = text("agent_id")
        .filter(|id| !id.is_empty())
        .map(str::to_owned);

    let tool = text("tool_name");
    match event.kind() {
        Some(HookEvent::PreToolUse) => {
            event.tool = tool.map(str::to_owned);
            if tool.is_some_and(|tool| DESCRIBED_TOOLS.contains(&tool)) {
                event.description = fields
                    .get("tool_input")
                    .and_then(|input| input.get("description"))
                    .and_then(Value::as_str)
                    .and_then(Line::new);
            }
        }
        Some(HookEvent::PermissionRequest) => event.tool = tool.map(str::to_owned),
        Some(HookEvent::PostToolUse) => {
            event.tool = tool
                .filter(|tool| ASKING_TOOLS.contains(tool))
                .map(str::to_owned);
            event.pull_request = pull_request_call::of_a_successful_call(fields, further_command);
        }
        Some(HookEvent::PostToolUseFailure) => {
            event.pull_request = pull_request_call::of_a_failed_call(fields, further_command);
        }
        Some(HookEvent::UserPromptSubmit) => {
            let prompt = text("prompt").unwrap_or_default();
            event.report = Some(prompt.starts_with(TASK_REPORT_PREFIX));
            event.marks = delivery_mark::find(prompt);
        }
        Some(HookEvent::Stop) => {
            event.background_running = Some(has_running_task(fields.get("background_tasks")));
        }
        Some(HookEvent::SessionStart) => event.source = text("source").map(str::to_owned),
        Some(HookEvent::TaskCreated) => {
            event.subject = text("task_subject").and_then(Line::new);
        }
        Some(
            HookEvent::SessionEnd
            | HookEvent::StopFailure
            | HookEvent::SubagentStop
            | HookEvent::Interrupt
            | HookEvent::Notification
            | HookEvent::TaskCompleted,
        )
        | None => {}
    }
    Some(event)
}

fn has_running_task(tasks: Option<&Value>) -> bool {
    tasks
        .and_then(Value::as_array)
        .is_some_and(|tasks| tasks.iter().any(|task| task["status"] == "running"))
}

#[cfg(test)]
mod tests {
    use board_core::session_event::LINE_MAX_CHARS;
    use serde_json::json;

    use super::*;

    const SID: &str = "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f";

    fn read_text(input: &str) -> Option<HookReport> {
        read(
            input.as_bytes(),
            "work",
            None,
            Timestamp::UNIX_EPOCH,
            || Some("/here".to_owned()),
        )
    }

    /// The event of `input`, which is given a session id.
    fn event_of(mut input: Value) -> SessionEvent {
        input["session_id"] = json!(SID);
        read_text(&input.to_string()).expect("a report").event
    }

    fn plain(event: &str) -> SessionEvent {
        SessionEvent::new("work", event, Timestamp::UNIX_EPOCH)
    }

    #[test]
    fn the_session_and_its_working_directory_stand_beside_the_event() {
        let input = json!({"session_id": SID, "cwd": "/work", "hook_event_name": "Interrupt"});

        assert_eq!(
            read_text(&input.to_string()),
            Some(HookReport {
                sid: SID.to_owned(),
                cwd: Some("/work".to_owned()),
                event: plain("Interrupt"),
            })
        );
    }

    #[test]
    fn an_event_needs_no_working_directory() {
        let input = json!({"session_id": SID, "hook_event_name": "Stop"}).to_string();

        let report = read(
            input.as_bytes(),
            "work",
            None,
            Timestamp::UNIX_EPOCH,
            || None,
        );

        assert_eq!(report.expect("a report").cwd, None);
    }

    #[test]
    fn only_a_prompt_that_begins_with_the_notification_is_a_report() {
        for (prompt, report) in [
            (json!("<task-notification>\n<task-id>1</task-id>"), true),
            (json!("what is a <task-notification>?"), false),
            (json!(" <task-notification>"), false),
            (json!(null), false),
        ] {
            let event = event_of(json!({"hook_event_name": "UserPromptSubmit", "prompt": prompt}));

            assert_eq!(event.report, Some(report), "{prompt}");
        }
    }

    #[test]
    fn a_stop_says_whether_a_background_task_still_runs() {
        for (tasks, running) in [
            (
                json!([{"status": "completed"}, {"status": "failed"}]),
                false,
            ),
            (
                json!([{"status": "completed"}, {"status": "running"}]),
                true,
            ),
            (json!([]), false),
            (json!(null), false),
        ] {
            let event = event_of(json!({"hook_event_name": "Stop", "background_tasks": tasks}));

            assert_eq!(event.background_running, Some(running), "{tasks}");
        }
    }

    #[test]
    fn a_description_is_one_line_within_the_limit() {
        let long = format!("Run\r\nthe\ttests\n{}", "x".repeat(LINE_MAX_CHARS));
        for tool in DESCRIBED_TOOLS {
            let event = event_of(json!({
                "hook_event_name": "PreToolUse",
                "tool_name": tool,
                "tool_input": {"description": long},
            }));

            let description = event.description.expect("a description");
            assert!(description.as_str().starts_with("Run the tests xxx"));
            assert_eq!(description.as_str().chars().count(), LINE_MAX_CHARS);
        }
    }

    #[test]
    fn only_a_bash_or_agent_call_is_described() {
        let event = event_of(json!({
            "hook_event_name": "PreToolUse",
            "tool_name": "Write",
            "tool_input": {"description": "private"},
        }));

        assert_eq!(event.tool.as_deref(), Some("Write"));
        assert_eq!(event.description, None);
    }

    #[test]
    fn a_finished_call_names_its_tool_only_when_it_waited_for_the_user() {
        for (tool, named) in [
            ("AskUserQuestion", true),
            ("ExitPlanMode", true),
            ("Bash", false),
        ] {
            let event = event_of(json!({"hook_event_name": "PostToolUse", "tool_name": tool}));

            assert_eq!(event.tool.as_deref(), named.then_some(tool), "{tool}");
        }
    }

    #[test]
    fn an_empty_subagent_id_is_left_out() {
        let event = event_of(json!({"hook_event_name": "Stop", "agent_id": ""}));

        assert_eq!(event.agent_id, None);
    }

    #[test]
    fn an_event_nobody_knows_carries_only_what_every_event_does() {
        let event = event_of(json!({
            "hook_event_name": "Later",
            "agent_id": "a1",
            "tool_name": "Bash",
            "source": "startup",
            "prompt": "secret",
        }));

        assert_eq!(
            event,
            SessionEvent {
                agent_id: Some("a1".to_owned()),
                ..plain("Later")
            }
        );
    }

    #[test]
    fn input_that_is_not_a_report_of_a_session_is_given_up() {
        let oversized = json!({
            "session_id": SID,
            "hook_event_name": "Stop",
            "pad": "x".repeat(2 * 1024 * 1024),
        })
        .to_string();
        for input in [
            "",
            "nope",
            "null",
            "[]",
            r#"{"hook_event_name": "Stop"}"#,
            r#"{"session_id": "../x", "hook_event_name": "Stop"}"#,
            &format!(r#"{{"session_id": "{SID}"}}"#),
            &oversized,
        ] {
            assert_eq!(read_text(input), None, "{input:.80}");
        }
    }
}
