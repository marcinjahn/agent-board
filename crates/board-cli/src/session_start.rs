//! What the `SessionStart` hooks that give a session a text share.

use serde_json::json;

/// The environment variable in which Claude Code names how it was started. It is not documented:
/// should a later Claude Code drop or rename it, a headless run is given what any other run is and
/// nothing else breaks.
const ENTRYPOINT_VARIABLE: &str = "CLAUDE_CODE_ENTRYPOINT";

/// The value of [`ENTRYPOINT_VARIABLE`] under `claude -p`, which is a headless run.
const HEADLESS_ENTRYPOINT: &str = "sdk-cli";

/// How the Claude Code that runs this hook was started, if it says so.
pub(crate) fn entrypoint() -> Option<String> {
    std::env::var(ENTRYPOINT_VARIABLE).ok()
}

/// Whether a run started as `entrypoint` is a headless one, which has no user to owe anything to.
pub(crate) fn is_headless(entrypoint: Option<&str>) -> bool {
    entrypoint == Some(HEADLESS_ENTRYPOINT)
}

/// What a hook prints to add `text` to the session's context: JSON that ends with a newline.
pub(crate) fn adding_context(text: &str) -> String {
    let mut output = json!({
        "hookSpecificOutput": {
            "hookEventName": "SessionStart",
            "additionalContext": text,
        }
    })
    .to_string();
    output.push('\n');
    output
}
