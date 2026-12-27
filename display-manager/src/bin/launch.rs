//! Keep the greeter and desktop's diagnostics off greetd's shared VT.
use std::ffi::{CStr, c_char, c_int};
use std::io::{self, IsTerminal, Write};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode, Stdio};

#[link(name = "libsystemd.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn sd_journal_stream_fd(
        identifier: *const c_char,
        priority: c_int,
        level_prefix: c_int,
    ) -> c_int;
}

fn stream(tag: &CStr, priority: c_int) -> Stdio {
    // SAFETY: libsystemd borrows the NUL-terminated tag only during the call
    // and returns either a new descriptor owned by us or a negative errno.
    let fd = unsafe { sd_journal_stream_fd(tag.as_ptr(), priority, 0) };
    if fd < 0 {
        // Logging is optional, including in the diskless test guest.
        Stdio::null()
    } else {
        Stdio::from(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

fn main() -> ExitCode {
    let (program, tag) = match std::env::args_os().skip(1).collect::<Vec<_>>().as_slice() {
        [] => ("/usr/lib/a5os-greeter/cage", c"a5os-greeter"),
        [mode] if mode == "desktop" => ("/usr/lib/a5os-greeter/session", c"a5os-session"),
        _ => return ExitCode::FAILURE,
    };

    // greetd sets KD_TEXT and connects all three descriptors to the VT.
    // Preserve stdin and the controlling terminal for seat management.
    if io::stdout().is_terminal() && std::env::var("XDG_VTNR").as_deref() == Ok("7") {
        let _ = io::stdout().write_all(b"\x1b[?25l\x1b[0m\x1b[H\x1b[2J");
        let _ = io::stdout().flush();
    }

    let error = Command::new(program)
        .stdout(stream(tag, nix::libc::LOG_INFO))
        .stderr(stream(tag, nix::libc::LOG_WARNING))
        .exec();
    eprintln!("Cannot start {program}: {error}");
    ExitCode::FAILURE
}
