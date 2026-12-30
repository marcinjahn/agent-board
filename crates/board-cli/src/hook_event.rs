//! Reducing the JSON a hook receives on stdin to the session event posted to the server. This is
//! all that leaves the session of what a hook is told.
//!
//! Of every input the session's id, its working directory, the event's name and the id of the
//! subagent it belongs to are taken, and by event, each text within its limit:
//!
//! - `PreToolUse`: the tool, the call's id, and of the call's input its details (below) and the
//!   questions and options a question dialog asks;
//! - `PermissionRequest`: the tool, and what a `Bash` or `Agent` call says it is for;
//! - `PostToolUse`: the tool, the call's id, how long the call took, the answers a question dialog
//!   got, the address of a pull request a command opened or found open, the id of an agent the
//!   call launched with whether it runs on or is done, and the mark that a command entered a jj
//!   workspace;
//! - `PostToolUseFailure`: the tool, the call's id, how long the call took, whether it was
//!   interrupted, and the address of a pull request a command found open;
//! - `PostToolBatch`: of each call the tool, its id, the details of its input, and from how its
//!   result reads whether the user refused it, the permission rules denied it or the tool failed;
//! - `UserPromptSubmit`: whether the prompt is the report of a background task, and the delivery
//!   marks in it;
//! - `Stop`: whether a background task still runs, how many do, and if none does, the end of the
//!   main session's last message;
//! - `StopFailure`: which of the known kinds of API error stopped the turn, or that it is none of
//!   them;
//! - `Interrupt`: the reason;
//! - `SessionStart`: how the session started;
//! - `TaskCreated`: the subject of the task, as one short line;
//! - any other event: nothing more.
//!
//! The details of a call's input are:
//!
//! - what a `Bash` or `Agent` call says it is for, as one short line;
//! - the jj workspaces that a path of the call or in a command's text lies in;
//! - of the file an `Edit`, `Write` or `NotebookEdit` call changes, its workspace and its path
//!   there, or only that it lies in none;
//! - the text of a `Bash` command, as one line of at most 500 characters.
//!
//! Never taken are the content of a file, before or after an edit, any other path a call reads or
//! searches, the pattern of a search, the text of a plan, the rest of a prompt or a message, any
//! other input of a call and anything else of a call's result.
//!
//! An input that breaks off or is damaged after the session's id and the event's name gives an
//! event that says so and nothing else.

use std::io::Read;

use board_core::delivery_mark;
use board_core::dialog::{Answer, MAX_QUESTIONS, Question};
use board_core::session_event::{
    BatchCall, DESCRIBED_TOOLS, ErrorKind, HookEvent, Line, Passage, SessionEvent,
};
use board_core::tool_call::{CallDetails, CommandLine, LaunchStatus, LaunchedAgent};
use jiff::Timestamp;
use serde_json::{Map, Value};

use crate::hook_input::{self, Kept};
use crate::{pull_request_call, workspace_call};

/// How the prompt that reports a finished background task begins.
const TASK_REPORT_PREFIX: &str = "<task-notification>";
/// The tool that asks the user questions.
const QUESTION_TOOL: &str = "AskUserQuestion";

/// How the result of a call begins that ended in an error of the tool itself.
const TOOL_ERROR_PREFIX: &str = "<tool_use_error>";

/// The fields of an input the reduction reads. All others are passed over unread.
const KEPT: &[(&str, Kept)] = &[
    ("session_id", Kept::PLAIN),
    ("cwd", Kept::PLAIN),
    ("hook_event_name", Kept::PLAIN),
    ("agent_id", Kept::PLAIN),
    ("tool_name", Kept::PLAIN),
    ("tool_use_id", Kept::PLAIN),
    ("tool_input", TOOL_INPUT),
    ("tool_response", TOOL_RESPONSE),
    ("error", Kept::PLAIN),
    ("duration_ms", Kept::PLAIN),
    ("is_interrupt", Kept::PLAIN),
    (
        "tool_calls",
        Kept::items(&Kept::fields(&[
            ("tool_name", Kept::PLAIN),
            ("tool_use_id", Kept::PLAIN),
            ("tool_input", TOOL_INPUT),
            ("tool_response", TOOL_RESPONSE),
        ])),
    ),
    ("prompt", Kept::PLAIN),
    (
        "background_tasks",
        Kept::items(&Kept::fields(&[("status", Kept::PLAIN)])),
    ),
    ("last_assistant_message", Kept::PLAIN),
    ("reason", Kept::PLAIN),
    ("source", Kept::PLAIN),
    ("task_subject", Kept::PLAIN),
];

const TOOL_INPUT: Kept = Kept::fields(&[
    ("command", Kept::PLAIN),
    ("description", Kept::PLAIN),
    ("questions", Kept::Whole),
    ("file_path", Kept::PLAIN),
    ("notebook_path", Kept::PLAIN),
    ("path", Kept::PLAIN),
]);

/// An object after a single call; in a batch a text or a list of blocks.
const TOOL_RESPONSE: Kept = Kept::Parts {
    fields: &[
        ("answers", Kept::Whole),
        ("stdout", Kept::PLAIN),
        (
            "gitOperation",
            Kept::fields(&[("pr", Kept::fields(&[("url", Kept::PLAIN)]))]),
        ),
        ("agentId", Kept::PLAIN),
        ("status", Kept::PLAIN),
    ],
    items: Some(&Kept::fields(&[
        ("type", Kept::PLAIN),
        ("text", Kept::PLAIN),
    ])),
};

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
/// command a hook entry of a further command names, `None` for any other entry. `home` is the real
/// path of the user's home directory.
///
/// `None` for input that is not a JSON object, or that gives no valid `session_id` or no name of
/// its event before it ends or cannot be read any further.
#[must_use]
pub fn read(
    stdin: impl Read,
    name: &str,
    further_command: Option<&str>,
    at: Timestamp,
    home: Option<&str>,
    current_dir: impl FnOnce() -> Option<String>,
) -> Option<HookReport> {
    let mut input = hook_input::read(stdin, KEPT);
    let sid = hook_input::valid_session_id(&mut input.fields)?;
    let event = if input.is_whole {
        reduce(&input.fields, name, further_command, at, home)?
    } else {
        let event = input.fields.get("hook_event_name")?.as_str()?;
        SessionEvent {
            unreadable: true,
            ..SessionEvent::new(name, event, at)
        }
    };
    let cwd = hook_input::working_directory(&mut input.fields, current_dir);
    Some(HookReport { sid, cwd, event })
}

fn reduce(
    fields: &Map<String, Value>,
    name: &str,
    further_command: Option<&str>,
    at: Timestamp,
    home: Option<&str>,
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
    let tool_name = || tool.map(str::to_owned);
    let duration_ms = || fields.get("duration_ms").and_then(Value::as_u64);
    match event.kind() {
        Some(HookEvent::PreToolUse) => {
            event.tool = tool_name();
            event.call_id = token("tool_use_id");
            let details = call_details(tool, fields.get("tool_input"), home);
            event.description = details.description;
            event.workspaces = details.workspaces;
            event.file = details.file;
            event.command = details.command;
            if tool == Some(QUESTION_TOOL) {
                event.questions = questions_asked(fields);
            }
        }
        Some(HookEvent::PermissionRequest) => {
            event.tool = tool_name();
            event.description = call_description(tool, fields.get("tool_input"));
        }
        Some(HookEvent::PostToolUse) => {
            event.tool = tool_name();
            event.call_id = token("tool_use_id");
            event.duration_ms = duration_ms();
            if tool == Some(QUESTION_TOOL) {
                event.answers = answers_given(fields);
            }
            event.pull_request = pull_request_call::of_a_successful_call(fields, further_command);
            event.launched = agent_launched(fields);
            event.entered = has_entered_workspace(fields);
        }
        Some(HookEvent::PostToolUseFailure) => {
            event.tool = tool_name();
            event.call_id = token("tool_use_id");
            event.duration_ms = duration_ms();
            event.interrupted = fields.get("is_interrupt") == Some(&Value::Bool(true));
            event.pull_request = pull_request_call::of_a_failed_call(fields, further_command);
        }
        Some(HookEvent::PostToolBatch) => event.batch = calls_of_batch(fields, home),
        Some(HookEvent::UserPromptSubmit) => {
            let prompt = text("prompt").unwrap_or_default();
            event.report = Some(prompt.starts_with(TASK_REPORT_PREFIX));
            event.marks = delivery_mark::find(prompt);
        }
        Some(HookEvent::Stop) => {
            let running = running_tasks(fields.get("background_tasks"));
            event.background_running = Some(running > 0);
            event.background_count = Some(running).filter(|&count| count > 0);
            if event.agent_id.is_none() && running == 0 {
                event.excerpt = text("last_assistant_message").and_then(Passage::excerpt);
            }
        }
        Some(HookEvent::StopFailure) => {
            let kind = text("error").and_then(ErrorKind::from_name);
            event.error_kind = Some(kind.unwrap_or(ErrorKind::Unknown));
        }
        Some(HookEvent::Interrupt) => event.reason = token("reason"),
        Some(HookEvent::SessionStart) => event.source = text("source").map(str::to_owned),
        Some(HookEvent::TaskCreated) => {
            event.subject = text("task_subject").and_then(Line::new);
        }
        Some(
            HookEvent::SessionEnd
            | HookEvent::SubagentStart
            | HookEvent::SubagentStop
            | HookEvent::Notification
            | HookEvent::TaskCompleted,
        )
        | None => {}
    }
    Some(event)
}

/// What the input of a call of `tool` tells of it.
fn call_details(tool: Option<&str>, input: Option<&Value>, home: Option<&str>) -> CallDetails {
    let (Some(tool), Some(input)) = (tool, input) else {
        return CallDetails::default();
    };
    let command = input.get("command").filter(|_| tool == "Bash");
    CallDetails {
        description: call_description(Some(tool), Some(input)),
        workspaces: workspace_call::workspaces(tool, input, home),
        file: workspace_call::edited_file(tool, input, home),
        command: command.and_then(Value::as_str).and_then(CommandLine::new),
    }
}

/// What the call says it is for. Of a tool other than these, `description` could be content.
fn call_description(tool: Option<&str>, input: Option<&Value>) -> Option<Line> {
    tool.filter(|tool| DESCRIBED_TOOLS.contains(tool))?;
    input?.get("description")?.as_str().and_then(Line::new)
}

fn agent_launched(fields: &Map<String, Value>) -> Option<LaunchedAgent> {
    fields.get("tool_name").filter(|tool| *tool == "Agent")?;
    let response = fields.get("tool_response")?;
    LaunchedAgent::new(
        response.get("agentId")?.as_str()?,
        LaunchStatus::from_name(response.get("status")?.as_str()?)?,
    )
}

fn has_entered_workspace(fields: &Map<String, Value>) -> bool {
    let call = || {
        Some((
            fields.get("tool_name")?.as_str()?,
            fields.get("tool_input")?,
            fields.get("tool_response")?,
        ))
    };
    call().is_some_and(|(tool, input, response)| workspace_call::has_entered(tool, input, response))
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

fn calls_of_batch(fields: &Map<String, Value>, home: Option<&str>) -> Vec<BatchCall> {
    let calls = fields.get("tool_calls").and_then(Value::as_array);
    BatchCall::latest(calls.into_iter().flatten().filter_map(|call| {
        let tool = call.get("tool_name")?.as_str()?;
        let result = call.get("tool_response").and_then(result_text);
        let result = result.unwrap_or_default();
        let mut batch_call = BatchCall::new(
            tool,
            call.get("tool_use_id").and_then(Value::as_str),
            is_refusal(result),
        )?;
        batch_call.failed = result.starts_with(TOOL_ERROR_PREFIX);
        batch_call.denied = is_denial(tool, result);
        batch_call.details = call_details(Some(tool), call.get("tool_input"), home);
        Some(batch_call)
    }))
}

/// The text a call of a batch gave back, the first if there are several.
fn result_text(response: &Value) -> Option<&str> {
    match response {
        Value::Array(blocks) => blocks
            .iter()
            .find(|block| block["type"] == "text")
            .and_then(|block| block["text"].as_str()),
        _ => response.as_str(),
    }
}

/// Whether a call's result says that the user refused the call. Only its beginning counts: the
/// output of a command may quote the same words.
fn is_refusal(result: &str) -> bool {
    REFUSALS.iter().any(|refusal| result.starts_with(refusal))
}

/// Whether the result of a call of `tool` says that the call was denied without the user having
/// refused it: by a rule, or because nobody could be asked.
fn is_denial(tool: &str, result: &str) -> bool {
    let by_rule = result
        .strip_prefix("Permission to use ")
        .and_then(|rest| rest.strip_prefix(tool))
        .is_some_and(|rest| {
            rest.starts_with(" with command ") && rest.ends_with(" has been denied.")
        });
    let unanswered = result.starts_with("Claude requested permissions to ")
        && result.contains(" but you haven't granted it yet.");
    by_rule || unanswered
}

/// How many of the background tasks still run.
fn running_tasks(tasks: Option<&Value>) -> u64 {
    tasks
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|task| task["status"] == "running")
        .map(|_| 1_u64)
        .sum()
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
            None,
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
            None,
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
    fn a_stop_says_whether_background_tasks_still_run_and_how_many() {
        for (tasks, count) in [
            (json!([{"status": "completed"}, {"status": "failed"}]), None),
            (
                json!([{"status": "completed"}, {"status": "running"}]),
                Some(1),
            ),
            (
                json!([
                    {"status": "running"},
                    {"status": "completed"},
                    {"status": "running"},
                    {"status": "failed"},
                ]),
                Some(2),
            ),
            (json!([]), None),
            (json!(null), None),
        ] {
            let event = event_of(json!({"hook_event_name": "Stop", "background_tasks": tasks}));

            assert_eq!(event.background_running, Some(count.is_some()), "{tasks}");
            assert_eq!(event.background_count, count, "{tasks}");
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
    fn a_call_of_a_batch_failed_or_was_denied_as_its_result_reads() {
        for (tool, result, failed, denied) in [
            (
                "Edit",
                "<tool_use_error>Not found.</tool_use_error>",
                true,
                false,
            ),
            (
                "Bash",
                "Permission to use Bash with command touch a b.txt has been denied.",
                false,
                true,
            ),
            (
                "Write",
                "Claude requested permissions to write to /x/y.txt, but you haven't granted it yet.",
                false,
                true,
            ),
            ("Bash", "Exit code 2\nls: no such file", false, false),
            ("Bash", "see <tool_use_error>", false, false),
            (
                "Bash",
                "Permission to use Read with command a has been denied.",
                false,
                false,
            ),
            ("Bash", "Permission to use Bash is needed", false, false),
            ("Bash", "Claude requested permissions to x", false, false),
        ] {
            for response in [json!(result), json!([{"type": "text", "text": result}])] {
                let batch = batch_of(&json!([{"tool_name": tool, "tool_response": response}]));

                assert_eq!(
                    (batch[0].failed, batch[0].denied, batch[0].is_refused()),
                    (failed, denied, false),
                    "{result}"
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
    fn a_stop_on_an_error_is_sent_with_the_name_of_its_kind() {
        for (name, kind) in [
            ("rate_limit", ErrorKind::RateLimit),
            ("server_error", ErrorKind::ServerError),
            ("authentication_failed", ErrorKind::AuthenticationFailed),
            ("oauth_org_not_allowed", ErrorKind::OauthOrgNotAllowed),
            ("account_on_hold", ErrorKind::AccountOnHold),
            ("billing_error", ErrorKind::BillingError),
            ("invalid_request", ErrorKind::InvalidRequest),
            ("model_not_found", ErrorKind::ModelNotFound),
            ("max_output_tokens", ErrorKind::MaxOutputTokens),
            ("cloud_credential_error", ErrorKind::CloudCredentialError),
            ("unknown", ErrorKind::Unknown),
        ] {
            let event = event_of(json!({"hook_event_name": "StopFailure", "error": name}));

            let expected = SessionEvent {
                error_kind: Some(kind),
                ..plain("StopFailure")
            };
            assert_eq!(event, expected, "{name}");
        }
    }

    #[test]
    fn an_error_that_is_none_of_the_names_is_sent_as_unknown() {
        for error in [
            json!("sk-made-up-secret"),
            json!("Rate_Limit"),
            json!(" rate_limit"),
            json!(""),
            json!(429),
            json!({"type": "rate_limit"}),
            json!(null),
        ] {
            let event = event_of(json!({"hook_event_name": "StopFailure", "error": error}));

            assert_eq!(event.error_kind, Some(ErrorKind::Unknown), "{error}");
        }
        let without = event_of(json!({"hook_event_name": "StopFailure"}));

        assert_eq!(without.error_kind, Some(ErrorKind::Unknown));
    }

    #[test]
    fn nothing_but_the_kind_is_sent_of_an_error() {
        for (error, name) in [
            ("rate_limit", "rate_limit"),
            ("sk-made-up-secret", "unknown"),
        ] {
            let event = event_of(json!({
                "hook_event_name": "StopFailure",
                "error": error,
                "error_details": "429 for sk-made-up-token of someone@example.com",
                "last_assistant_message": "API Error: sk-made-up-token, someone@example.com",
            }));

            let sent = serde_json::to_string(&event).expect("an event is written as JSON");
            for private in ["sk-made-up", "someone@example.com", "429", "API Error"] {
                assert!(!sent.contains(private), "{private} is in {sent}");
            }
            assert!(
                sent.contains(&format!(r#""errorKind":"{name}""#)),
                "{name} is not in {sent}"
            );
        }
    }

    #[test]
    fn only_a_stop_on_an_error_has_a_kind() {
        for name in ["Stop", "PostToolUseFailure", "SessionEnd", "Later"] {
            let event = event_of(json!({"hook_event_name": name, "error": "rate_limit"}));

            assert_eq!(event.error_kind, None, "{name}");
        }
    }

    #[test]
    fn a_call_is_named_with_its_id_before_and_after_it_runs() {
        for name in ["PreToolUse", "PostToolUse", "PostToolUseFailure"] {
            for tool in ["AskUserQuestion", "ExitPlanMode", "Bash", "mcp__x__y"] {
                let event = event_of(json!({
                    "hook_event_name": name,
                    "tool_name": tool,
                    "tool_use_id": "toolu_1",
                }));

                assert_eq!(event.tool.as_deref(), Some(tool), "{name}");
                assert_eq!(event.call_id.as_deref(), Some("toolu_1"), "{name} {tool}");
            }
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
        for input in [
            "",
            "nope",
            "null",
            "[]",
            r#"{"hook_event_name": "Stop"}"#,
            r#"{"session_id": "../x", "hook_event_name": "Stop"}"#,
            &format!(r#"{{"session_id": "{SID}"}}"#),
            &format!(r#"{{"session_id": "{SID}", "cwd": "#),
            r#"{"hook_event_name": "Stop", "session_id": "7d1f"#,
        ] {
            assert_eq!(read_text(input), None, "{input}");
        }
    }

    #[test]
    fn an_input_of_any_length_is_reduced() {
        let input = json!({
            "session_id": SID,
            "pad": "x".repeat(2 * 1024 * 1024),
            "hook_event_name": "Stop",
        });

        let event = read_text(&input.to_string()).expect("a report").event;

        assert_eq!(event.background_running, Some(false));
        assert!(!event.unreadable);
    }

    #[test]
    fn an_input_damaged_after_its_event_is_named_tells_only_that() {
        let head = format!(
            r#"{{"session_id": "{SID}", "cwd": "/work", "agent_id": "a1", "hook_event_name": "PostToolUse", "tool_name": "Bash""#
        );
        for end in ["", ", ", r#", "tool_response": {"stdout": "br"#, "} x"] {
            assert_eq!(
                read_text(&format!("{head}{end}")),
                Some(HookReport {
                    sid: SID.to_owned(),
                    cwd: Some("/work".to_owned()),
                    event: SessionEvent {
                        unreadable: true,
                        ..plain("PostToolUse")
                    },
                }),
                "{end}"
            );
        }
    }
}
