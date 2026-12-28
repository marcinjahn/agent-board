//! What the hook inputs of tool calls are reduced to. The inputs are made up here in the shapes
//! Claude Code gives them.

#![allow(
    clippy::expect_used,
    reason = "a test fails with a message when its setup does"
)]

use board_cli::hook_event;
use board_core::tool_call::{COMMAND_MAX_CHARS, MAX_WORKSPACES, PATH_MAX_CHARS};
use jiff::Timestamp;
use serde_json::{Value, json};

const HOME: &str = "/home/user";
const AGENT: &str = "a0123456789abcdef";
const LAUNCHED: &str = "b0123456789abcdef";
const CALL: &str = "toolu_1";
const WORKSPACE: &str = "/home/user/code/.jj-workspaces/group/api/parser";
/// A change id as jj prints it.
const CHANGE: &str = "kxyzkxyzkxyzkxyzkxyzkxyzkxyzkxyz";
/// Stands in every text of an input that may not be sent.
const UNSENT: &str = "secret";

struct Case {
    label: &'static str,
    input: Value,
    /// The event without the values the caller gives it.
    sent: Value,
}

fn with(mut object: Value, more: &Value) -> Value {
    for (field, value) in more.as_object().expect("an object") {
        object[field] = value.clone();
    }
    object
}

fn input(event: &str, more: &Value) -> Value {
    let common = json!({
        "session_id": "11111111-2222-4333-8444-555555555555",
        "transcript_path": "/home/user/secret/transcript.jsonl",
        "cwd": "/home/user/secret",
        "prompt_id": "secret-prompt",
        "permission_mode": "default",
        "agent_id": AGENT,
        "agent_type": "secret-type",
        "effort": {"level": "secret"},
        "model": "secret-model",
        "hook_event_name": event,
    });
    with(common, more)
}

fn before(tool: &str, tool_input: &Value) -> Value {
    input(
        "PreToolUse",
        &json!({"tool_name": tool, "tool_input": tool_input, "tool_use_id": CALL}),
    )
}

fn after(tool: &str, tool_input: &Value, response: &Value) -> Value {
    input(
        "PostToolUse",
        &json!({
            "tool_name": tool,
            "tool_input": tool_input,
            "tool_response": response,
            "tool_use_id": CALL,
            "duration_ms": 12,
        }),
    )
}

/// The event `name` of a call of `tool`, with the fields of `more`.
fn sent(name: &str, tool: &str, more: &Value) -> Value {
    let event = json!({"event": name, "agentId": AGENT, "tool": tool, "callId": CALL});
    with(event, more)
}

fn named_workspace() -> Value {
    json!([{"directory": WORKSPACE, "how": "named"}])
}

fn reduced(input: &Value) -> Value {
    let report = hook_event::read(
        input.to_string().as_bytes(),
        "work",
        None,
        Timestamp::UNIX_EPOCH,
        Some(HOME),
        || None,
    );
    let mut event = serde_json::to_value(report.expect("a report").event).expect("serialises");
    let fields = event.as_object_mut().expect("an object");
    fields.remove("name");
    fields.remove("at");
    event
}

fn calls_that_begin() -> Vec<Case> {
    let case = |label, tool, tool_input: Value, more: Value| Case {
        label,
        input: before(tool, &tool_input),
        sent: sent("PreToolUse", tool, &more),
    };
    let source = format!("{WORKSPACE}/src/lib.rs");
    let notebook = format!("{WORKSPACE}/plots.ipynb");
    let edited = |path: &str| {
        json!({
            "workspaces": [{"directory": WORKSPACE, "how": "edited"}],
            "file": {"inWorkspace": {"directory": WORKSPACE, "path": path}},
        })
    };
    let unsent_path = format!("{WORKSPACE}/secret");
    vec![
        case(
            "a command",
            "Bash",
            json!({"command": "cargo test\n  --locked", "description": "Run the tests", "timeout": 1, "other": "secret"}),
            json!({"description": "Run the tests", "command": {"text": "cargo test --locked"}}),
        ),
        case(
            "a read",
            "Read",
            json!({"file_path": unsent_path, "limit": 5}),
            json!({"workspaces": named_workspace()}),
        ),
        case(
            "an edit",
            "Edit",
            json!({"file_path": source, "old_string": "secret", "new_string": "secret", "replace_all": false}),
            edited("src/lib.rs"),
        ),
        case(
            "a write",
            "Write",
            json!({"file_path": source, "content": "secret"}),
            edited("src/lib.rs"),
        ),
        case(
            "an edit of a notebook",
            "NotebookEdit",
            json!({"notebook_path": notebook, "cell_id": "secret", "new_source": "secret"}),
            edited("plots.ipynb"),
        ),
        case(
            "an edit outside of a workspace",
            "Edit",
            json!({"file_path": "/home/user/secret.md", "old_string": "a", "new_string": "b"}),
            json!({"file": "outside"}),
        ),
        case(
            "a search for text",
            "Grep",
            json!({"pattern": "secret", "path": unsent_path, "output_mode": "content"}),
            json!({"workspaces": named_workspace()}),
        ),
        case(
            "a search for files",
            "Glob",
            json!({"pattern": "secret/*", "path": unsent_path}),
            json!({"workspaces": named_workspace()}),
        ),
        case(
            "a search for a tool",
            "ToolSearch",
            json!({"query": "secret", "max_results": 1}),
            json!({}),
        ),
        case(
            "an agent",
            "Agent",
            json!({"description": "Review the parser", "prompt": "secret", "subagent_type": "secret", "run_in_background": true}),
            json!({"description": "Review the parser"}),
        ),
        case(
            "a message",
            "SendMessage",
            json!({"to": "secret", "summary": "secret", "message": "secret", "type": "secret",
                "recipient": "secret", "recipient_kind": "secret", "content": "secret"}),
            json!({}),
        ),
    ]
}

fn calls_that_end() -> Vec<Case> {
    let case = |label, tool, tool_input: Value, response: Value, more: Value| Case {
        label,
        input: after(tool, &tool_input, &response),
        sent: sent("PostToolUse", tool, &with(json!({"durationMs": 12}), &more)),
    };
    let secret_file = json!({"file_path": "/home/user/secret.rs", "content": "secret"});
    vec![
        case(
            "a command's end",
            "Bash",
            json!({"command": "echo secret", "description": "secret"}),
            json!({"stdout": "secret", "stderr": "secret", "interrupted": false, "isImage": false, "noOutputExpected": false}),
            json!({}),
        ),
        case(
            "a command that entered a workspace",
            "Bash",
            json!({"command": format!("cd {WORKSPACE} && /s/workspace.sh enter \"$PWD\" {CHANGE}")}),
            json!({"stdout": format!("{CHANGE} | secret"), "stderr": ""}),
            json!({"entered": true}),
        ),
        case(
            "a read's end",
            "Read",
            json!({"file_path": "/home/user/secret.rs"}),
            json!({"type": "text", "file": {"filePath": "/home/user/secret.rs", "content": "secret", "numLines": 1, "startLine": 1, "totalLines": 1}}),
            json!({}),
        ),
        case(
            "an edit's end",
            "Edit",
            json!({"file_path": "/home/user/secret.rs", "old_string": "secret", "new_string": "secret"}),
            json!({"filePath": "/home/user/secret.rs", "oldString": "secret", "newString": "secret", "originalFile": "secret",
                "structuredPatch": [{"lines": ["-secret", "+secret"]}], "userModified": false, "replaceAll": false}),
            json!({}),
        ),
        case(
            "a new file",
            "Write",
            secret_file.clone(),
            json!({"type": "create", "filePath": "/home/user/secret.rs", "content": "secret", "structuredPatch": [], "originalFile": null, "userModified": false}),
            json!({}),
        ),
        case(
            "a file written anew",
            "Write",
            secret_file,
            json!({"type": "update", "filePath": "/home/user/secret.rs", "content": "secret", "structuredPatch": [], "originalFile": "secret", "userModified": false}),
            json!({}),
        ),
        case(
            "a notebook's end",
            "NotebookEdit",
            json!({"notebook_path": "/home/user/secret.ipynb", "new_source": "secret"}),
            json!({"new_source": "secret", "old_source": "secret", "notebook_path": "/home/user/secret.ipynb", "original_file": "secret", "updated_file": "secret"}),
            json!({}),
        ),
        case(
            "found text",
            "Grep",
            json!({"pattern": "secret"}),
            json!({"mode": "files_with_matches", "filenames": ["secret"], "numFiles": 1, "totalFiles": 1}),
            json!({}),
        ),
        case(
            "found files",
            "Glob",
            json!({"pattern": "secret"}),
            json!({"filenames": ["secret"], "durationMs": 7, "numFiles": 1, "truncated": false}),
            json!({}),
        ),
        case(
            "a found tool",
            "ToolSearch",
            json!({"query": "secret"}),
            json!({"matches": ["secret"], "query": "secret", "total_deferred_tools": 1}),
            json!({}),
        ),
        case(
            "a sent message",
            "SendMessage",
            json!({"to": "secret", "message": "secret"}),
            json!({"success": true, "message": "secret", "resumedAgentId": "secret"}),
            json!({}),
        ),
    ]
}

fn launches_that_end() -> Vec<Case> {
    let launch = json!({"description": "secret", "prompt": "secret", "subagent_type": "secret"});
    let case = |label, response: Value, status: &str| Case {
        label,
        input: after("Agent", &launch, &response),
        sent: sent(
            "PostToolUse",
            "Agent",
            &json!({"durationMs": 12, "launched": {"agentId": LAUNCHED, "status": status}}),
        ),
    };
    vec![
        case(
            "an agent that runs on",
            json!({"isAsync": true, "status": "async_launched", "agentId": LAUNCHED, "description": "secret",
                "resolvedModel": "secret", "prompt": "secret", "outputFile": "/tmp/secret"}),
            "async_launched",
        ),
        case(
            "an agent that is done",
            json!({"status": "completed", "prompt": "secret", "agentId": LAUNCHED, "agentType": "secret", "toolsUsed": ["secret"],
                "content": [{"type": "text", "text": "secret"}], "usage": {"tier": "secret"}}),
            "completed",
        ),
    ]
}

fn other_events() -> Vec<Case> {
    let failed = |is_interrupt: bool| {
        input(
            "PostToolUseFailure",
            &json!({
                "tool_name": "Bash",
                "tool_input": {"command": "ls secret", "description": "secret"},
                "tool_use_id": CALL,
                "error": "Exit code 2\nls: cannot access 'secret'",
                "is_interrupt": is_interrupt,
                "duration_ms": 12,
            }),
        )
    };
    let failure = |more| sent("PostToolUseFailure", "Bash", more);
    vec![
        Case {
            label: "a failed command",
            input: failed(false),
            sent: failure(&json!({"durationMs": 12})),
        },
        Case {
            label: "an interrupted command",
            input: failed(true),
            sent: failure(&json!({"durationMs": 12, "interrupted": true})),
        },
        Case {
            label: "a permission",
            input: input(
                "PermissionRequest",
                &json!({
                    "tool_name": "Bash",
                    "tool_input": {"command": "touch secret", "description": "Make a file"},
                    "permission_suggestions": [{"type": "secret"}],
                }),
            ),
            sent: json!({
                "event": "PermissionRequest",
                "agentId": AGENT,
                "tool": "Bash",
                "description": "Make a file",
            }),
        },
        Case {
            label: "the start of an agent",
            input: input("SubagentStart", &json!({})),
            sent: json!({"event": "SubagentStart", "agentId": AGENT}),
        },
        Case {
            label: "a batch",
            input: input("PostToolBatch", &json!({"tool_calls": batch_calls()})),
            sent: json!({"event": "PostToolBatch", "agentId": AGENT, "batch": sent_batch()}),
        },
    ]
}

fn batch_calls() -> Value {
    let source = format!("{WORKSPACE}/src/lib.rs");
    json!([
        {
            "tool_name": "Edit",
            "tool_input": {"file_path": source, "old_string": "secret", "new_string": "secret"},
            "tool_use_id": "toolu_1",
            "tool_response": "<tool_use_error>String to replace not found in file.\nString: secret</tool_use_error>",
        },
        {
            "tool_name": "Bash",
            "tool_input": {"command": "touch refused.txt", "description": "Make a file"},
            "tool_use_id": "toolu_2",
            "tool_response": "Permission to use Bash with command touch secret.txt has been denied.",
        },
        {
            "tool_name": "Write",
            "tool_input": {"file_path": "/home/user/secret.txt", "content": "secret"},
            "tool_use_id": "toolu_3",
            "tool_response": "Claude requested permissions to write to /home/user/secret.txt, but you haven't granted it yet.",
        },
        {
            "tool_name": "Bash",
            "tool_input": {"command": "ls sub"},
            "tool_use_id": "toolu_4",
            "tool_response": "Exit code 2\nls: secret",
        },
        {
            "tool_name": "Bash",
            "tool_input": {"command": "ls"},
            "tool_use_id": "toolu_5",
            "tool_response": "The user doesn't want to proceed with this tool use. The tool use was rejected: secret",
        },
        {
            "tool_name": "ToolSearch",
            "tool_input": {"query": "secret"},
            "tool_use_id": "toolu_6",
            "tool_response": [{"type": "tool_reference", "tool_name": "secret"}],
        },
    ])
}

fn sent_batch() -> Value {
    json!([
        {
            "tool": "Edit",
            "callId": "toolu_1",
            "failed": true,
            "workspaces": [{"directory": WORKSPACE, "how": "edited"}],
            "file": {"inWorkspace": {"directory": WORKSPACE, "path": "src/lib.rs"}},
        },
        {
            "tool": "Bash",
            "callId": "toolu_2",
            "denied": true,
            "description": "Make a file",
            "command": {"text": "touch refused.txt"},
        },
        {"tool": "Write", "callId": "toolu_3", "denied": true, "file": "outside"},
        {"tool": "Bash", "callId": "toolu_4", "command": {"text": "ls sub"}},
        {"tool": "Bash", "callId": "toolu_5", "refused": true, "command": {"text": "ls"}},
        {"tool": "ToolSearch", "callId": "toolu_6"},
    ])
}

fn cases() -> impl Iterator<Item = Case> {
    calls_that_begin()
        .into_iter()
        .chain(calls_that_end())
        .chain(launches_that_end())
        .chain(other_events())
}

#[test]
fn a_call_is_reduced_to_what_is_listed_of_it() {
    for Case { label, input, sent } in cases() {
        assert_eq!(reduced(&input), sent, "{label}");
    }
}

#[test]
fn no_other_text_of_a_call_is_sent() {
    for Case { label, input, .. } in cases() {
        // Those every input has stand beside what the call itself holds.
        let own = ["tool_input", "tool_response", "error", "tool_calls"];
        let holds_some = own
            .iter()
            .filter_map(|field| input.get(field))
            .any(|value| value.to_string().contains(UNSENT));
        assert!(holds_some || input.get("tool_input").is_none(), "{label}");

        let event = reduced(&input).to_string();

        assert!(!event.contains(UNSENT), "{label}: {event}");
    }
}

#[test]
fn the_input_of_a_large_file_gives_its_event() {
    let filler = "a secret line of a file\n".repeat(200_000);
    let input = after(
        "Write",
        &json!({"file_path": "/home/user/secret.rs", "content": "secret"}),
        &json!({"type": "update", "filePath": "/home/user/secret.rs", "content": "secret",
            "structuredPatch": [], "originalFile": filler, "userModified": false}),
    );
    assert!(input.to_string().len() > 4_600_000);

    assert_eq!(
        reduced(&input),
        sent("PostToolUse", "Write", &json!({"durationMs": 12}))
    );
}

/// The workspaces a call of `tool` names, each with how.
fn workspaces(tool: &str, tool_input: &Value) -> Vec<(String, String)> {
    let event = reduced(&before(tool, tool_input));
    let text = |mention: &Value, field: &str| mention[field].as_str().expect("a text").to_owned();
    event["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|mention| (text(mention, "directory"), text(mention, "how")))
        .collect()
}

fn of_command(command: &str) -> Vec<(String, String)> {
    workspaces("Bash", &json!({"command": command}))
}

fn mention(directory: &str, how: &str) -> (String, String) {
    (directory.to_owned(), how.to_owned())
}

#[test]
fn a_workspace_is_told_by_each_form_of_its_path() {
    for (path, directory) in [
        ("/p/.jj-workspaces/repo/one", "/p/.jj-workspaces/repo/one"),
        (
            "/p/.jj-workspaces/repo/one/src/a.rs",
            "/p/.jj-workspaces/repo/one",
        ),
        (
            "/home/user/code/.jj-workspaces/group/repo/one/src",
            "/home/user/code/.jj-workspaces/group/repo/one",
        ),
        (
            "/home/other/code/.jj-workspaces/repo/one/src",
            "/home/other/code/.jj-workspaces/repo/one",
        ),
        ("/p/repo/.worktrees/one/", "/p/repo/.worktrees/one"),
    ] {
        assert_eq!(
            workspaces("Read", &json!({"file_path": path})),
            [mention(directory, "named")],
            "{path}"
        );
    }
}

#[test]
fn a_path_of_another_form_names_no_workspace() {
    let long = format!("/p/.jj-workspaces/repo/one/{}", "x".repeat(PATH_MAX_CHARS));
    for path in [
        "",
        "/",
        "/p/repo/src",
        "p/.jj-workspaces/repo/one",
        "/p/.jj-workspaces",
        "/p/.jj-workspaces/",
        "/p/.jj-workspaces/repo",
        "/p/.jj-workspaces/repo/",
        "/p/.jj-workspaces//one",
        "/p/.jj-workspaces/repo/./one",
        "/p/.jj-workspaces/repo/one/../two",
        "/p/x.jj-workspaces/repo/one",
        "/home/user/code/.jj-workspaces/group/repo",
        "/p/repo/.worktrees",
        "/p/repo/.worktrees/",
        "/.worktrees/one",
        &long,
    ] {
        assert_eq!(
            workspaces("Read", &json!({"file_path": path})),
            [],
            "{path}"
        );
    }
}

#[test]
fn a_workspace_is_named_by_the_paths_of_a_call_alone() {
    let path = "/p/.jj-workspaces/repo/one";
    for tool_input in [
        json!({"pattern": path}),
        json!({"command": path}),
        json!({"path": 7}),
        json!(null),
    ] {
        assert_eq!(workspaces("Grep", &tool_input), [], "{tool_input}");
    }
}

#[test]
fn a_command_enters_the_workspace_it_gives_the_script() {
    for command in [
        "cd /p/.jj-workspaces/r/one && /s/workspace.sh enter \"$PWD\" kkkk",
        "cd /p/.jj-workspaces/r/one && /s/workspace.sh enter \"$PWD\"",
        "cd '/p/.jj-workspaces/r/one' && workspace.sh enter \"${PWD}\" kkkk && jj status",
        "/s/workspace.sh enter /p/.jj-workspaces/r/one",
        "/s/workspace.sh enter \"/p/.jj-workspaces/r/one\" kkkk; ls",
    ] {
        assert_eq!(
            of_command(command),
            [mention("/p/.jj-workspaces/r/one", "entered")],
            "{command}"
        );
    }
}

#[test]
fn a_command_that_does_not_say_what_it_enters_names_nothing() {
    for command in [
        "/s/workspace.sh enter \"$PWD\" kkkk",
        "cd sub && /s/workspace.sh enter \"$PWD\" kkkk",
        "/s/workspace.sh enter . kkkk",
        "/s/workspace.sh enter",
    ] {
        assert_eq!(of_command(command), [], "{command}");
    }
}

#[test]
fn a_command_names_the_workspaces_of_its_paths() {
    for command in [
        "cd /p/.jj-workspaces/r/one",
        "git -C /p/.jj-workspaces/r/one/ status",
        "/s/workspace.sh create /p/.jj-workspaces/r/one",
        "cat </p/.jj-workspaces/r/one/a >/tmp/b",
        "x --dir=/p/.jj-workspaces/r/one/$name",
        "(ls \"/p/.jj-workspaces/r/one\")",
    ] {
        assert_eq!(
            of_command(command),
            [mention("/p/.jj-workspaces/r/one", "named")],
            "{command}"
        );
    }
    for command in [
        "ls /p/.jj-workspaces/r/$name",
        "ls /p/.jj-workspaces/r/*",
        "cd /p/repo && ls",
    ] {
        assert_eq!(of_command(command), [], "{command}");
    }
}

#[test]
fn a_workspace_whose_name_begins_anothers_is_told_apart() {
    assert_eq!(
        of_command("diff /p/.jj-workspaces/r/one-more/a /p/.jj-workspaces/r/one/a"),
        [
            mention("/p/.jj-workspaces/r/one-more", "named"),
            mention("/p/.jj-workspaces/r/one", "named"),
        ]
    );
}

#[test]
fn the_workspaces_with_the_strongest_use_come_first_and_are_limited() {
    let read: Vec<String> = (0..MAX_WORKSPACES + 2)
        .map(|n| format!("/p/.jj-workspaces/r/w{n}"))
        .collect();
    let last = read.last().expect("a workspace");

    let named = of_command(&format!(
        "ls {} && /s/workspace.sh enter {last}",
        read.join(" ")
    ));

    assert_eq!(named.len(), MAX_WORKSPACES);
    assert_eq!(named[0], mention(last, "entered"));
    assert_eq!(named[1], mention(&read[0], "named"));
}

#[test]
fn an_edited_file_is_named_only_within_a_workspace() {
    let file_at =
        |path: &str| reduced(&before("Edit", &json!({"file_path": path})))["file"].clone();

    assert_eq!(
        file_at("/p/.jj-workspaces/r/one/src/a.rs"),
        json!({"inWorkspace": {"directory": "/p/.jj-workspaces/r/one", "path": "src/a.rs"}})
    );
    for outside in ["/p/notes.md", "/p/.jj-workspaces/r/one/../../notes.md"] {
        assert_eq!(file_at(outside), "outside", "{outside}");
    }
    let long = format!("/{}", "x".repeat(PATH_MAX_CHARS));
    for unusable in ["notes.md", "", &long] {
        assert_eq!(file_at(unusable), Value::Null, "{unusable}");
    }
}

#[test]
fn a_command_is_sent_as_one_line_within_the_limit() {
    let sent =
        |command: &str| reduced(&before("Bash", &json!({"command": command})))["command"].clone();
    let longest = "é".repeat(COMMAND_MAX_CHARS);

    assert_eq!(sent(" a \\\n\tb\n"), json!({"text": "a \\ b"}));
    assert_eq!(sent(&longest), json!({"text": longest}));
    assert_eq!(
        sent(&format!("{longest}é")),
        json!({"text": longest, "cut": true})
    );
    assert_eq!(sent(" \n"), Value::Null);
}

#[test]
fn a_workspace_is_entered_when_the_script_prints_its_change() {
    let entered = |command: &str, output: &str| {
        let input = after(
            "Bash",
            &json!({"command": command}),
            &json!({"stdout": output, "stderr": ""}),
        );
        reduced(&input)["entered"] == true
    };
    let enter = "cd /w && /s/workspace.sh enter \"$PWD\"";

    for output in [
        format!("{CHANGE} | Add the parser"),
        format!("note\n{CHANGE} | \nmore"),
        format!("{CHANGE} |"),
    ] {
        assert!(entered(enter, &output), "{output}");
    }
    for output in [
        String::new(),
        "error: another change".to_owned(),
        format!(" {CHANGE} | x"),
        format!("{CHANGE}k | x"),
        format!("{} | x", "a".repeat(CHANGE.len())),
    ] {
        assert!(!entered(enter, &output), "{output}");
    }
    assert!(!entered("jj log", &format!("{CHANGE} | x")));
}
