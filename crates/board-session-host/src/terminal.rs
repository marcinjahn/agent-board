//! The terminal a viewer runs in: raw mode, its size, and its input and output.

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{BorrowedFd, OwnedFd};
use std::thread;
use std::time::Duration;

use rustix::termios::{OptionalActions, Termios, Winsize};
use tokio::sync::{mpsc, oneshot};

use crate::Size;

const INPUT_CHUNK: usize = 4096;
const QUEUED_CHUNKS: usize = 16;
/// How long a thread waits before retrying on a terminal that is not ready, because a descriptor
/// shared with another program may have been made non-blocking.
const NOT_READY_BACKOFF: Duration = Duration::from_millis(5);

/// A terminal switched to raw mode. The settings saved before are written back by [`restore`] and
/// on drop.
///
/// [`restore`]: RawMode::restore
#[derive(Debug)]
pub struct RawMode {
    fd: OwnedFd,
    saved: Termios,
}

impl RawMode {
    /// Saves the settings of the terminal on `fd` and switches it to raw mode.
    ///
    /// Typed-ahead input is kept.
    ///
    /// # Errors
    ///
    /// Fails when `fd` is not a terminal.
    pub fn enter(fd: BorrowedFd<'_>) -> io::Result<Self> {
        let fd = fd.try_clone_to_owned()?;
        let saved = rustix::termios::tcgetattr(&fd)?;
        let mut raw = saved.clone();
        raw.make_raw();
        rustix::termios::tcsetattr(&fd, OptionalActions::Now, &raw)?;
        Ok(Self { fd, saved })
    }

    /// Writes back exactly the settings saved by [`enter`](RawMode::enter).
    ///
    /// # Errors
    ///
    /// Fails when the terminal rejects the settings, for example because it is gone.
    pub fn restore(&self) -> io::Result<()> {
        rustix::termios::tcsetattr(&self.fd, OptionalActions::Now, &self.saved)?;
        Ok(())
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// The settings of the terminal on `fd`.
///
/// # Errors
///
/// Fails when `fd` is not a terminal.
pub fn settings(fd: BorrowedFd<'_>) -> io::Result<Termios> {
    Ok(rustix::termios::tcgetattr(fd)?)
}

/// Applies `settings` to the terminal on `fd` at once.
///
/// # Errors
///
/// Fails when `fd` is not a terminal, or the terminal rejects the settings, for example because it
/// is gone or its process group is orphaned.
pub fn apply_settings(fd: BorrowedFd<'_>, settings: &Termios) -> io::Result<()> {
    rustix::termios::tcsetattr(fd, OptionalActions::Now, settings)?;
    Ok(())
}

/// The size of the terminal on `fd`.
///
/// # Errors
///
/// Fails when `fd` is not a terminal.
pub fn window_size(fd: BorrowedFd<'_>) -> io::Result<Size> {
    let size = rustix::termios::tcgetwinsize(fd)?;
    Ok(Size {
        cols: size.ws_col,
        rows: size.ws_row,
    })
}

/// Sets the size of the terminal on `fd`, which signals its foreground process group when it
/// changes.
///
/// # Errors
///
/// Fails when `fd` is not a terminal.
pub fn set_window_size(fd: BorrowedFd<'_>, size: Size) -> io::Result<()> {
    rustix::termios::tcsetwinsize(
        fd,
        Winsize {
            ws_row: size.rows,
            ws_col: size.cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    Input(Vec<u8>),
    /// The terminal can no longer be read or written.
    Gone,
}

#[derive(Debug, thiserror::Error)]
#[error("the terminal is gone")]
pub struct TerminalGone;

/// Moves bytes between a terminal and async code on two dedicated threads.
///
/// The threads use unbuffered duplicates of the given descriptors rather than tokio's stdin and
/// stdout: tokio keeps a blocking stdin read alive that delays runtime shutdown, and a terminal
/// that blocks on writes has to slow the session down.
#[derive(Debug)]
pub struct TerminalLink {
    events: mpsc::Receiver<TerminalEvent>,
    gone: bool,
    output: mpsc::Sender<Vec<u8>>,
    writer_done: oneshot::Receiver<()>,
}

impl TerminalLink {
    /// Starts the threads on duplicates of `input` and `output`.
    ///
    /// The reader sends [`TerminalEvent::Input`] chunks of up to 4096 bytes, then
    /// [`TerminalEvent::Gone`] on end of file or any read error. The writer writes every queued
    /// chunk fully, then sends `Gone` on the first write error. The output queue holds 16 chunks,
    /// so a slow terminal slows [`write`](TerminalLink::write) and [`reserve`](TerminalLink::reserve).
    ///
    /// The reader thread is not joined: it may stay blocked in `read` until the process exits.
    ///
    /// # Errors
    ///
    /// Fails when a descriptor cannot be duplicated or a thread cannot be started.
    pub fn new(input: BorrowedFd<'_>, output: BorrowedFd<'_>) -> io::Result<Self> {
        let input = File::from(input.try_clone_to_owned()?);
        let output = File::from(output.try_clone_to_owned()?);
        let (events_tx, events) = mpsc::channel(QUEUED_CHUNKS);
        let (output_tx, output_rx) = mpsc::channel(QUEUED_CHUNKS);
        let (done_tx, writer_done) = oneshot::channel();

        let reader_events = events_tx.clone();
        thread::Builder::new()
            .name("terminal-reader".into())
            .spawn(move || read_input(input, &reader_events))?;
        thread::Builder::new()
            .name("terminal-writer".into())
            .spawn(move || write_output(output, output_rx, done_tx, &events_tx))?;

        Ok(Self {
            events,
            gone: false,
            output: output_tx,
            writer_done,
        })
    }

    /// The next event. [`TerminalEvent::Gone`] is delivered at most once, and afterwards this
    /// waits forever, so a `select!` loop simply stops getting events from a gone terminal.
    pub async fn event(&mut self) -> TerminalEvent {
        if self.gone {
            return std::future::pending().await;
        }
        let event = self.events.recv().await.unwrap_or(TerminalEvent::Gone);
        self.gone = event == TerminalEvent::Gone;
        event
    }

    /// Queues bytes for the terminal.
    ///
    /// # Errors
    ///
    /// Fails once the writer has stopped.
    pub async fn write(&self, bytes: Vec<u8>) -> Result<(), TerminalGone> {
        self.output.send(bytes).await.map_err(|_| TerminalGone)
    }

    /// Waits for room for one more chunk in the output queue and holds it, so that the chunk can
    /// be queued later without waiting. The returned future does not borrow the link.
    ///
    /// # Errors
    ///
    /// Fails once the writer has stopped.
    pub fn reserve(&self) -> impl Future<Output = Result<OutputPermit, TerminalGone>> + use<> {
        let output = self.output.clone();
        async move {
            output
                .reserve_owned()
                .await
                .map(OutputPermit)
                .map_err(|_| TerminalGone)
        }
    }

    /// Stops accepting output and waits until everything queued is written, or `within` passes.
    pub async fn close(self, within: Duration) {
        let Self {
            output,
            writer_done,
            ..
        } = self;
        drop(output);
        let _ = tokio::time::timeout(within, writer_done).await;
    }
}

/// Room for one chunk in a [`TerminalLink`]'s output queue.
#[derive(Debug)]
pub struct OutputPermit(mpsc::OwnedPermit<Vec<u8>>);

impl OutputPermit {
    /// Queues `bytes` for the terminal in the room held.
    pub fn write(self, bytes: Vec<u8>) {
        self.0.send(bytes);
    }
}

fn read_input(mut input: File, events: &mpsc::Sender<TerminalEvent>) {
    let mut buffer = [0; INPUT_CHUNK];
    loop {
        match input.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                if events
                    .blocking_send(TerminalEvent::Input(buffer[..read].to_vec()))
                    .is_err()
                {
                    return;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(NOT_READY_BACKOFF);
            }
            Err(_) => break,
        }
    }
    let _ = events.blocking_send(TerminalEvent::Gone);
}

fn write_output(
    mut output: File,
    mut queue: mpsc::Receiver<Vec<u8>>,
    done: oneshot::Sender<()>,
    events: &mpsc::Sender<TerminalEvent>,
) {
    let result = write_queued(&mut output, &mut queue);
    // The queue and the completion signal go first, so that neither `write` nor `close` waits on a
    // writer that is only blocked delivering its last event.
    drop(queue);
    let _ = done.send(());
    if result.is_err() {
        let _ = events.blocking_send(TerminalEvent::Gone);
    }
}

fn write_queued(output: &mut File, queue: &mut mpsc::Receiver<Vec<u8>>) -> io::Result<()> {
    while let Some(chunk) = queue.blocking_recv() {
        write_fully(output, &chunk)?;
    }
    Ok(())
}

fn write_fully(output: &mut File, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match output.write(bytes) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(written) => bytes = &bytes[written..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(NOT_READY_BACKOFF);
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pty::Pty;
    use rustix::fs::{Mode, OFlags};
    use rustix::termios::{InputModes, LocalModes, OutputModes};
    use std::os::fd::AsFd;

    const SIZE: Size = Size { cols: 80, rows: 24 };
    const PATIENCE: Duration = Duration::from_secs(10);

    fn open_pair() -> (Pty, OwnedFd) {
        let pty = Pty::open(SIZE).expect("a pty opens");
        let slave = rustix::fs::open(
            pty.slave_path(),
            OFlags::RDWR | OFlags::NOCTTY,
            Mode::empty(),
        )
        .expect("the slave opens");
        (pty, slave)
    }

    fn same_settings(left: &Termios, right: &Termios) -> bool {
        format!("{left:?}") == format!("{right:?}")
    }

    fn master_file(pty: &Pty) -> File {
        File::from(
            pty.master()
                .try_clone_to_owned()
                .expect("the master duplicates"),
        )
    }

    fn read_exactly(file: &mut File, length: usize) -> Vec<u8> {
        let mut bytes = vec![0; length];
        file.read_exact(&mut bytes).expect("the bytes arrive");
        bytes
    }

    async fn input_of_length(link: &mut TerminalLink, length: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        while bytes.len() < length {
            match tokio::time::timeout(PATIENCE, link.event())
                .await
                .expect("an event arrives")
            {
                TerminalEvent::Input(chunk) => bytes.extend(chunk),
                TerminalEvent::Gone => panic!("the terminal went away"),
            }
        }
        bytes
    }

    #[test]
    fn raw_mode_switches_off_line_editing_and_translation() {
        let (_pty, slave) = open_pair();
        let mut expected = rustix::termios::tcgetattr(&slave).expect("settings are read");
        expected.make_raw();

        let _raw = RawMode::enter(slave.as_fd()).expect("raw mode is entered");

        let current = rustix::termios::tcgetattr(&slave).expect("settings are read");
        assert!(same_settings(&current, &expected));
        assert!(
            !current
                .local_modes
                .contains(LocalModes::ICANON | LocalModes::ECHO)
        );
        assert!(!current.input_modes.contains(InputModes::ICRNL));
        assert!(!current.output_modes.contains(OutputModes::OPOST));
    }

    #[test]
    fn restoring_raw_mode_brings_back_the_exact_earlier_settings() {
        let (_pty, slave) = open_pair();
        let before = rustix::termios::tcgetattr(&slave).expect("settings are read");
        let raw = RawMode::enter(slave.as_fd()).expect("raw mode is entered");

        raw.restore().expect("the settings are restored");

        let after = rustix::termios::tcgetattr(&slave).expect("settings are read");
        assert!(same_settings(&before, &after));
    }

    #[test]
    fn dropping_raw_mode_restores_the_earlier_settings() {
        let (_pty, slave) = open_pair();
        let before = rustix::termios::tcgetattr(&slave).expect("settings are read");

        drop(RawMode::enter(slave.as_fd()).expect("raw mode is entered"));

        let after = rustix::termios::tcgetattr(&slave).expect("settings are read");
        assert!(same_settings(&before, &after));
    }

    #[test]
    fn a_set_window_size_is_read_back() {
        let (_pty, slave) = open_pair();
        let size = Size {
            cols: 132,
            rows: 43,
        };

        set_window_size(slave.as_fd(), size).expect("the size is set");

        assert_eq!(window_size(slave.as_fd()).expect("the size is read"), size);
    }

    #[tokio::test]
    async fn bytes_typed_into_the_terminal_arrive_as_input() {
        let (pty, slave) = open_pair();
        let _raw = RawMode::enter(slave.as_fd()).expect("raw mode is entered");
        let mut link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");

        master_file(&pty)
            .write_all(b"ls -l\r\x1b[A")
            .expect("the master accepts bytes");

        assert_eq!(input_of_length(&mut link, 8).await, b"ls -l\r\x1b[A");
    }

    #[tokio::test]
    async fn bytes_written_to_the_link_reach_the_terminal_unaltered() {
        let (pty, slave) = open_pair();
        let _raw = RawMode::enter(slave.as_fd()).expect("raw mode is entered");
        let link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");
        let bytes = b"\x1b[2Jline one\nline two\r\n".to_vec();

        link.write(bytes.clone())
            .await
            .expect("the write is queued");

        assert_eq!(read_exactly(&mut master_file(&pty), bytes.len()), bytes);
    }

    #[tokio::test]
    async fn a_reserved_chunk_reaches_the_terminal_unaltered() {
        let (pty, slave) = open_pair();
        let _raw = RawMode::enter(slave.as_fd()).expect("raw mode is entered");
        let link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");
        let bytes = b"reserved\r\n".to_vec();

        let permit = link.reserve().await.expect("room is reserved");
        permit.write(bytes.clone());

        assert_eq!(read_exactly(&mut master_file(&pty), bytes.len()), bytes);
    }

    #[tokio::test]
    async fn reserving_waits_while_the_terminal_does_not_take_output() {
        let (_pty, slave) = open_pair();
        let _raw = RawMode::enter(slave.as_fd()).expect("raw mode is entered");
        let link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");
        let chunk = vec![b'x'; 64 * 1024];

        // Nothing reads the master, so the writer blocks and the queue fills up.
        let filled = tokio::time::timeout(PATIENCE, async {
            while let Ok(permit) =
                tokio::time::timeout(Duration::from_millis(200), link.reserve()).await
            {
                permit.expect("room is reserved").write(chunk.clone());
            }
        })
        .await;

        assert!(filled.is_ok(), "the queue never filled up");
    }

    #[tokio::test]
    async fn reserving_fails_once_the_writer_has_stopped() {
        let (pty, slave) = open_pair();
        let mut link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");
        drop(pty);
        tokio::time::timeout(PATIENCE, link.event())
            .await
            .expect("an event arrives");

        let failed = tokio::time::timeout(PATIENCE, async {
            while let Ok(permit) = link.reserve().await {
                permit.write(b"data".to_vec());
                tokio::task::yield_now().await;
            }
        })
        .await;

        assert!(failed.is_ok(), "reserving eventually fails");
    }

    #[tokio::test]
    async fn closing_the_other_end_of_the_terminal_yields_gone_once() {
        let (pty, slave) = open_pair();
        let mut link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");

        drop(pty);

        let event = tokio::time::timeout(PATIENCE, link.event())
            .await
            .expect("an event arrives");
        assert_eq!(event, TerminalEvent::Gone);
        let next = tokio::time::timeout(Duration::from_millis(100), link.event()).await;
        assert!(next.is_err(), "a gone terminal delivers no further events");
    }

    #[tokio::test]
    async fn closing_the_link_writes_everything_queued() {
        let (pty, slave) = open_pair();
        let _raw = RawMode::enter(slave.as_fd()).expect("raw mode is entered");
        let link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");
        let mut expected = Vec::new();
        for number in 0..10 {
            let chunk = format!("chunk {number}\r\n").into_bytes();
            expected.extend_from_slice(&chunk);
            link.write(chunk).await.expect("the write is queued");
        }

        link.close(PATIENCE).await;

        assert_eq!(
            read_exactly(&mut master_file(&pty), expected.len()),
            expected
        );
    }

    #[tokio::test]
    async fn writing_fails_once_the_writer_has_stopped() {
        let (pty, slave) = open_pair();
        let mut link = TerminalLink::new(slave.as_fd(), slave.as_fd()).expect("the link starts");
        drop(pty);
        tokio::time::timeout(PATIENCE, link.event())
            .await
            .expect("an event arrives");

        let failed = tokio::time::timeout(PATIENCE, async {
            while link.write(b"data".to_vec()).await.is_ok() {
                tokio::task::yield_now().await;
            }
        })
        .await;

        assert!(failed.is_ok(), "writes eventually fail");
    }
}
