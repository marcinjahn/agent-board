//! A process held open, so that a signal reaches it and no other.

use std::io;
use std::os::fd::OwnedFd;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};

/// A process opened by its id. The id may be reused once the process is gone, but a signal sent
/// through this then reaches nothing. So whatever has to hold for the process to be signalled is
/// checked after it was opened: if the check saw a new process of the same id, the signal does no
/// harm.
#[derive(Debug)]
pub(super) struct Process {
    pid: u32,
    pidfd: OwnedFd,
}

impl Process {
    /// Opens process `pid`; `Ok(None)` when there is none.
    pub(super) fn open(pid: u32) -> io::Result<Option<Self>> {
        let Some(target) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
            return Ok(None);
        };
        match pidfd_open(target, PidfdFlags::empty()) {
            Ok(pidfd) => Ok(Some(Self { pid, pidfd })),
            Err(Errno::SRCH) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub(super) fn pid(&self) -> u32 {
        self.pid
    }

    /// Sends `signal`; `Ok(false)` when the process has gone meanwhile.
    pub(super) fn signal(&self, signal: Signal) -> io::Result<bool> {
        match pidfd_send_signal(&self.pidfd, signal) {
            Ok(()) => Ok(true),
            Err(Errno::SRCH) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether the process has exited, reaped or not, without waiting for it. When that cannot be
    /// told it counts as still there.
    pub(super) fn has_exited(&self) -> bool {
        let mut exit = [PollFd::new(&self.pidfd, PollFlags::IN)];
        matches!(poll(&mut exit, Some(&Timespec::default())), Ok(ready) if ready > 0)
    }
}
