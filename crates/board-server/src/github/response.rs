//! An answer of GitHub's REST interface as `gh api --include` prints it: the status line and the
//! headers, an empty line, the body.
//!
//! `gh` fails for an unchanged answer as it does for a refused one, so the status line decides and
//! not how the program ended.

use std::process::ExitStatus;
use std::time::Duration;

use jiff::Timestamp;

use super::NotRead;
use super::program::Finished;

/// How `gh` ends when it has no login for the host.
const NO_LOGIN_EXIT: i32 = 4;

/// What a read gave, with what its answer told of the limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply<T> {
    pub outcome: Result<Answered<T>, Cause>,
    /// `None` when there was no answer, or one that did not tell. A failed read can have it.
    pub budget: Option<Budget>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answered<T> {
    /// `tag` goes with the next read of the same address.
    Fresh { value: T, tag: Option<Tag> },
    /// The answer is still the one whose tag was sent, which stays the tag to send.
    Unchanged,
}

/// How much of the hourly limit is left. GitHub keeps more than one count for the same login, told
/// apart by when they start anew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub remaining: u64,
    pub limit: u64,
    pub resets_at: Timestamp,
}

/// Why GitHub's REST interface gave nothing to read. No cause holds anything that `gh` printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Cause {
    #[error("the hourly limit is used up")]
    Limit { until: Option<Timestamp> },
    /// Too many reads in a short time; `wait` is how long GitHub asks for, if it does.
    #[error("GitHub asks for a slower pace")]
    Slowed { wait: Option<Duration> },
    /// Not there or not allowed, which GitHub does not tell apart.
    #[error("GitHub refuses the read")]
    Refused,
    #[error("gh did not answer in time")]
    Timeout,
    #[error("gh has no login")]
    NoLogin,
    #[error("the read failed")]
    Failed,
}

impl Cause {
    /// The word for it in the board's answers.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Limit { .. } => "limit",
            Self::Slowed { .. } => "slowed",
            Self::Refused => "refused",
            Self::Timeout => "timeout",
            Self::NoLogin => "no_login",
            Self::Failed => "failed",
        }
    }
}

/// The tag GitHub gives an answer. It goes into an argument of `gh`, so only one in the form of an
/// `ETag` with plain characters is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag(String);

impl Tag {
    const MAX_LENGTH: usize = 200;

    #[must_use]
    pub fn from_text(text: &str) -> Option<Self> {
        let value = text
            .strip_prefix("W/")
            .unwrap_or(text)
            .strip_prefix('"')?
            .strip_suffix('"')?;
        let is_plain = value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"+/=_.:-".contains(&byte));
        (is_plain && !value.is_empty() && text.len() <= Self::MAX_LENGTH)
            .then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<T> Reply<T> {
    pub(super) const fn not_read(cause: Cause) -> Self {
        Self {
            outcome: Err(cause),
            budget: None,
        }
    }

    /// What `finished` left, its body read by `read`. `was_tagged` says whether a tag was sent:
    /// without one there is nothing an answer could be unchanged from.
    pub(super) fn new(
        finished: Result<Finished, NotRead>,
        was_tagged: bool,
        read: impl FnOnce(&[u8]) -> Option<T>,
    ) -> Self {
        let finished = match finished {
            Ok(finished) => finished,
            Err(NotRead::TimedOut) => return Self::not_read(Cause::Timeout),
            Err(_) => return Self::not_read(Cause::Failed),
        };
        let Some(response) = Response::parse(&finished.output) else {
            return Self::not_read(without_status(finished.status));
        };
        let outcome = match response.status {
            200..=299 => read(response.body)
                .map(|value| Answered::Fresh {
                    value,
                    tag: response.header("etag").and_then(Tag::from_text),
                })
                .ok_or(Cause::Failed),
            304 if was_tagged => Ok(Answered::Unchanged),
            _ => Err(response.cause()),
        };
        Self {
            outcome,
            budget: response.budget(),
        }
    }
}

fn without_status(exit: ExitStatus) -> Cause {
    if exit.code() == Some(NO_LOGIN_EXIT) {
        Cause::NoLogin
    } else {
        Cause::Failed
    }
}

struct Response<'a> {
    status: u16,
    headers: Vec<(&'a str, &'a str)>,
    body: &'a [u8],
}

impl<'a> Response<'a> {
    /// `None` for output that does not begin with a status line.
    fn parse(output: &'a [u8]) -> Option<Self> {
        let (status_line, mut rest) = split_line(output);
        let (version, status) = std::str::from_utf8(status_line).ok()?.split_once(' ')?;
        if !version.starts_with("HTTP/") {
            return None;
        }
        let status = status.split(' ').next()?.parse().ok()?;
        let mut headers = Vec::new();
        while !rest.is_empty() {
            let (line, after) = split_line(rest);
            rest = after;
            if line.is_empty() {
                break;
            }
            let header = std::str::from_utf8(line).ok();
            headers.extend(header.and_then(|header| header.split_once(':')));
        }
        Some(Self {
            status,
            headers,
            body: rest,
        })
    }

    fn header(&self, name: &str) -> Option<&'a str> {
        self.headers
            .iter()
            .find(|(own, _)| own.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    }

    fn number(&self, name: &str) -> Option<u64> {
        self.header(name)?.parse().ok()
    }

    fn remaining(&self) -> Option<u64> {
        self.number("x-ratelimit-remaining")
    }

    fn resets_at(&self) -> Option<Timestamp> {
        let seconds = self.number("x-ratelimit-reset")?;
        Timestamp::from_second(seconds.try_into().ok()?).ok()
    }

    fn budget(&self) -> Option<Budget> {
        Some(Budget {
            remaining: self.remaining()?,
            limit: self.number("x-ratelimit-limit")?,
            resets_at: self.resets_at()?,
        })
    }

    /// Why an answer that is neither a success nor unchanged is none.
    fn cause(&self) -> Cause {
        let wait = self.number("retry-after").map(Duration::from_secs);
        match (self.status, self.remaining()) {
            (403 | 429, Some(0)) => Cause::Limit {
                until: self.resets_at(),
            },
            (403, None) if wait.is_none() => Cause::Refused,
            (403 | 429, _) => Cause::Slowed { wait },
            (401 | 404, _) => Cause::Refused,
            _ => Cause::Failed,
        }
    }
}

/// The first line without its end, and what follows it.
fn split_line(text: &[u8]) -> (&[u8], &[u8]) {
    let (line, rest) = match text.iter().position(|&byte| byte == b'\n') {
        Some(end) => (&text[..end], &text[end + 1..]),
        None => (text, &[][..]),
    };
    (line.strip_suffix(b"\r").unwrap_or(line), rest)
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::ExitStatusExt;

    use super::*;

    const RESET: i64 = 1_765_800_000;
    const LEAK: &str = "words only GitHub said";

    fn finished(exit: i32, output: &str) -> Finished {
        Finished {
            status: ExitStatus::from_raw(exit << 8),
            output: output.as_bytes().to_vec(),
        }
    }

    fn reply(exit: i32, output: &str) -> Reply<String> {
        Reply::new(Ok(finished(exit, output)), true, |body| {
            String::from_utf8(body.to_vec()).ok()
        })
    }

    fn budget(remaining: u64) -> Budget {
        Budget {
            remaining,
            limit: 5000,
            resets_at: Timestamp::from_second(RESET).expect("a time"),
        }
    }

    fn rate(remaining: u64) -> String {
        format!(
            "X-Ratelimit-Limit: 5000\r\nX-Ratelimit-Remaining: {remaining}\r\n\
             X-Ratelimit-Reset: {RESET}\r\n"
        )
    }

    #[test]
    fn a_success_gives_the_body_the_tag_and_what_is_left() {
        let output = format!(
            "HTTP/2.0 200 OK\r\nEtag: W/\"0a1b\"\r\n{}\r\nfirst\r\n\r\nsecond",
            rate(4999)
        );

        assert_eq!(
            reply(0, &output),
            Reply {
                outcome: Ok(Answered::Fresh {
                    value: "first\r\n\r\nsecond".to_owned(),
                    tag: Tag::from_text("W/\"0a1b\""),
                }),
                budget: Some(budget(4999)),
            }
        );
    }

    #[test]
    fn an_unchanged_answer_is_told_from_a_failure_by_its_status() {
        let output = format!(
            "HTTP/2.0 304 Not Modified\r\nEtag: \"0a1b\"\r\n{}\r\n",
            rate(4999)
        );

        let unchanged = reply(1, &output);
        assert_eq!(unchanged.outcome, Ok(Answered::Unchanged));
        assert_eq!(unchanged.budget, Some(budget(4999)));

        let untagged = Reply::new(Ok(finished(1, &output)), false, |_| Some(()));
        assert_eq!(untagged.outcome, Err(Cause::Failed));
    }

    #[test]
    fn each_status_has_its_cause() {
        let until = Some(Timestamp::from_second(RESET).expect("a time"));
        let minute = Some(Duration::from_secs(60));
        let retry = "Retry-After: 60\r\n";
        let cases = [
            ("403 Forbidden", rate(0), Cause::Limit { until }),
            ("429 Too Many Requests", rate(0), Cause::Limit { until }),
            (
                "403 Forbidden",
                format!("{retry}{}", rate(4000)),
                Cause::Slowed { wait: minute },
            ),
            (
                "403 Forbidden",
                retry.to_owned(),
                Cause::Slowed { wait: minute },
            ),
            ("403 Forbidden", rate(4000), Cause::Slowed { wait: None }),
            (
                "429 Too Many Requests",
                String::new(),
                Cause::Slowed { wait: None },
            ),
            ("403 Forbidden", String::new(), Cause::Refused),
            ("401 Unauthorized", rate(59), Cause::Refused),
            ("404 Not Found", rate(4000), Cause::Refused),
            ("500 Internal Server Error", rate(4000), Cause::Failed),
            ("502 Bad Gateway", String::new(), Cause::Failed),
        ];

        for (status, headers, cause) in cases {
            let read = reply(1, &format!("HTTP/2.0 {status}\r\n{headers}\r\n{LEAK}"));

            assert_eq!(read.outcome, Err(cause), "{status} {headers}");
            assert_eq!(read.budget.is_some(), headers.contains("Limit"));
            assert!(!cause.to_string().contains(LEAK));
        }
    }

    #[test]
    fn output_without_a_status_line_is_a_missing_login_or_a_failure() {
        for (exit, output, cause) in [
            (4, "", Cause::NoLogin),
            (4, LEAK, Cause::NoLogin),
            (1, "", Cause::Failed),
            (0, "{}", Cause::Failed),
            (0, "HTTP/2.0 ok", Cause::Failed),
            (1, "\n\n", Cause::Failed),
        ] {
            assert_eq!(reply(exit, output), Reply::not_read(cause), "{output:?}");
        }
    }

    #[test]
    fn a_program_that_gave_nothing_is_told_by_what_became_of_it() {
        for (why, cause) in [
            (NotRead::TimedOut, Cause::Timeout),
            (
                NotRead::NotStarted(std::io::ErrorKind::NotFound),
                Cause::Failed,
            ),
            (NotRead::Unreadable, Cause::Failed),
        ] {
            assert_eq!(
                Reply::new(Err(why), false, |_| Some(())),
                Reply::not_read(cause)
            );
        }
    }

    #[test]
    fn a_body_that_cannot_be_read_still_tells_what_is_left() {
        let output = format!("HTTP/2.0 200 OK\r\n{}\r\n{LEAK}", rate(12));

        let read: Reply<()> = Reply::new(Ok(finished(0, &output)), false, |_| None);

        assert_eq!(read.outcome, Err(Cause::Failed));
        assert_eq!(read.budget, Some(budget(12)));
    }

    #[test]
    fn only_a_plain_tag_is_kept() {
        for text in ["W/\"0a1b\"", "\"0a1b\"", "\"aZ09+/=_.:-\""] {
            assert_eq!(
                Tag::from_text(text).as_ref().map(Tag::as_str),
                Some(text),
                "{text}"
            );
        }
        let long = format!("\"{}\"", "a".repeat(200));
        for text in [
            "",
            "0a1b",
            "\"\"",
            "\"0a1b",
            "\"",
            "\"a b\"",
            "\"a\"b\"",
            "\"$(id)\"",
            "\"a\r\nX-Other: b\"",
            "--method",
            long.as_str(),
        ] {
            assert_eq!(Tag::from_text(text), None, "{text:?}");
        }
    }
}
