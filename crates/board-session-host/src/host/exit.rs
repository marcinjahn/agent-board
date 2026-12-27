//! The exit code the launcher ends with.

use std::os::raw::c_int;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

use crate::shell_record::HowEnded;

/// The exit code a shell reports for a process killed by `signal`.
pub(super) fn signal_exit_code(signal: c_int) -> u8 {
    u8::try_from(128 + signal).unwrap_or(u8::MAX)
}

/// The program's exit code, or `128 + signal` when a signal killed it.
pub(super) fn exit_code(status: ExitStatus) -> u8 {
    status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .or_else(|| status.signal().map(signal_exit_code))
        .unwrap_or(1)
}

/// How a shell that ended with `status` ended, as its record tells it.
pub(super) fn how_ended(status: ExitStatus) -> HowEnded {
    match status.signal() {
        Some(signal) => HowEnded::Signal(signal),
        None => HowEnded::ExitCode(exit_code(status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_normal_exit_keeps_its_code() {
        let codes = [0, 1, 3, 255];

        for code in codes {
            let status = ExitStatus::from_raw(i32::from(code) << 8);

            assert_eq!(exit_code(status), code);
        }
    }

    #[test]
    fn a_program_killed_by_a_signal_ends_with_128_plus_the_signal() {
        let status = ExitStatus::from_raw(9);

        let code = exit_code(status);

        assert_eq!(code, 137);
    }

    #[test]
    fn a_program_killed_with_a_core_dump_ends_with_128_plus_the_signal() {
        let status = ExitStatus::from_raw(0x80 | 0xb);

        let code = exit_code(status);

        assert_eq!(code, 139);
    }

    #[test]
    fn a_handled_termination_signal_maps_to_128_plus_its_number() {
        assert_eq!(signal_exit_code(1), 129);
        assert_eq!(signal_exit_code(2), 130);
        assert_eq!(signal_exit_code(3), 131);
        assert_eq!(signal_exit_code(15), 143);
    }
}
