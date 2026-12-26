//! Stand-in programs that record what they are typed, for tests of what reaches a session's
//! program.

/// Turns bracketed paste on and prints `READY`; then, for every line it is typed, appends the line
/// to `input` in the directory given as its first argument and prints `heard:` and the line. It
/// exits with [`LINE_PROGRAM_EXIT`] on the line `quit`. Its terminal does not echo.
pub const LINE_PROGRAM: &str = "#!/bin/sh\n\
    stty -echo\n\
    printf '\\033[?2004hREADY'\n\
    while IFS= read -r line; do\n\
      printf '%s\\n' \"$line\" >>\"$1/input\"\n\
      [ \"$line\" = quit ] && exit 3\n\
      printf 'heard:%s\\n' \"$line\"\n\
    done\n";
pub const LINE_PROGRAM_EXIT: u8 = 3;

/// Switches its terminal to raw, prints `READY`, and appends every byte it is sent to the file given
/// as its first argument, until it has been sent `quit`; then it exits 0. It turns no mode on.
pub const RAW_RECORDER: &str = "#!/bin/sh\n\
    stty raw -echo\n\
    printf READY\n\
    seen=\n\
    while :; do\n\
      b=$(dd bs=1 count=1 2>/dev/null | tee -a \"$1\" | od -An -tx1 | tr -d ' \\n')\n\
      [ -n \"$b\" ] || exit 0\n\
      seen=$seen$b\n\
      case $seen in *71756974) exit 0 ;; esac\n\
    done\n";
