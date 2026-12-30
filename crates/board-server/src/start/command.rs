//! The launcher's words for starting a session, and the rule for when a cage must mount the
//! session's directory.

use std::path::Path;
use std::str::FromStr;

use board_core::config::StartSettings;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SessionName;

use crate::resumed_starts::ResumedStartId;

/// The permission modes of a session in a cage, named as agent-cage names them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum CageMode {
    #[default]
    Auto,
    Default,
    AcceptEdits,
    Plan,
    DontAsk,
    Bypass,
}

impl CageMode {
    /// Every mode, in the order the page offers them.
    pub(crate) const ALL: [Self; 6] = [
        Self::Auto,
        Self::Default,
        Self::AcceptEdits,
        Self::Plan,
        Self::DontAsk,
        Self::Bypass,
    ];

    /// The name agent-cage and the page use for this mode.
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Default => "default",
            Self::AcceptEdits => "accept-edits",
            Self::Plan => "plan",
            Self::DontAsk => "dont-ask",
            Self::Bypass => "bypass",
        }
    }
}

/// The text is not the name of a cage mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("mode must be one of auto, default, accept-edits, plan, dont-ask, bypass")]
pub(crate) struct UnknownCageMode;

impl FromStr for CageMode {
    type Err = UnknownCageMode;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str() == text)
            .ok_or(UnknownCageMode)
    }
}

/// Where a started session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartLocation {
    Host,
    Cage(CageMode),
}

impl StartLocation {
    /// Where the session runs, whatever the mode of its cage.
    pub const fn session_location(self) -> SessionLocation {
        match self {
            Self::Host => SessionLocation::Host,
            Self::Cage(_) => SessionLocation::Cage,
        }
    }
}

/// Whether `directory` is the home directory itself, in whose place a cage has a scratch
/// directory.
///
/// `directory` is canonical; the home is compared as configured, component by component.
pub(crate) fn is_home(directory: &Path, settings: &StartSettings) -> bool {
    settings.home.as_deref() == Some(directory)
}

/// Whether a cage has to be told to mount `directory`, because agent-cage does not already
/// reach it: it is neither the home directory itself nor at or under one of the work roots.
///
/// `directory` is canonical; the roots are compared as configured, component by component.
pub(crate) fn needs_mount_cwd(directory: &Path, settings: &StartSettings) -> bool {
    !is_home(directory, settings)
        && !settings
            .cage_work_roots
            .iter()
            .any(|root| directory.starts_with(root))
}

/// What the program of a started session is given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Given {
    Nothing,
    /// The first prompt.
    Prompt(String),
    /// The conversation to resume.
    Conversation {
        /// Its session id, which does not begin with a hyphen, as that would make it an option.
        sid: String,
        /// The resumed start this is, which the launcher is told and the program is not.
        resumed_start: ResumedStartId,
    },
}

impl Given {
    /// The id of the resumed start, `None` for a start from the page's form.
    pub const fn resumed_start(&self) -> Option<&ResumedStartId> {
        match self {
            Self::Conversation { resumed_start, .. } => Some(resumed_start),
            Self::Nothing | Self::Prompt(_) => None,
        }
    }
}

/// The words that start a session, behind the terminal command if it opens in a window: the
/// launcher, its options and the program's arguments. Without a window the launcher is told that it
/// has no terminal.
///
/// A prompt follows `--`, so that one starting with `-` is never read as an option. In a cage the
/// launcher drops the first `--` and `claude-cage` the second, which leaves `claude` the prompt
/// behind its own. A conversation is named by an option, so no `--` may reach `claude` before it.
pub(crate) fn launcher_words(
    launcher: &Path,
    name: &SessionName,
    directory: &str,
    location: StartLocation,
    given: &Given,
    in_window: bool,
    settings: &StartSettings,
) -> Vec<String> {
    let mut words = vec![
        launcher.to_string_lossy().into_owned(),
        "launch".to_owned(),
        match location {
            StartLocation::Host => "--host",
            StartLocation::Cage(_) => "--cage",
        }
        .to_owned(),
        "--name".to_owned(),
        name.to_string(),
        "--cwd".to_owned(),
        directory.to_owned(),
    ];
    if let Some(resumed_start) = given.resumed_start() {
        words.push("--resumed-start".to_owned());
        words.push(resumed_start.as_str().to_owned());
    }
    if !in_window {
        words.push("--no-terminal".to_owned());
    }
    words.push("--".to_owned());
    match location {
        StartLocation::Host => {}
        StartLocation::Cage(mode) => {
            words.push("--mode".to_owned());
            words.push(mode.as_str().to_owned());
            if needs_mount_cwd(Path::new(directory), settings) {
                words.push("--mount-cwd".to_owned());
            }
            if matches!(given, Given::Prompt(_)) {
                words.push("--".to_owned());
            }
        }
    }
    match given {
        Given::Nothing => {}
        Given::Prompt(prompt) => words.extend(["--".to_owned(), prompt.clone()]),
        Given::Conversation { sid, .. } => words.extend(["--resume".to_owned(), sid.clone()]),
    }
    words
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const LAUNCHER: &str = "/opt/board/bin/agent-board";

    fn settings() -> StartSettings {
        StartSettings::defaults(Some(Path::new("/home/user")))
    }

    fn name() -> SessionName {
        "work-1".parse().unwrap()
    }

    fn words(directory: &str, location: StartLocation, prompt: Option<&str>) -> Vec<String> {
        let given = prompt.map_or(Given::Nothing, |prompt| Given::Prompt(prompt.to_owned()));
        words_given(directory, location, &given)
    }

    fn words_given(directory: &str, location: StartLocation, given: &Given) -> Vec<String> {
        words_opening(true, directory, location, given)
    }

    fn words_opening(
        in_window: bool,
        directory: &str,
        location: StartLocation,
        given: &Given,
    ) -> Vec<String> {
        launcher_words(
            Path::new(LAUNCHER),
            &name(),
            directory,
            location,
            given,
            in_window,
            &settings(),
        )
    }

    fn strs(words: &[String]) -> Vec<&str> {
        words.iter().map(String::as_str).collect()
    }

    #[test]
    fn a_host_without_a_prompt_ends_at_the_separator() {
        let words = words("/home/user/code/app", StartLocation::Host, None);

        assert_eq!(
            strs(&words),
            [
                LAUNCHER,
                "launch",
                "--host",
                "--name",
                "work-1",
                "--cwd",
                "/home/user/code/app",
                "--",
            ]
        );
    }

    #[test]
    fn a_host_with_a_prompt_gives_it_after_a_second_separator() {
        let words = words("/home/user/code/app", StartLocation::Host, Some("-fix it"));

        assert_eq!(
            strs(&words),
            [
                LAUNCHER,
                "launch",
                "--host",
                "--name",
                "work-1",
                "--cwd",
                "/home/user/code/app",
                "--",
                "--",
                "-fix it",
            ]
        );
    }

    #[test]
    fn a_host_never_gets_a_permission_flag() {
        for prompt in [None, Some("go")] {
            let words = words("/elsewhere", StartLocation::Host, prompt);

            assert!(!words.iter().any(|word| word.starts_with("--mode")));
            assert!(!words.iter().any(|word| word.contains("permission")));
            assert!(!words.contains(&"--mount-cwd".to_owned()));
        }
    }

    #[test]
    fn a_cage_gives_each_mode() {
        for mode in CageMode::ALL {
            let words = words("/home/user/code/app", StartLocation::Cage(mode), None);

            assert_eq!(
                strs(&words),
                [
                    LAUNCHER,
                    "launch",
                    "--cage",
                    "--name",
                    "work-1",
                    "--cwd",
                    "/home/user/code/app",
                    "--",
                    "--mode",
                    mode.as_str(),
                ]
            );
        }
    }

    #[test]
    fn a_cage_with_a_prompt_separates_it_once_for_each_program_that_drops_a_separator() {
        for mode in CageMode::ALL {
            let words = words(
                "/home/user/code/app",
                StartLocation::Cage(mode),
                Some("--dangerous"),
            );

            assert_eq!(
                strs(&words),
                [
                    LAUNCHER,
                    "launch",
                    "--cage",
                    "--name",
                    "work-1",
                    "--cwd",
                    "/home/user/code/app",
                    "--",
                    "--mode",
                    mode.as_str(),
                    "--",
                    "--",
                    "--dangerous",
                ]
            );
        }
    }

    #[test]
    fn a_cage_outside_the_roots_mounts_its_directory() {
        let words = words("/srv/project", StartLocation::Cage(CageMode::Plan), None);

        assert_eq!(
            strs(&words)[8..],
            ["--mode", "plan", "--mount-cwd"],
            "{words:?}"
        );
    }

    #[test]
    fn the_mount_comes_before_the_prompt() {
        let words = words(
            "/srv/project",
            StartLocation::Cage(CageMode::Auto),
            Some("hello"),
        );

        assert_eq!(
            strs(&words)[8..],
            ["--mode", "auto", "--mount-cwd", "--", "--", "hello"]
        );
    }

    #[test]
    fn a_conversation_to_resume_is_an_option_with_no_separator_of_its_own() {
        let resumed_start = ResumedStartId::random().unwrap();
        let id = resumed_start.as_str().to_owned();
        let given = Given::Conversation {
            sid: "s-1".to_owned(),
            resumed_start,
        };
        let host = words_given("/srv/project", StartLocation::Host, &given);
        let cage = words_given("/srv/project", StartLocation::Cage(CageMode::Plan), &given);

        let told_to_the_launcher = ["--resumed-start", id.as_str(), "--"];
        assert_eq!(strs(&host)[7..10], told_to_the_launcher);
        assert_eq!(strs(&cage)[7..10], told_to_the_launcher);
        assert_eq!(strs(&host)[10..], ["--resume", "s-1"]);
        assert_eq!(
            strs(&cage)[10..],
            ["--mode", "plan", "--mount-cwd", "--resume", "s-1"]
        );
    }

    #[test]
    fn without_a_window_only_the_launcher_is_told_that_it_has_no_terminal() {
        let resumed = Given::Conversation {
            sid: "s-1".to_owned(),
            resumed_start: ResumedStartId::random().unwrap(),
        };
        for given in [Given::Nothing, Given::Prompt("go".to_owned()), resumed] {
            for location in [StartLocation::Host, StartLocation::Cage(CageMode::Plan)] {
                let mut words = words_opening(false, "/srv/project", location, &given);

                let first_separator = words.iter().position(|word| word == "--").unwrap();
                assert_eq!(words.remove(first_separator - 1), "--no-terminal");
                assert_eq!(words, words_given("/srv/project", location, &given));
            }
        }
    }

    #[test]
    fn a_cage_in_the_home_directory_does_not_mount_it() {
        let words = words(
            "/home/user",
            StartLocation::Cage(CageMode::Auto),
            Some("hi"),
        );

        assert_eq!(strs(&words)[8..], ["--mode", "auto", "--", "--", "hi"]);
    }

    #[test]
    fn the_launcher_path_and_directory_are_passed_unchanged() {
        let words = launcher_words(
            Path::new("/opt/my board/bin/agent-board"),
            &name(),
            "/tmp/it's a \"dir\"",
            StartLocation::Host,
            &Given::Nothing,
            true,
            &settings(),
        );

        assert_eq!(words[0], "/opt/my board/bin/agent-board");
        assert_eq!(words[6], "/tmp/it's a \"dir\"");
    }

    #[test]
    fn a_directory_inside_a_root_needs_no_mount() {
        assert!(!needs_mount_cwd(
            Path::new("/home/user/code/app/src"),
            &settings()
        ));
    }

    #[test]
    fn a_root_itself_needs_no_mount() {
        for root in ["code", "code-private", "triage-issues", "tmp"] {
            let directory = Path::new("/home/user").join(root);

            assert!(!needs_mount_cwd(&directory, &settings()), "{directory:?}");
        }
    }

    #[test]
    fn a_directory_outside_the_roots_needs_a_mount() {
        assert!(needs_mount_cwd(Path::new("/srv/project"), &settings()));
        assert!(needs_mount_cwd(Path::new("/"), &settings()));
    }

    #[test]
    fn the_home_directory_itself_needs_no_mount() {
        assert!(!needs_mount_cwd(Path::new("/home/user"), &settings()));
    }

    #[test]
    fn a_directory_under_home_outside_the_roots_needs_a_mount() {
        assert!(needs_mount_cwd(
            Path::new("/home/user/Documents"),
            &settings()
        ));
        assert!(needs_mount_cwd(
            Path::new("/home/user/.config/x"),
            &settings()
        ));
    }

    #[test]
    fn a_root_does_not_match_a_sibling_that_starts_with_its_name() {
        let settings = StartSettings {
            cage_work_roots: vec![PathBuf::from("/a/b")],
            ..settings()
        };

        assert!(!needs_mount_cwd(Path::new("/a/b/c"), &settings));
        assert!(needs_mount_cwd(Path::new("/a/bc"), &settings));
        assert!(needs_mount_cwd(Path::new("/a"), &settings));
    }

    #[test]
    fn without_a_home_directory_only_the_roots_count() {
        let settings = StartSettings {
            cage_work_roots: vec![PathBuf::from("/work")],
            home: None,
            ..settings()
        };

        assert!(!needs_mount_cwd(Path::new("/work/app"), &settings));
        assert!(needs_mount_cwd(Path::new("/home/user"), &settings));
    }

    #[test]
    fn cage_modes_round_trip_through_their_names() {
        for mode in CageMode::ALL {
            assert_eq!(mode.as_str().parse::<CageMode>(), Ok(mode));
        }
        assert_eq!(
            CageMode::ALL.map(CageMode::as_str),
            [
                "auto",
                "default",
                "accept-edits",
                "plan",
                "dont-ask",
                "bypass"
            ]
        );
    }

    #[test]
    fn the_default_cage_mode_is_auto() {
        assert_eq!(CageMode::default(), CageMode::Auto);
    }

    #[test]
    fn an_unknown_cage_mode_names_the_valid_ones() {
        for text in ["", "Auto", "acceptEdits", "yolo", " auto"] {
            let error = text.parse::<CageMode>().unwrap_err();

            assert_eq!(
                error.to_string(),
                format!(
                    "mode must be one of {}",
                    CageMode::ALL.map(CageMode::as_str).join(", ")
                )
            );
        }
    }
}
