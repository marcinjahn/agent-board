//! The one `--settings` argument of a launched program. Claude Code uses only the last
//! `--settings` it is given, whole, so the hook set is merged into the user's own.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use board_session_host::protocol::SessionLocation;
use serde_json::{Map, Value};

use crate::hook_set::HookSet;

const OPTION: &str = "--settings";
/// Ends the options: of `claude-cage` its own, of `claude` the ones before the prompt.
const SEPARATOR: &str = "--";
/// One argument is limited to 128 KiB, and the hook set needs a few of them.
const USER_SETTINGS_LIMIT: usize = 100 * 1024;

/// Why the user's `--settings` cannot take the hook set. No message quotes what the value holds.
#[derive(Debug, thiserror::Error)]
pub enum UnusableSettings {
    #[error("--settings has no value")]
    NoValue,
    #[error("cannot read the file given to --settings: {0}")]
    Unreadable(io::Error),
    #[error("the --settings value is not a JSON object")]
    NotAnObject,
    #[error("the --settings value is over 100 KiB")]
    TooLarge,
    #[error("the --settings value sets disableAllHooks")]
    HooksDisabled,
    #[error("hooks in the --settings value is not an object")]
    HooksNotAnObject,
    #[error("hooks.{0} in the --settings value is not a list")]
    EventNotAList(String),
}

/// The arguments the user gave a program, with their settings read and known to take a hook set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserArguments {
    /// The arguments before those of `claude`.
    own: Vec<OsString>,
    /// What the user's last `--settings` holds; empty without one.
    settings: Map<String, Value>,
    /// The arguments of `claude` without any `--settings`.
    others: Vec<OsString>,
}

impl UserArguments {
    /// Reads `args`, given by the user for the program of `location`. A settings file is read
    /// relative to `directory`, the session's. `events` are those of the hook set to come.
    ///
    /// # Errors
    ///
    /// Returns [`UnusableSettings`] when the user's value cannot take the hook set.
    pub fn read(
        location: SessionLocation,
        args: &[OsString],
        directory: &Path,
        events: impl IntoIterator<Item = &'static str>,
    ) -> Result<Self, UnusableSettings> {
        let (own, claude_args) = split_off_claude_args(location, args);
        let (value, others) = take_settings(claude_args)?;
        let settings = match value {
            Some(value) => read_settings(value, directory)?,
            None => Map::new(),
        };
        check_takes_hooks(&settings, events)?;
        Ok(Self {
            own,
            settings,
            others: others.into_iter().cloned().collect(),
        })
    }

    /// The arguments for the program, with exactly one `--settings`: the user's joined by `hooks`,
    /// whose events are those given to [`UserArguments::read`].
    #[must_use]
    pub fn with_hook_set(self, hooks: &HookSet) -> Vec<OsString> {
        let merged = Value::Object(merge(self.settings, hooks));
        let mut arranged = self.own;
        arranged.push(OPTION.into());
        arranged.push(merged.to_string().into());
        arranged.extend(self.others);
        arranged
    }
}

/// The arguments that come before those of `claude`, and those of `claude`. A cage's own end with
/// its first separator, which is added when there is none.
fn split_off_claude_args(
    location: SessionLocation,
    args: &[OsString],
) -> (Vec<OsString>, &[OsString]) {
    if location == SessionLocation::Host {
        return (Vec::new(), args);
    }
    if let Some(separator) = args.iter().position(|arg| arg == SEPARATOR) {
        let (own, claude) = args.split_at(separator + 1);
        (own.to_vec(), claude)
    } else {
        let mut own = args.to_vec();
        own.push(SEPARATOR.into());
        (own, &[])
    }
}

/// The value of the last `--settings` among `args`, and `args` without any of them.
fn take_settings(args: &[OsString]) -> Result<(Option<&OsStr>, Vec<&OsString>), UnusableSettings> {
    let options_end = args
        .iter()
        .position(|arg| arg == SEPARATOR)
        .unwrap_or(args.len());
    let (options, prompt) = args.split_at(options_end);

    let mut value = None;
    let mut others = Vec::new();
    let mut options = options.iter();
    while let Some(arg) = options.next() {
        if arg == OPTION {
            let next = options.next().ok_or(UnusableSettings::NoValue)?;
            value = Some(next.as_os_str());
        } else if let Some(attached) = arg
            .as_bytes()
            .strip_prefix(OPTION.as_bytes())
            .and_then(|rest| rest.strip_prefix(b"="))
        {
            value = Some(OsStr::from_bytes(attached));
        } else {
            others.push(arg);
        }
    }
    others.extend(prompt);
    Ok((value, others))
}

/// The settings `value` gives: inline JSON, or else the file it names.
fn read_settings(value: &OsStr, directory: &Path) -> Result<Map<String, Value>, UnusableSettings> {
    let text = match value.to_str().filter(|value| value.starts_with('{')) {
        Some(inline) => inline.to_owned(),
        None => fs::read_to_string(directory.join(value)).map_err(UnusableSettings::Unreadable)?,
    };
    let settings: Value = serde_json::from_str(&text).map_err(|_| UnusableSettings::NotAnObject)?;
    let compact_length = settings.to_string().len();
    let Value::Object(settings) = settings else {
        return Err(UnusableSettings::NotAnObject);
    };
    if compact_length > USER_SETTINGS_LIMIT {
        return Err(UnusableSettings::TooLarge);
    }
    Ok(settings)
}

/// Checks that hooks run with `settings`, and that entries of `events` can be added to them.
fn check_takes_hooks(
    settings: &Map<String, Value>,
    events: impl IntoIterator<Item = &'static str>,
) -> Result<(), UnusableSettings> {
    if settings.get("disableAllHooks") == Some(&Value::Bool(true)) {
        return Err(UnusableSettings::HooksDisabled);
    }
    let Some(hooks) = settings.get("hooks") else {
        return Ok(());
    };
    let Value::Object(hooks) = hooks else {
        return Err(UnusableSettings::HooksNotAnObject);
    };
    let not_a_list = |event: &&str| hooks.get(*event).is_some_and(|groups| !groups.is_array());
    match events.into_iter().find(not_a_list) {
        Some(event) => Err(UnusableSettings::EventNotAList(event.to_owned())),
        None => Ok(()),
    }
}

/// `settings`, which take hooks, with the entries of `hooks` behind the user's own of the same
/// event.
fn merge(mut settings: Map<String, Value>, hooks: &HookSet) -> Map<String, Value> {
    if let Value::Object(events) = settings
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
    {
        for (event, added) in hooks.events() {
            if let Value::Array(groups) = events
                .entry(event.as_str())
                .or_insert_with(|| Value::Array(Vec::new()))
            {
                groups.extend(added.as_array().into_iter().flatten().cloned());
            }
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStringExt;

    use serde_json::json;

    use super::*;
    use crate::hook_set::{HookCommand, HookPlace, hooked_events};
    use crate::pr_commands::PrCommands;

    const LOCATIONS: [SessionLocation; 2] = [SessionLocation::Host, SessionLocation::Cage];

    fn hooks() -> HookSet {
        let command = HookCommand::new(
            Path::new("/opt/board/bin/session-board"),
            &"work-1".parse().unwrap(),
            HookPlace::Host,
        );
        HookSet::new(&command, &PrCommands::default())
    }

    fn with_hook_set(
        location: SessionLocation,
        args: &[OsString],
        directory: &Path,
        hooks: &HookSet,
    ) -> Result<Vec<OsString>, UnusableSettings> {
        UserArguments::read(location, args, directory, hooked_events())
            .map(|arguments| arguments.with_hook_set(hooks))
    }

    fn words(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    /// The arguments of `location` that give `claude` the arguments `claude_args`.
    fn args_for(location: SessionLocation, claude_args: &[&str]) -> Vec<OsString> {
        let own: &[&str] = match location {
            SessionLocation::Host => &[],
            SessionLocation::Cage => &["--mode", "plan", "--"],
        };
        words(&[own, claude_args].concat())
    }

    fn arrange(location: SessionLocation, args: &[OsString]) -> Vec<OsString> {
        let directory = Path::new("/nonexistent");
        with_hook_set(location, args, directory, &hooks()).unwrap()
    }

    /// The one `--settings` value of `arranged`, and the arguments around it.
    fn settings_of(arranged: &[OsString]) -> (Value, Vec<OsString>) {
        let at = arranged.iter().position(|arg| arg == OPTION).unwrap();
        let mut others = arranged.to_vec();
        let taken: Vec<OsString> = others.drain(at..at + 2).collect();
        let value = serde_json::from_str(taken[1].to_str().unwrap()).unwrap();
        (value, others)
    }

    /// The hook set joined to `user`, the settings that have no hooks of their own.
    fn hooks_beside(user: Value) -> Value {
        let mut expected = user;
        expected["hooks"] = hooks().to_json()["hooks"].take();
        expected
    }

    /// Checks that each location gives `claude` one `--settings` holding `expected`, first, and
    /// the other arguments `rest` behind it.
    fn assert_arranged(claude_args: &[&str], expected: &Value, rest: &[&str]) {
        for location in LOCATIONS {
            let arranged = arrange(location, &args_for(location, claude_args));

            let at = args_for(location, &[]).len();
            assert_eq!(arranged[at], OPTION, "{location:?}");
            let (settings, others) = settings_of(&arranged);
            assert_eq!(settings.to_string(), expected.to_string(), "{location:?}");
            assert_eq!(others, args_for(location, rest), "{location:?}");
        }
    }

    fn refusal(value: &str) -> String {
        let mut reasons = LOCATIONS.map(|location| {
            let args = args_for(location, &["--settings", value]);
            with_hook_set(location, &args, Path::new("/nonexistent"), &hooks())
                .unwrap_err()
                .to_string()
        });
        assert_eq!(reasons[0], reasons[1]);
        std::mem::take(&mut reasons[0])
    }

    #[test]
    fn without_settings_of_the_user_the_hook_set_is_given_alone() {
        assert_arranged(
            &["--model", "opus"],
            &hooks().to_json(),
            &["--model", "opus"],
        );
        assert_arranged(&[], &hooks().to_json(), &[]);
    }

    #[test]
    fn inline_json_is_merged_in_both_forms() {
        let expected = hooks_beside(json!({"model": "opus"}));

        for claude_args in [
            &["-c", "--settings", r#"{"model":"opus"}"#][..],
            &["-c", r#"--settings={"model":"opus"}"#][..],
        ] {
            assert_arranged(claude_args, &expected, &["-c"]);
        }
    }

    #[test]
    fn a_file_is_read_relative_to_the_session_directory() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(
            directory.path().join("mine.json"),
            "{\n  \"model\": \"opus\"\n}\n",
        )
        .unwrap();
        let absolute = directory.path().join("mine.json");
        let attached = format!("--settings={}", absolute.display());

        for location in LOCATIONS {
            for claude_args in [&["--settings", "mine.json"][..], &[attached.as_str()][..]] {
                let args = args_for(location, claude_args);

                let arranged = with_hook_set(location, &args, directory.path(), &hooks()).unwrap();

                let (settings, others) = settings_of(&arranged);
                assert_eq!(settings, hooks_beside(json!({"model": "opus"})));
                assert_eq!(others, args_for(location, &[]));
            }
        }
    }

    #[test]
    fn of_two_values_the_last_counts_and_both_are_taken_out() {
        assert_arranged(
            &[
                "--settings",
                "/no/such/file",
                "--verbose",
                r#"--settings={"b":2}"#,
            ],
            &hooks_beside(json!({"b": 2})),
            &["--verbose"],
        );
    }

    #[test]
    fn the_users_hooks_of_an_event_come_first() {
        let own = json!({"matcher": "Edit", "hooks": [{"type": "command", "command": "fmt"}]});
        let user = json!({"hooks": {"PreToolUse": [own], "Setup": "kept"}});

        for location in LOCATIONS {
            let args = args_for(location, &["--settings", &user.to_string()]);

            let (settings, _) = settings_of(&arrange(location, &args));

            let ours = hooks().to_json();
            let before_tools = settings["hooks"]["PreToolUse"].as_array().unwrap();
            assert_eq!(before_tools[0], own, "{location:?}");
            assert_eq!(
                before_tools[1..],
                ours["hooks"]["PreToolUse"].as_array().unwrap()[..],
                "{location:?}"
            );
            assert_eq!(settings["hooks"]["Stop"], ours["hooks"]["Stop"]);
            assert_eq!(settings["hooks"]["Setup"], "kept");
        }
    }

    #[test]
    fn other_keys_and_their_order_are_kept() {
        let user = r#"{"zed":1,"hooks":{},"disableAllHooks":false,"alpha":{"y":1,"x":2}}"#;

        for location in LOCATIONS {
            let args = args_for(location, &["--settings", user]);

            let (settings, _) = settings_of(&arrange(location, &args));

            let keys: Vec<&String> = settings.as_object().unwrap().keys().collect();
            assert_eq!(keys, ["zed", "hooks", "disableAllHooks", "alpha"]);
            assert_eq!(settings["alpha"].to_string(), r#"{"y":1,"x":2}"#);
            assert_eq!(settings["disableAllHooks"], false);
            assert_eq!(settings["hooks"], hooks().to_json()["hooks"]);
        }
    }

    #[test]
    fn what_follows_claudes_separator_is_the_prompt() {
        assert_arranged(
            &["--", "--settings=x"],
            &hooks().to_json(),
            &["--", "--settings=x"],
        );
    }

    #[test]
    fn a_cage_without_a_separator_gets_one() {
        let args = words(&["--mode", "plan", "--settings", "cage-own"]);

        let arranged = arrange(SessionLocation::Cage, &args);

        assert_eq!(
            arranged[..6],
            words(&["--mode", "plan", "--settings", "cage-own", "--", OPTION])
        );
        assert_eq!(arranged.len(), 7);
    }

    #[test]
    fn settings_among_the_cages_own_arguments_are_left_alone() {
        let args = words(&["--settings", "cage-own", "--", "-c"]);

        let arranged = arrange(SessionLocation::Cage, &args);

        assert_eq!(
            arranged[..4],
            words(&["--settings", "cage-own", "--", OPTION])
        );
        assert_eq!(arranged[5..], words(&["-c"]));
    }

    #[test]
    fn the_words_of_a_started_session_keep_the_prompt_last() {
        let host = arrange(SessionLocation::Host, &words(&["--", "--settings"]));

        assert_eq!(host[0], OPTION);
        assert_eq!(host[2..], words(&["--", "--settings"]));

        for mount in [&[][..], &["--mount-cwd"][..]] {
            let own = [&["--mode", "auto"][..], mount, &["--"][..]].concat();
            let args = words(&[&own[..], &["--", "fix it"][..]].concat());

            let arranged = arrange(SessionLocation::Cage, &args);

            assert_eq!(arranged[..own.len()], words(&own));
            assert_eq!(arranged[own.len()], OPTION);
            assert_eq!(arranged[own.len() + 2..], words(&["--", "fix it"]));
        }
    }

    #[test]
    fn an_argument_that_is_not_utf_8_is_passed_on_untouched() {
        let odd = OsString::from_vec(b"--name=\xff".to_vec());

        for location in LOCATIONS {
            let mut args = args_for(location, &[]);
            args.push(odd.clone());

            let arranged = arrange(location, &args);

            assert_eq!(arranged.last(), Some(&odd), "{location:?}");
            assert_eq!(settings_of(&arranged).0, hooks().to_json());
        }
    }

    #[test]
    fn a_missing_value_is_unusable() {
        for location in LOCATIONS {
            for claude_args in [&["--settings"][..], &["--settings", "--", "hi"][..]] {
                let args = args_for(location, claude_args);

                let refused = with_hook_set(location, &args, Path::new("/"), &hooks());

                assert!(matches!(refused, Err(UnusableSettings::NoValue)));
            }
        }
    }

    #[test]
    fn a_value_that_is_not_utf_8_is_read_as_the_file_it_names() {
        let odd = OsString::from_vec(b"--settings=\xff".to_vec());

        for location in LOCATIONS {
            let mut args = args_for(location, &[]);
            args.push(odd.clone());

            let refused = with_hook_set(location, &args, Path::new("/nonexistent"), &hooks());

            assert!(matches!(refused, Err(UnusableSettings::Unreadable(_))));
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_unusable_and_not_named() {
        let reason = refusal("secret-name.json");

        assert!(
            reason.starts_with("cannot read the file given to --settings: "),
            "{reason}"
        );
        assert!(!reason.contains("secret-name"), "{reason}");
    }

    #[test]
    fn a_value_that_cannot_take_the_hook_set_says_why_without_quoting_it() {
        for (value, reason) in [
            ("{secret", "the --settings value is not a JSON object"),
            ("/dev/null", "the --settings value is not a JSON object"),
            (
                r#"{"disableAllHooks":true}"#,
                "the --settings value sets disableAllHooks",
            ),
            (
                r#"{"hooks":["secret"]}"#,
                "hooks in the --settings value is not an object",
            ),
            (
                r#"{"hooks":{"Stop":"secret"}}"#,
                "hooks.Stop in the --settings value is not a list",
            ),
        ] {
            assert_eq!(refusal(value), reason, "{value}");
        }
    }

    #[test]
    fn a_file_that_holds_no_object_is_unusable() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("list.json"), "[]").unwrap();
        let args = words(&["--settings", "list.json"]);

        let refused = with_hook_set(SessionLocation::Host, &args, directory.path(), &hooks());

        assert!(matches!(refused, Err(UnusableSettings::NotAnObject)));
    }

    #[test]
    fn a_value_is_limited_by_its_length_as_compact_json() {
        let framing = r#"{"a":""}"#.len();
        let largest = json!({"a": "x".repeat(USER_SETTINGS_LIMIT - framing)}).to_string();
        let too_large = json!({"a": "x".repeat(USER_SETTINGS_LIMIT - framing + 1)}).to_string();
        let padded = format!("{{{}}}", " ".repeat(USER_SETTINGS_LIMIT));

        for value in [largest.as_str(), padded.as_str()] {
            arrange(SessionLocation::Host, &words(&["--settings", value]));
        }
        assert_eq!(refusal(&too_large), "the --settings value is over 100 KiB");
    }
}
