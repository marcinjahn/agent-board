//! The reduction of recorded hook inputs to session events.

#![allow(
    clippy::expect_used,
    reason = "a test fails with a message when its setup does"
)]

use std::fmt::Write;
use std::fs;
use std::path::Path;

use board_cli::hook_event::{self, HookReport};
use board_core::dialog::{Answer, Question, QuestionOption};
use board_core::pull_request::PullRequest;
use board_core::session_event::{BatchCall, ErrorKind, Line, Passage, SessionEvent};
use board_core::tool_call::{CallDetails, CommandLine};
use jiff::Timestamp;
use serde_json::{Value, json};

const SAMPLES: usize = 97;
const NAME: &str = "work";
/// Lines of a multi-line value longer than this are looked for on their own.
const TELLING_LINE_CHARS: usize = 12;
const ADDRESS: &str = "https://github.com/example-owner/example-repo/pull/42";
const FURTHER_COMMAND: &str = "create-pr";

struct Sample {
    file: String,
    input: Value,
    report: HookReport,
}

fn samples() -> Vec<Sample> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/hook_inputs");
    let mut paths: Vec<_> = fs::read_dir(directory)
        .expect("the samples")
        .map(|entry| entry.expect("a sample").path())
        .collect();
    paths.sort();
    assert_eq!(paths.len(), SAMPLES);
    paths
        .into_iter()
        .map(|path| {
            let bytes = fs::read(&path).expect("a readable sample");
            let file = path
                .file_name()
                .expect("a file")
                .to_string_lossy()
                .into_owned();
            let at = Timestamp::UNIX_EPOCH;
            let report = hook_event::read(&bytes[..], NAME, None, at, None, || None)
                .unwrap_or_else(|| panic!("{file} gives no report"));
            Sample {
                input: serde_json::from_slice(&bytes).expect("a JSON sample"),
                file,
                report,
            }
        })
        .collect()
}

#[test]
fn every_sample_is_reduced() {
    let mut table = String::new();
    for Sample {
        file,
        input,
        report,
    } in samples()
    {
        assert_eq!(Some(report.sid.as_str()), input["session_id"].as_str());
        assert_eq!(report.cwd.as_deref(), input["cwd"].as_str());
        let event = serde_json::to_string(&report.event).expect("serialises");
        writeln!(table, "{file}\n  {event}").expect("writes");
    }

    insta::assert_snapshot!(table);
}

fn address(url: &str) -> PullRequest {
    PullRequest::from_url(url).expect("an address")
}

fn event(name: &str) -> SessionEvent {
    SessionEvent::new(NAME, name, Timestamp::UNIX_EPOCH)
}

fn numbered(number: u64) -> PullRequest {
    address(&format!(
        "https://github.com/example-owner/example-repo/pull/{number}"
    ))
}

#[test]
fn a_call_that_opens_a_pull_request_sends_its_address() {
    let succeeded = |call_id, duration_ms, number| SessionEvent {
        pull_request: Some(numbered(number)),
        ..finished("PostToolUse", "Bash", call_id, duration_ms)
    };
    let failed = |call_id, duration_ms, pull_request| SessionEvent {
        pull_request,
        ..finished("PostToolUseFailure", "Bash", call_id, duration_ms)
    };
    let expected = [
        (
            "PostToolUse--gh-pr-create.json",
            succeeded("toolu_01Y7x1ghSAddn85UoFJXKpY6", 211, 1),
        ),
        (
            "PostToolUse--gh-pr-create-after-cd.json",
            succeeded("toolu_01Vvd1Vqzn35ZwBuQy843YXJ", 38, 3),
        ),
        (
            "PostToolUse--gh-pr-create-heredoc.json",
            succeeded("toolu_01CoarkBPsiC8jDszKCq6KVL", 2048, 4),
        ),
        (
            "PostToolUse--gh-pr-create--subagent.json",
            SessionEvent {
                agent_id: Some("ab1c007c381270076".to_owned()),
                ..succeeded("toolu_014vde4fAVH4ztLmD3druPaR", 38, 5)
            },
        ),
        (
            "PostToolUseFailure--gh-pr-create-exists.json",
            failed("toolu_01GLBRisPECUoe54SFPU3Bx3", 38, Some(numbered(7))),
        ),
        (
            "PostToolUseFailure--gh-pr-create-fail.json",
            failed("toolu_01C9ReabHkb9skgUz6nQvnLr", 41, None),
        ),
    ];

    assert_samples(expected);
}

fn of_tool(name: &str, tool: &str) -> SessionEvent {
    SessionEvent {
        tool: Some(tool.to_owned()),
        ..event(name)
    }
}

fn of_call(name: &str, tool: &str, call_id: &str) -> SessionEvent {
    SessionEvent {
        call_id: Some(call_id.to_owned()),
        ..of_tool(name, tool)
    }
}

fn finished(name: &str, tool: &str, call_id: &str, duration_ms: u64) -> SessionEvent {
    SessionEvent {
        duration_ms: Some(duration_ms),
        ..of_call(name, tool, call_id)
    }
}

fn red_or_blue() -> Vec<Question> {
    let options = [("Red", "Choose red"), ("Blue", "Choose blue")]
        .into_iter()
        .filter_map(|(label, description)| QuestionOption::new(label, Some(description)))
        .collect();
    Question::new("Red or blue?", options).into_iter().collect()
}

fn answered(call_id: &str, answer: &str) -> SessionEvent {
    SessionEvent {
        answers: Answer::new("Red or blue?", answer).into_iter().collect(),
        ..finished("PostToolUse", "AskUserQuestion", call_id, 0)
    }
}

fn prompt(tool: &str, description: &str) -> SessionEvent {
    SessionEvent {
        description: Line::new(description),
        ..of_tool("PermissionRequest", tool)
    }
}

fn interrupted(reason: &str) -> SessionEvent {
    SessionEvent {
        reason: Some(reason.to_owned()),
        ..event("Interrupt")
    }
}

fn batch(calls: impl IntoIterator<Item = BatchCall>) -> SessionEvent {
    SessionEvent {
        batch: calls.into_iter().collect(),
        ..event("PostToolBatch")
    }
}

/// A call of a batch by its tool, its id and whether the user refused it.
fn batch_call(tool: &str, call_id: &str, refused: bool) -> BatchCall {
    BatchCall::new(tool, Some(call_id), refused).expect("a call")
}

fn batch_command(call_id: &str, refused: bool, description: &str, command: &str) -> BatchCall {
    let mut call = batch_call("Bash", call_id, refused);
    call.details = CallDetails {
        description: Line::new(description),
        command: CommandLine::new(command),
        ..CallDetails::default()
    };
    call
}

/// The end of a turn, with `running` background tasks where any still run.
fn stopped(running: Option<u64>, excerpt: Option<&str>) -> SessionEvent {
    SessionEvent {
        background_running: Some(running.is_some()),
        background_count: running,
        excerpt: excerpt.and_then(Passage::excerpt),
        ..event("Stop")
    }
}

#[test]
fn dialogs_and_ended_turns_are_reduced_to_what_the_board_shows() {
    let question = "toolu_01Gqd1awg6e78BWTuWE85X9g";
    let plan = "toolu_01NGUohNNEbHcTebKRNGRuNX";
    let expected = [
        (
            "PreToolUse--ask-user-question.json",
            SessionEvent {
                questions: red_or_blue(),
                ..of_call("PreToolUse", "AskUserQuestion", question)
            },
        ),
        (
            "PermissionRequest--ask-user-question.json",
            of_tool("PermissionRequest", "AskUserQuestion"),
        ),
        (
            "PostToolUse--ask-user-question-answered.json",
            answered(question, "Blue"),
        ),
        (
            "PostToolUse--askuserquestion-answered-by-message.json",
            answered(
                "toolu_01NaKRDFGDeatRBmfN3UktAx",
                "Reply with the single word ok. [[run-mark-enter]]",
            ),
        ),
        (
            "Interrupt--ask-user-question-dismissed.json",
            interrupted("permission_denied"),
        ),
        (
            "PreToolUse--exit-plan-mode-no-write.json",
            of_call("PreToolUse", "ExitPlanMode", plan),
        ),
        (
            "PermissionRequest--exit-plan-mode-no-write.json",
            of_tool("PermissionRequest", "ExitPlanMode"),
        ),
        (
            "PostToolUse--exit-plan-mode-approved-no-write.json",
            finished("PostToolUse", "ExitPlanMode", plan, 1),
        ),
        (
            "Interrupt--plan-rejected-no-write.json",
            interrupted("permission_denied"),
        ),
        (
            "PermissionRequest--bash.json",
            prompt("Bash", "Sleep 8 seconds then create run-allowed.txt"),
        ),
        (
            "PermissionRequest--bash--subagent.json",
            SessionEvent {
                agent_id: Some("a6c9037d3b4e2138e".to_owned()),
                ..prompt("Bash", "Run true and print its exit code")
            },
        ),
        (
            "Interrupt--permission-denied.json",
            interrupted("permission_denied"),
        ),
        ("Interrupt--esc-during-bash.json", interrupted("stop")),
        ("Stop--plain.json", stopped(None, Some("ok"))),
        (
            "Stop--multi-paragraph.json",
            stopped(
                None,
                Some(
                    "No. None of those words appear in this conversation, so there is nothing \
                     to quote.\n\
                     The `sleep 20` call from your last request was stopped before it ran to \
                     completion, and I haven't retried it. Let me know if you want it run again.",
                ),
            ),
        ),
        ("Stop--background-task.json", stopped(Some(1), None)),
        (
            "StopFailure--rate-limit.json",
            SessionEvent {
                error_kind: Some(ErrorKind::RateLimit),
                ..event("StopFailure")
            },
        ),
        (
            "StopFailure--server-error.json",
            SessionEvent {
                error_kind: Some(ErrorKind::ServerError),
                ..event("StopFailure")
            },
        ),
        (
            "SubagentStop--general-purpose--subagent.json",
            SessionEvent {
                agent_id: Some("a9ed25fbb53bda512".to_owned()),
                ..event("SubagentStop")
            },
        ),
    ];

    assert_samples(expected);
}

#[test]
fn a_batch_is_reduced_to_its_calls_and_which_the_user_refused() {
    let by_agent = |agent_id: &str, event| SessionEvent {
        agent_id: Some(agent_id.to_owned()),
        ..event
    };
    let expected = [
        (
            "PostToolBatch--plan-rejected-with-feedback.json",
            batch([batch_call(
                "ExitPlanMode",
                "toolu_01NGUohNNEbHcTebKRNGRuNX",
                true,
            )]),
        ),
        (
            "PostToolBatch--plan-approved.json",
            batch([batch_call(
                "ExitPlanMode",
                "toolu_017nesY7mX1gwbLcCt81rB7M",
                false,
            )]),
        ),
        (
            "PostToolBatch--ask-user-question-answered-with-text.json",
            batch([batch_call(
                "AskUserQuestion",
                "toolu_01MGC6qxdADFjFyPFc6A2rnT",
                false,
            )]),
        ),
        (
            "PostToolBatch--bash-failed-then-denied-with-feedback.json",
            batch([
                batch_command(
                    "toolu_01AmUbuJYkLEvb9UL4qHSoxX",
                    false,
                    "marker two",
                    "touch m2; false",
                ),
                batch_command(
                    "toolu_016JsrLUywo4BFDfTTV81Bro",
                    true,
                    "marker three",
                    "touch m3",
                ),
            ]),
        ),
        (
            "PostToolBatch--bash-denied--subagent.json",
            by_agent(
                "ade6150416aca27bf",
                batch([batch_command(
                    "toolu_01FY3ADxP5bkif7KW4EMC186",
                    true,
                    "sub marker two",
                    "touch s2",
                )]),
            ),
        ),
        (
            "PostToolBatch--bash-denied-with-feedback--subagent.json",
            by_agent(
                "ab736785ca8823bbd",
                batch([batch_command(
                    "toolu_01PEnJXUDwbjhTbaJEE8qWWz",
                    true,
                    "sub marker four",
                    "touch s4",
                )]),
            ),
        ),
    ];

    assert_samples(expected);
}

fn assert_samples(expected: impl IntoIterator<Item = (&'static str, SessionEvent)>) {
    let samples = samples();
    for (file, event) in expected {
        let sample = samples
            .iter()
            .find(|sample| sample.file == file)
            .unwrap_or_else(|| panic!("no sample {file}"));
        assert_eq!(sample.report.event, event, "{file}");
    }
}

/// An input made here, with the further command its hook entry names and the event it gives.
struct Call {
    label: &'static str,
    input: Value,
    further_command: Option<&'static str>,
    pull_request: Option<PullRequest>,
}

fn call(command: &str, outcome: (&str, Value)) -> Value {
    let (field, value) = outcome;
    let event = if field == "error" {
        "PostToolUseFailure"
    } else {
        "PostToolUse"
    };
    let mut input = json!({
        "session_id": "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f",
        "hook_event_name": event,
        "tool_name": "Bash",
        "tool_input": {"command": command},
    });
    input[field] = value;
    input
}

fn printed(stdout: &str) -> (&'static str, Value) {
    ("tool_response", json!({"stdout": stdout, "stderr": ""}))
}

fn calls() -> Vec<Call> {
    let output = format!(
        "Naming commit...\n\
         https://github.com/example-owner/example-repo/pull/new/branch\n\
         Creating GitHub PR...\n\
         {ADDRESS}\n\
         {ADDRESS}#issuecomment-1\n"
    );
    let exists = format!(
        "Exit code 1\nNaming commit...\nCreating GitHub PR...\n\
         a pull request for branch \"feature\" into branch \"main\" already exists:\n{ADDRESS}"
    );
    let opened = |label, command: &str| Call {
        label,
        input: call(command, printed(&output)),
        further_command: Some(FURTHER_COMMAND),
        pull_request: Some(address(ADDRESS)),
    };
    let none = |label, command: &str, further_command, outcome| Call {
        label,
        input: call(command, outcome),
        further_command,
        pull_request: None,
    };
    vec![
        opened("by bare name", "create-pr --title \"A private title\""),
        opened("by path", "/home/user/scripts/create-pr --draft"),
        opened("after a cd", "cd a-private-directory && create-pr"),
        Call {
            label: "already exists",
            input: call("create-pr", ("error", json!(exists))),
            further_command: Some(FURTHER_COMMAND),
            pull_request: Some(address(ADDRESS)),
        },
        none(
            "without the argument",
            "create-pr --draft",
            None,
            printed(&output),
        ),
        none(
            "let through without the command",
            "for script in a-private-list; do \"$script\"; done",
            Some(FURTHER_COMMAND),
            printed(&output),
        ),
        none(
            "no address printed",
            "create-pr --dry-run",
            Some(FURTHER_COMMAND),
            printed("Naming commit...\nNothing was created\n"),
        ),
        none(
            "another failure that names an address",
            "create-pr",
            Some(FURTHER_COMMAND),
            (
                "error",
                json!(format!("Exit code 1\nCannot update\n{ADDRESS}")),
            ),
        ),
    ]
}

fn reduced(input: &Value, further_command: Option<&str>) -> SessionEvent {
    hook_event::read(
        input.to_string().as_bytes(),
        NAME,
        further_command,
        Timestamp::UNIX_EPOCH,
        None,
        || None,
    )
    .expect("a report")
    .event
}

#[test]
fn a_call_of_a_further_command_sends_the_address_it_printed() {
    for Call {
        label,
        input,
        further_command,
        pull_request,
    } in calls()
    {
        let name = input["hook_event_name"].as_str().expect("an event");

        let sent = reduced(&input, further_command);

        assert_eq!(
            sent,
            SessionEvent {
                pull_request,
                ..of_tool(name, "Bash")
            },
            "{label}"
        );
    }
}

#[test]
fn a_reported_address_comes_from_stdout_when_the_response_names_none() {
    let input = call(
        "gh pr create",
        (
            "tool_response",
            json!({"stdout": ADDRESS, "gitOperation": {"pr": {"url": "not one"}}}),
        ),
    );

    assert_eq!(reduced(&input, None).pull_request, Some(address(ADDRESS)));
}

#[test]
fn only_a_bash_call_reports_a_pull_request() {
    let mut input = call("gh pr create", printed(ADDRESS));
    input["tool_name"] = json!("Agent");

    assert_eq!(reduced(&input, None).pull_request, None);
}

#[test]
fn no_event_holds_private_text() {
    for Sample {
        file,
        input,
        report,
    } in samples()
    {
        assert_holds_nothing_private(&file, &input, &report.event);
    }
    for Call {
        label,
        input,
        further_command,
        ..
    } in calls()
    {
        assert_holds_nothing_private(label, &input, &reduced(&input, further_command));
    }
}

/// Whether `url` is what the response names, or a whole line of what the call printed.
fn is_an_address_of(input: &Value, url: &str) -> bool {
    let named = input.pointer("/tool_response/gitOperation/pr/url");
    named.and_then(Value::as_str) == Some(url)
        || ["/tool_response/stdout", "/error"]
            .into_iter()
            .filter_map(|pointer| input.pointer(pointer).and_then(Value::as_str))
            .any(|text| text.lines().any(|line| line == url))
}

fn assert_holds_nothing_private(label: &str, input: &Value, event: &SessionEvent) {
    let mut private = Vec::new();
    for pointer in [
        "/prompt",
        "/tool_input",
        "/tool_response",
        "/error",
        "/error_details",
        "/last_assistant_message",
        "/transcript_path",
        "/agent_transcript_path",
        "/cwd",
    ] {
        if let Some(value) = input.pointer(pointer) {
            collect_strings(value, &mut private);
        }
    }
    for call in input["tool_calls"].as_array().into_iter().flatten() {
        collect_strings(&call["tool_input"], &mut private);
        collect_strings(&call["tool_response"], &mut private);
    }

    let mut event = serde_json::to_value(event).expect("serialises");
    let fields = event.as_object_mut().expect("an object");
    // The caller's own values, not the input's.
    fields.remove("name");
    fields.remove("at");
    // The only free text an event may carry: it has to be exactly the input's own, on the events
    // and tools that may send it.
    for (field, allowed) in allowed_text(input) {
        if let Some(sent) = fields.remove(field) {
            assert_eq!(Some(sent), allowed, "{label} sends {field}");
        }
    }
    // What a call of a batch may tell is asked of the call, not of the input it stands in.
    let batch = fields.get_mut("batch").and_then(Value::as_array_mut);
    let calls = input["tool_calls"].as_array().into_iter().flatten();
    for (sent, call) in batch.into_iter().flatten().zip(calls) {
        let sent = sent.as_object_mut().expect("an object");
        for (field, allowed) in named_call(call).into_iter().chain(call_text(call)) {
            if let Some(sent) = sent.remove(field) {
                assert_eq!(Some(sent), allowed, "{label} sends {field} of a batch");
            }
        }
    }
    // Of a command's output, the address alone.
    if let Some(sent) = fields.remove("pullRequest") {
        let url = sent["url"].as_str().expect("a url");
        assert!(is_an_address_of(input, url), "{label} sends {url}");
        let (repo, number) = (sent["repo"].as_str(), sent["number"].as_u64());
        let (repo, number) = repo.zip(number).expect("a repository and a number");
        assert_eq!(
            sent,
            json!({"url": format!("https://github.com/{repo}/pull/{number}"), "repo": repo, "number": number}),
            "{label}"
        );
    }
    let mut sent = Vec::new();
    collect_strings(&event, &mut sent);

    for text in private {
        let lines = text
            .lines()
            .filter(|line| line.chars().count() > TELLING_LINE_CHARS);
        for part in std::iter::once(text).chain(lines) {
            assert!(
                part.is_empty() || !sent.iter().any(|value| value.contains(part)),
                "{label} sends private text: {part}"
            );
        }
    }
}

/// A field of an event with what it may hold, `None` when it may not be sent at all.
type Allowed = (&'static str, Option<Value>);

fn named_call(call: &Value) -> [Allowed; 2] {
    [
        ("tool", call.get("tool_name").cloned()),
        ("callId", call.get("tool_use_id").cloned()),
    ]
}

/// What the input of a call may tell of it.
fn call_text(call: &Value) -> [Allowed; 2] {
    let text = |pointer: &str| call.pointer(pointer).and_then(Value::as_str);
    let tool = text("/tool_name").unwrap_or_default();
    let description = text("/tool_input/description")
        .filter(|_| ["Bash", "Agent"].contains(&tool))
        .and_then(Line::new);
    let command = text("/tool_input/command")
        .filter(|_| tool == "Bash")
        .and_then(CommandLine::new);
    [
        ("description", description.map(|line| json!(line))),
        ("command", command.map(|command| json!(command))),
    ]
}

/// What each field that is taken from the input may hold for `input`.
fn allowed_text(input: &Value) -> Vec<Allowed> {
    let text = |pointer: &str| input.pointer(pointer).and_then(Value::as_str);
    let event = text("/hook_event_name").unwrap_or_default();
    let tool = text("/tool_name").unwrap_or_default();
    let asks = tool == "AskUserQuestion";

    let [description, command] = call_text(input);
    let tells = |(field, allowed): Allowed, events: &[&str]| {
        (field, allowed.filter(|_| events.contains(&event)))
    };
    let launched = input
        .get("tool_response")
        .filter(|_| tool == "Agent" && event == "PostToolUse")
        .map(|response| json!({"agentId": response["agentId"], "status": response["status"]}));
    let subject = text("/task_subject").and_then(Line::new);
    let questions = input
        .pointer("/tool_input/questions")
        .filter(|_| asks && event == "PreToolUse")
        .map(Question::list_from);
    let answers = input
        .pointer("/tool_response/answers")
        .and_then(Value::as_object)
        .filter(|_| asks && event == "PostToolUse")
        .map(|answers| {
            answers
                .iter()
                .filter_map(|(question, answer)| Answer::new(question, answer.as_str()?))
                .collect::<Vec<_>>()
        });
    let running = input["background_tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|task| task["status"] == "running")
        .count();
    let excerpt = text("/last_assistant_message")
        .filter(|_| event == "Stop" && input.get("agent_id").is_none() && running == 0)
        .and_then(Passage::excerpt);
    // Of the background tasks, nothing but how many run.
    let count = (event == "Stop" && running > 0).then(|| json!(running));
    let error_kind = (event == "StopFailure").then(|| {
        let known = text("/error").and_then(ErrorKind::from_name);
        json!(known.unwrap_or(ErrorKind::Unknown))
    });

    let mut allowed = vec![
        ("agentId", input.get("agent_id").cloned()),
        tells(description, &["PreToolUse", "PermissionRequest"]),
        tells(command, &["PreToolUse"]),
        ("launched", launched),
        ("subject", subject.map(|line| json!(line))),
        ("questions", questions.map(|list| json!(list))),
        ("answers", answers.map(|list| json!(list))),
        ("excerpt", excerpt.map(|passage| json!(passage))),
        ("backgroundCount", count),
        ("errorKind", error_kind),
    ];
    allowed.extend(named_call(input));
    allowed
}

fn collect_strings<'a>(value: &'a Value, strings: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => strings.push(text),
        Value::Array(values) => {
            for value in values {
                collect_strings(value, strings);
            }
        }
        Value::Object(fields) => {
            for value in fields.values() {
                collect_strings(value, strings);
            }
        }
        _ => {}
    }
}

#[test]
fn of_a_submitted_prompt_only_its_delivery_marks_are_sent() {
    let first = "[[board:7d1f2c3e-4]]";
    let second = "[[board:7d1f2c3e-5]]";
    for (prompt, marks) in [
        (
            format!(
                "Board: my answer to \"A private title\" (item private): a private answer {first}"
            ),
            vec![first],
        ),
        (
            format!(
                "a private draft Board: I have done \"A private title\" (item private). {first}"
            ),
            vec![first],
        ),
        (
            format!("A private answer {first}A private answer\nof two lines\n{second}"),
            vec![first, second],
        ),
        ("A private prompt without a mark".to_owned(), vec![]),
        (
            "A private [[board:7d1f2c3e-4 and [[board:a private one]]".to_owned(),
            vec![],
        ),
    ] {
        let input = json!({
            "session_id": "7d1f2c3e-0a4b-4c5d-8e6f-9a0b1c2d3e4f",
            "hook_event_name": "UserPromptSubmit",
            "prompt": prompt,
        });

        let sent = reduced(&input, None);

        assert_eq!(
            sent,
            SessionEvent {
                report: Some(false),
                marks: marks.into_iter().map(str::to_owned).collect(),
                ..event("UserPromptSubmit")
            },
            "{prompt}"
        );
    }
}
