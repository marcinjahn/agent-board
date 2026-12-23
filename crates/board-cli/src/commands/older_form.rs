//! The older form of the commands on the board of a session, which began with the session's id.

use std::ffi::OsString;

/// `args`, a command line with the program's name, with a session's id in the place where the older
/// form has it, right after the command or the verb of `deployment`, turned into `--session <id>`.
/// Only a UUID counts as one there, as the ids of Claude Code's sessions are.
pub fn with_session_option(mut args: Vec<OsString>) -> Vec<OsString> {
    let place = match args.get(1).and_then(|command| command.to_str()) {
        Some("item" | "show" | "done" | "initiative") => 2,
        Some("deployment") => 3,
        _ => return args,
    };
    if args
        .get(place)
        .and_then(|id| id.to_str())
        .is_some_and(is_uuid)
    {
        args.insert(place, "--session".into());
    }
    args
}

fn is_uuid(text: &str) -> bool {
    let is_hex = |group: &str| group.bytes().all(|byte| byte.is_ascii_hexdigit());
    text.split('-').all(is_hex) && text.split('-').map(str::len).eq([8, 4, 4, 4, 12])
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3d";

    fn read(words: &[&str]) -> Vec<String> {
        let args = std::iter::once("session-board")
            .chain(words.iter().copied())
            .map(OsString::from)
            .collect();
        with_session_option(args)
            .into_iter()
            .skip(1)
            .map(|word| word.into_string().expect("UTF-8"))
            .collect()
    }

    /// Asserts that `command` followed by the id and `rest` is read as the same with the option.
    fn assert_read(command: &[&str], rest: &[&str]) {
        assert_eq!(
            read(&[command, &[SID], rest].concat()),
            [command, &["--session", SID], rest].concat()
        );
    }

    #[test]
    fn of_item_has_the_id_after_the_command() {
        assert_read(&["item"], &["a", r#"{"title": "A"}"#]);
    }

    #[test]
    fn of_show_has_the_id_after_the_command() {
        assert_read(&["show"], &[]);
    }

    #[test]
    fn of_done_has_the_id_after_the_command() {
        assert_read(&["done"], &["a", "-- did it"]);
    }

    #[test]
    fn of_initiative_has_the_id_after_the_command() {
        assert_read(&["initiative"], &["/work/plan"]);
        assert_read(&["initiative"], &["--none"]);
    }

    #[test]
    fn of_deployment_hub_has_the_id_after_the_verb() {
        assert_read(&["deployment", "hub"], &["--none"]);
    }

    #[test]
    fn of_deployment_add_has_the_id_after_the_verb() {
        assert_read(&["deployment", "add"], &["https://example.org", "--title"]);
    }

    #[test]
    fn of_deployment_state_has_the_id_after_the_verb() {
        assert_read(&["deployment", "state"], &["row", "deploying"]);
    }

    #[test]
    fn of_deployment_run_has_the_id_after_the_verb() {
        assert_read(&["deployment", "run"], &["row", "url", "running"]);
    }

    #[test]
    fn of_deployment_note_has_the_id_after_the_verb() {
        assert_read(&["deployment", "note"], &["row", "text"]);
    }

    #[test]
    fn of_deployment_list_has_the_id_after_the_verb() {
        assert_read(&["deployment", "list"], &["--all"]);
    }

    #[test]
    fn has_the_id_in_no_other_place() {
        for line in [
            &["item", "a", SID][..],
            &["done", "a", SID],
            &["show", "--session", SID],
            &["deployment", SID, "hub"],
            &["deployment", "note", "row", SID],
        ] {
            assert_eq!(read(line), line);
        }
    }

    #[test]
    fn is_not_known_to_the_commands_that_take_an_id_themselves() {
        for command in ["session", "watch", "stats", "lifeline", "launch"] {
            assert_eq!(read(&[command, SID]), [command, SID]);
        }
    }

    #[test]
    fn has_a_uuid_for_the_id() {
        assert!(is_uuid(SID));
        assert!(is_uuid(&SID.to_uppercase()));
        for text in [
            "",
            "s1",
            "3f1c2a9e7b4d4e2a9c615d8f0a1b2c3d",
            "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3",
            "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3d-",
            "3f1c2a9g-7b4d-4e2a-9c61-5d8f0a1b2c3d",
            "3f1c2a9-e7b4d-4e2a-9c61-5d8f0a1b2c3d",
        ] {
            assert!(!is_uuid(text), "{text}");
        }
    }
}
