//! The terminal command: the command line that opens a program in a terminal window, and the
//! shell quoting of the words handed to it.

/// Quotes `word` so that a POSIX shell reads it back as that one word, whatever it holds.
///
/// The word is always quoted, even when it needs no quoting.
#[must_use]
pub fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// A command line to which the words of a program are appended, each quoted for the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCommand {
    setting: String,
}

impl TerminalCommand {
    /// The terminal command written as `setting`, for example `alacritty -e`.
    #[must_use]
    pub fn new(setting: impl Into<String>) -> Self {
        Self {
            setting: setting.into(),
        }
    }

    /// The terminal's program: the first whitespace-separated word of the setting, `None` when
    /// the setting is blank.
    #[must_use]
    pub fn program(&self) -> Option<&str> {
        self.setting.split_whitespace().next()
    }

    /// The command line that runs `words` in the terminal: the setting, then each word quoted
    /// for the shell, all separated by single spaces.
    #[must_use]
    pub fn line(&self, words: &[String]) -> String {
        let mut line = self.setting.clone();
        for word in words {
            line.push(' ');
            line.push_str(&shell_quote(word));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn quotes_every_word_even_a_plain_one() {
        assert_eq!(shell_quote("plain"), "'plain'");
        assert_eq!(shell_quote("/home/user/code"), "'/home/user/code'");
    }

    #[test]
    fn quotes_the_empty_word() {
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn quotes_what_the_shell_would_interpret() {
        for (word, quoted) in [
            ("two words", "'two words'"),
            ("it's", r"'it'\''s'"),
            ("'", r"''\'''"),
            (r#"say "hi""#, r#"'say "hi"'"#),
            ("$(touch x)", "'$(touch x)'"),
            ("$HOME", "'$HOME'"),
            ("`echo y`", "'`echo y`'"),
            (r"back\slash", r"'back\slash'"),
            ("two\nlines", "'two\nlines'"),
            ("*", "'*'"),
        ] {
            assert_eq!(shell_quote(word), quoted, "quoting {word:?}");
        }
    }

    #[test]
    fn the_program_is_the_first_word_of_the_setting() {
        assert_eq!(
            TerminalCommand::new("alacritty -e").program(),
            Some("alacritty")
        );
        assert_eq!(
            TerminalCommand::new("  /usr/bin/foot\t--app-id x ").program(),
            Some("/usr/bin/foot")
        );
        assert_eq!(TerminalCommand::new("kitty").program(), Some("kitty"));
    }

    #[test]
    fn a_blank_setting_has_no_program() {
        assert_eq!(TerminalCommand::new("").program(), None);
        assert_eq!(TerminalCommand::new("  \t").program(), None);
    }

    #[test]
    fn the_line_appends_the_quoted_words_to_the_setting() {
        let words = ["launch", "", "it's"].map(str::to_owned);
        assert_eq!(
            TerminalCommand::new("alacritty -e").line(&words),
            r"alacritty -e 'launch' '' 'it'\''s'"
        );
    }

    #[test]
    fn the_line_without_words_is_the_setting() {
        assert_eq!(
            TerminalCommand::new("alacritty -e").line(&[]),
            "alacritty -e"
        );
    }

    #[test]
    fn a_shell_hands_the_words_over_intact() {
        let scratch = tempfile::tempdir().unwrap();
        let words = [
            "/tmp/it's a \"dir\"",
            "$(touch x) `echo y` 'z'",
            "",
            "--",
            "line one\nline two",
        ]
        .map(str::to_owned);
        let line = TerminalCommand::new(r"printf '%s\0'").line(&words);

        let output = Command::new("/bin/sh")
            .arg("-c")
            .arg(&line)
            .current_dir(scratch.path())
            .output()
            .unwrap();

        assert!(output.status.success());
        let received: Vec<&[u8]> = output
            .stdout
            .strip_suffix(b"\0")
            .unwrap()
            .split(|byte| *byte == 0)
            .collect();
        let expected: Vec<&[u8]> = words.iter().map(String::as_bytes).collect();
        assert_eq!(received, expected);
        assert!(!scratch.path().join("x").exists());
    }
}
