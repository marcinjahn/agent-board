//! Reducing the JSON a hook receives on stdin to the session event posted to the server, which
//! holds nothing private beyond what the board shows. Of the free text in an input only these
//! are taken, each within its limit:
//!
//! - what a `Bash` or `Agent` call says it is for and the subject of a created task, each as one
//!   short line;
//! - the questions and options a question dialog asks, and the answers it got;
//! - the end of the main session's last message, when its turn ends with no background task
//!   running;
//! - of a command and its output, only the address of a pull request it opened or found open;
//! - of a submitted prompt, only the delivery marks in it.
//!
//! Of a finished batch of tool calls each call's tool, its id and whether the user refused it are
//! taken, the last from how its result begins, and no text of an input or a result.
//!
//! The rest of a prompt, any other input of a tool call, a tool's result and the text of a plan
//! are never taken.

use std::io::Read;

use board_core::delivery_mark;
use board_core::dialog::{Answer, MAX_QUESTIONS, Question};
use board_core::session_event::{BatchCall, HookEvent, Line, Passage, SessionEvent};
use jiff::Timestamp;
use serde_json::{Map, Value};

use crate::{hook_input, pull_request_call};

/// How the prompt that reports a finished background task begins.
const TASK_REPORT_PREFIX: &str = "<task-notification>";
/// The tool that asks the user questions.
const QUESTION_TOOL: &str = "AskUserQuestion";
/// The tools that wait for the user: the board tells their calls apart.
const ASKING_TOOLS: [&str; 2] = [QUESTION_TOOL, "ExitPlanMode"];
/// The tools whose calls say what they are for.
const DESCRIBED_TOOLS: [&str; 2] = ["Bash", "Agent"];

/// How the result of a call begins that the user refused in its dialog, in the main session and in
/// a subagent. What the user typed with the refusal follows.
const REFUSALS: [&str; 2] = [
    "The user doesn't want to proceed with this tool use. The tool use was rejected",
    "Permission for this tool use was denied. The tool use was rejected",
];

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
    let token = |field: &str| {
        text(field)
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
    };
    let mut event = SessionEvent::new(name, text("hook_event_name")?, at);
    event.agent_id = token("agent_id");

    let tool = text("tool_name");
    let asking_tool = tool.filter(|tool| ASKING_TOOLS.contains(tool));
    match event.kind() {
        Some(HookEvent::PreToolUse) => {
            event.tool = tool.map(str::to_owned);
            event.description = call_description(fields, tool);
            if asking_tool.is_some() {
                event.call_id = token("tool_use_id");
            }
            if tool == Some(QUESTION_TOOL) {
                event.questions = questions_asked(fields);
            }
        }
        Some(HookEvent::PermissionRequest) => {
            event.tool = tool.map(str::to_owned);
            event.description = call_description(fields, tool);
        }
        Some(HookEvent::PostToolUse) => {
            event.tool = asking_tool.map(str::to_owned);
            if asking_tool.is_some() {
                event.call_id = token("tool_use_id");
            }
            if tool == Some(QUESTION_TOOL) {
                event.answers = answers_given(fields);
            }
            event.pull_request = pull_request_call::of_a_successful_call(fields, further_command);
        }
        Some(HookEvent::PostToolUseFailure) => {
            event.pull_request = pull_request_call::of_a_failed_call(fields, further_command);
        }
        Some(HookEvent::PostToolBatch) => event.batch = calls_of_batch(fields),
        Some(HookEvent::UserPromptSubmit) => {
            let prompt = text("prompt").unwrap_or_default();
            event.report = Some(prompt.starts_with(TASK_REPORT_PREFIX));
            event.marks = delivery_mark::find(prompt);
        }
        Some(HookEvent::Stop) => {
            let running = has_running_task(fields.get("background_tasks"));
            event.background_running = Some(running);
            if event.agent_id.is_none() && !running {
                event.excerpt = text("last_assistant_message").and_then(Passage::excerpt);
            }
        }
        Some(HookEvent::Interrupt) => event.reason = token("reason"),
        Some(HookEvent::SessionStart) => event.source = text("source").map(str::to_owned),
        Some(HookEvent::TaskCreated) => {
            event.subject = text("task_subject").and_then(Line::new);
        }
        Some(
            HookEvent::SessionEnd
            | HookEvent::StopFailure
            | HookEvent::SubagentStop
            | HookEvent::Notification
            | HookEvent::TaskCompleted,
        )
        | None => {}
    }
    Some(event)
}

/// What the call says it is for. Of a tool other than these, `description` could be content.
fn call_description(fields: &Map<String, Value>, tool: Option<&str>) -> Option<Line> {
    tool.filter(|tool| DESCRIBED_TOOLS.contains(tool))?;
    fields
        .get("tool_input")?
        .get("description")?
        .as_str()
        .and_then(Line::new)
}

fn questions_asked(fields: &Map<String, Value>) -> Vec<Question> {
    fields
        .get("tool_input")
        .and_then(|input| input.get("questions"))
        .map_or_else(Vec::new, Question::list_from)
}

/// The answers of the response's map from question to answer, in its order.
fn answers_given(fields: &Map<String, Value>) -> Vec<Answer> {
    fields
        .get("tool_response")
        .and_then(|response| response.get("answers"))
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(question, answer)| Answer::new(question, answer.as_str()?))
        .take(MAX_QUESTIONS)
        .collect()
}

fn calls_of_batch(fields: &Map<String, Value>) -> Vec<BatchCall> {
    let calls = fields.get("tool_calls").and_then(Value::as_array);
    BatchCall::latest(calls.into_iter().flatten().filter_map(|call| {
        BatchCall::new(
            call.get("tool_name")?.as_str()?,
            call.get("tool_use_id").and_then(Value::as_str),
            call.get("tool_response").is_some_and(is_refusal),
        )
    }))
}

/// Whether a call's result says that the user refused the call. Only its beginning counts: the
/// output of a command may quote the same words.
fn is_refusal(response: &Value) -> bool {
    let text = match response {
        Value::Array(blocks) => blocks
            .iter()
            .find(|block| block["type"] == "text")
            .and_then(|block| block["text"].as_str()),
        _ => response.as_str(),
    };
    text.is_some_and(|text| REFUSALS.iter().any(|refusal| text.starts_with(refusal)))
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
        for name in ["PreToolUse", "PermissionRequest"] {
            for tool in ["Write", "AskUserQuestion", "ExitPlanMode", "mcp__x__y"] {
                let event = event_of(json!({
                    "hook_event_name": name,
                    "tool_name": tool,
                    "tool_input": {"description": "private"},
                }));

                assert_eq!(event.tool.as_deref(), Some(tool), "{name} {tool}");
                assert_eq!(event.description, None, "{name} {tool}");
            }
        }
    }

    #[test]
    fn nothing_of_a_plan_is_sent() {
        let plan = json!({"plan": "Delete the private branch", "planFilePath": "/private/plan.md"});
        for name in ["PreToolUse", "PermissionRequest", "PostToolUse"] {
            let event = event_of(json!({
                "hook_event_name": name,
                "tool_name": "ExitPlanMode",
                "tool_use_id": "toolu_1",
                "tool_input": plan,
                "tool_response": plan,
            }));

            assert_eq!(
                event,
                SessionEvent {
                    tool: Some("ExitPlanMode".to_owned()),
                    call_id: (name != "PermissionRequest").then(|| "toolu_1".to_owned()),
                    ..plain(name)
                }
            );
        }
    }

    fn batch_of(calls: &Value) -> Vec<BatchCall> {
        event_of(json!({"hook_event_name": "PostToolBatch", "tool_calls": calls})).batch
    }

    #[test]
    fn a_call_of_a_batch_is_refused_only_when_its_result_begins_with_the_refusal() {
        for refusal in REFUSALS {
            let told = format!("{refusal} (eg. more). The user said:\nprivate");
            for (response, refused) in [
                (json!(told), true),
                (json!([{"type": "text", "text": told}]), true),
                (
                    json!([{"type": "image"}, {"type": "text", "text": told}]),
                    true,
                ),
                (json!(format!("Exit code 1\n{told}")), false),
                (
                    json!([{"type": "text", "text": "ok"}, {"type": "text", "text": told}]),
                    false,
                ),
                (json!({"stdout": told}), false),
                (json!(""), false),
                (json!(null), false),
            ] {
                let calls = json!([{
                    "tool_name": "Bash",
                    "tool_use_id": "toolu_1",
                    "tool_input": {"command": "private"},
                    "tool_response": response,
                }]);

                assert_eq!(
                    batch_of(&calls),
                    [BatchCall::new("Bash", Some("toolu_1"), refused).expect("a call")],
                    "{response}"
                );
            }
        }
    }

    #[test]
    fn malformed_calls_of_a_batch_are_left_out() {
        for calls in [json!(null), json!("Bash"), json!({"tool_name": "Bash"})] {
            assert_eq!(batch_of(&calls), [], "{calls}");
        }
        assert_eq!(
            batch_of(&json!([null, 7, {}, {"tool_name": 7}, {"tool_name": "Bash"}])),
            [BatchCall::new("Bash", None, false).expect("a call")]
        );
    }

    #[test]
    fn malformed_questions_are_left_out() {
        for (questions, kept) in [
            (json!(null), vec![]),
            (json!("Which one?"), vec![]),
            (json!({"question": "Which one?"}), vec![]),
            (
                json!([null, 7, {"options": []}, {"question": "Kept?", "options": "none"}]),
                vec!["Kept?"],
            ),
        ] {
            let event = event_of(json!({
                "hook_event_name": "PreToolUse",
                "tool_name": "AskUserQuestion",
                "tool_input": {"questions": questions},
            }));

            let sent: Vec<&str> = event
                .questions
                .iter()
                .map(|question| question.question().as_str())
                .collect();
            assert_eq!(sent, kept, "{questions}");
        }
    }

    fn answered(response: &Value) -> Vec<Answer> {
        event_of(json!({
            "hook_event_name": "PostToolUse",
            "tool_name": "AskUserQuestion",
            "tool_response": response,
        }))
        .answers
    }

    #[test]
    fn malformed_answers_are_left_out() {
        for response in [
            json!(null),
            json!("Blue"),
            json!({"answers": null}),
            json!({"answers": "Blue"}),
            json!({"answers": [{"question": "Which one?", "answer": "Blue"}]}),
            json!({"answers": {"Which one?": ["Blue"], "": "Blue", "Why?": " "}}),
        ] {
            assert_eq!(answered(&response), [], "{response}");
        }
    }

    #[test]
    fn the_first_answers_that_are_text_are_sent_in_the_order_of_the_map() {
        let names: Vec<String> = (0..=MAX_QUESTIONS).rev().map(|n| n.to_string()).collect();
        let mut answers = Map::new();
        answers.insert("number".to_owned(), json!(7));
        for name in &names {
            answers.insert(name.clone(), json!("yes"));
        }

        let sent = answered(&json!({"answers": answers}));

        let expected: Vec<_> = names[..MAX_QUESTIONS]
            .iter()
            .filter_map(|name| Answer::new(name, "yes"))
            .collect();
        assert_eq!(sent, expected);
    }

    #[test]
    fn a_stop_without_a_message_text_has_no_excerpt() {
        for message in [
            json!(null),
            json!(7),
            json!(["Done."]),
            json!({"text": "Done."}),
            json!(""),
            json!(" \n "),
        ] {
            let event =
                event_of(json!({"hook_event_name": "Stop", "last_assistant_message": message}));

            assert_eq!(event.excerpt, None, "{message}");
        }
    }

    #[test]
    fn only_a_finished_turn_of_the_main_session_has_an_excerpt() {
        let running = json!([{"status": "running"}]);
        for (name, agent_id, tasks, sent) in [
            ("Stop", json!(null), json!([]), true),
            ("Stop", json!("a1"), json!([]), false),
            ("Stop", json!(null), running, false),
            ("StopFailure", json!(null), json!([]), false),
            ("SubagentStop", json!("a1"), json!([]), false),
        ] {
            let event = event_of(json!({
                "hook_event_name": name,
                "agent_id": agent_id,
                "background_tasks": tasks,
                "last_assistant_message": "Done.",
            }));

            let expected = sent.then(|| Passage::excerpt("Done.")).flatten();
            assert_eq!(event.excerpt, expected, "{name} {agent_id} {tasks}");
        }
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
