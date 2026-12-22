//! The server's log: one line per event on the standard error stream, as the Python server wrote
//! them.

use std::fmt;
use std::io;

use board_core::time;
use jiff::Timestamp;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;

/// Writes `{time} board-server: {message}`: no level, no target and no spans. A message of several
/// lines is written as it is.
struct BoardLine;

impl<S, N> FormatEvent<S, N> for BoardLine
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        write!(
            writer,
            "{} board-server: ",
            time::format_millis(Timestamp::now())
        )?;
        context
            .field_format()
            .format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// Writes `session-board: {command}: {message}`, as the command's own failures are written.
struct CommandLine {
    command: &'static str,
}

impl<S, N> FormatEvent<S, N> for CommandLine
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        context: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        write!(writer, "session-board: {}: ", self.command)?;
        context
            .field_format()
            .format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// What says on standard error the warnings of the libraries a command calls in its own process.
pub(crate) fn of_command(command: &'static str) -> impl Subscriber + Send + Sync {
    tracing_subscriber::fmt()
        .event_format(CommandLine { command })
        .with_max_level(Level::WARN)
        .with_writer(io::stderr)
        .finish()
}

/// Sends every event to the standard error stream, which is not buffered, so each line is out as
/// soon as it is logged.
pub fn init() {
    tracing_subscriber::fmt()
        .event_format(BoardLine)
        .with_writer(io::stderr)
        .init();
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tracing_subscriber::fmt::MakeWriter;

    use super::*;

    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("buffer").extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl MakeWriter<'_> for Buffer {
        type Writer = Self;

        fn make_writer(&self) -> Self {
            self.clone()
        }
    }

    #[test]
    fn a_line_holds_the_time_the_prefix_and_the_bare_message() {
        let buffer = Buffer::default();
        let subscriber = tracing_subscriber::fmt()
            .event_format(BoardLine)
            .with_writer(buffer.clone())
            .finish();

        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!("cannot read the board:\n  broken");
        });

        let line = String::from_utf8(buffer.0.lock().expect("buffer").clone()).expect("UTF-8");
        let (stamp, message) = line.split_once(" board-server: ").expect("the prefix");
        assert_eq!(message, "cannot read the board:\n  broken\n");
        time::parse(stamp).expect("a timestamp");
        assert_eq!(stamp.len(), "2026-12-15T10:00:00.000Z".len());
        assert!(stamp.ends_with('Z'));
    }
}
