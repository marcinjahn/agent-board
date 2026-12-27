//! The session host's side of the pseudo-terminal, driven by the async runtime.

use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;

use rustix::fs::OFlags;
use rustix::io::Errno;
use rustix::process::Pid;
use tokio::io::unix::AsyncFd;
use tokio::sync::mpsc;

use crate::Size;
use crate::terminal;

#[derive(Debug)]
pub(super) struct Master {
    fd: AsyncFd<OwnedFd>,
}

impl Master {
    /// Makes `fd` non-blocking and registers it with the runtime.
    #[expect(
        deprecated,
        reason = "`AsyncFd::new` is deprecated for `register`, which the workspace's lints \
                  forbid calling; an `OwnedFd` keeps reporting the one descriptor \
                  it owns until dropped, which is all `register` asks of its caller"
    )]
    pub(super) fn new(fd: OwnedFd) -> io::Result<Self> {
        let flags = rustix::fs::fcntl_getfl(&fd)?;
        rustix::fs::fcntl_setfl(&fd, flags | OFlags::NONBLOCK)?;
        Ok(Self {
            fd: AsyncFd::new(fd)?,
        })
    }

    /// Reads the program's output into `buffer`. `Ok(0)` means no process holds the slave any
    /// longer, which the kernel reports as end of file or `EIO`.
    pub(super) async fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            let mut ready = self.fd.readable().await?;
            match ready.try_io(|fd| Ok(rustix::io::read(fd.get_ref(), &mut *buffer)?)) {
                Ok(Err(error)) if error.raw_os_error() == Some(Errno::IO.raw_os_error()) => {
                    return Ok(0);
                }
                Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => {}
                Ok(result) => return result,
                Err(_would_block) => {}
            }
        }
    }

    /// Writes all of `bytes` for the program, waiting whenever the pseudo-terminal is full.
    pub(super) async fn write_all(&self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            let mut ready = self.fd.writable().await?;
            match ready.try_io(|fd| Ok(rustix::io::write(fd.get_ref(), bytes)?)) {
                Ok(Ok(0)) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(Ok(written)) => bytes = &bytes[written..],
                Ok(Err(error)) if error.kind() == io::ErrorKind::Interrupted => {}
                Ok(Err(error)) => return Err(error),
                Err(_would_block) => {}
            }
        }
        Ok(())
    }

    /// Sets the window size; the kernel signals the program with `SIGWINCH`.
    pub(super) fn set_size(&self, size: Size) -> io::Result<()> {
        terminal::set_window_size(self.fd.get_ref().as_fd(), size)
    }

    /// The process group in the foreground of the program's terminal.
    pub(super) fn foreground_group(&self) -> io::Result<Pid> {
        Ok(rustix::termios::tcgetpgrp(self.fd.get_ref())?)
    }
}

/// Starts the task that writes input to the program, and returns its queue.
///
/// Input is written apart from the task that reads the output: a program that blocks writing its
/// output before it reads more input would otherwise deadlock with a session host blocked writing
/// that input. Input stops at the first failed write, which only happens once the program's
/// terminal is closed.
pub(super) fn spawn_input_writer(master: Arc<Master>) -> mpsc::UnboundedSender<Vec<u8>> {
    let (input, mut queue) = mpsc::unbounded_channel::<Vec<u8>>();
    tokio::spawn(async move {
        while let Some(bytes) = queue.recv().await {
            if master.write_all(&bytes).await.is_err() {
                break;
            }
        }
    });
    input
}
