//! Run by systemd around GNOME Shell, however the session was started.
//!
//! GNOME asks GDM whether it can lock. A5OS has no GDM, so a Shell without the
//! A5OS overlay has no lock and ignores every request for one. Stop the session
//! instead. The first check runs before anything is drawn. The second asks the
//! running Shell and covers a package update since the first.
use super::{Installed, Result, Reviewed, files, selects_lock};
use gtk::{gio, prelude::*};
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

/// EX_CONFIG. The Shell unit sets SuccessExitStatus=1, which also applies to
/// these commands, so the usual 1 would let the session continue.
const REFUSED: u8 = 78;
const VARIABLE: &str = "G_RESOURCE_OVERLAYS";
const UNLOADED: &str = "The A5OS screen lock is not loaded.";

pub fn directory() -> Result<PathBuf> {
    let runtime =
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("Missing runtime directory")?);
    if !runtime.is_absolute() {
        return Err("Invalid runtime directory".into());
    }
    Ok(runtime.join("a5os-greeter"))
}

// Identify the checked files, so that a replacement is noticed.
fn identity(reviewed: &Reviewed) -> Result<String> {
    let mut result = String::new();
    for path in files(reviewed) {
        let meta = path.symlink_metadata()?;
        writeln!(
            result,
            "{} {} {} {}.{}",
            path.display(),
            meta.dev(),
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec()
        )?;
    }
    Ok(result)
}

pub fn before(installed: &Installed) -> Result<()> {
    if !std::env::var(VARIABLE).is_ok_and(|value| selects_lock(&value, installed)) {
        return Err(UNLOADED.into());
    }
    fs::write(directory()?.join("checked"), identity(&installed.reviewed)?)?;
    Ok(())
}

pub fn after(installed: &Installed) -> Result<()> {
    let pid: u32 = std::env::var("MAINPID")?.parse()?;
    let environment = fs::read(format!("/proc/{pid}/environ"))?;
    if !environment
        .split(|byte| *byte == 0)
        .filter_map(|entry| std::str::from_utf8(entry).ok()?.split_once('='))
        .any(|(name, value)| name == VARIABLE && selects_lock(value, installed))
    {
        return Err(UNLOADED.into());
    }
    // The files are valid now. If they are also the ones from before the start,
    // Shell loaded exactly those.
    if fs::read_to_string(directory()?.join("checked"))? != identity(&installed.reviewed)? {
        return Err("The screen lock was updated while the desktop started.".into());
    }
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while lock_owner(&bus) != Some(pid) {
        if Instant::now() > deadline {
            return Err("GNOME Shell started without a screen lock.".into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Shell takes this name when it creates its lock, and only then.
pub const SHIELD: &str = "org.gnome.Shell.ScreenShield";

pub fn lock_owner(bus: &gio::DBusConnection) -> Option<u32> {
    bus.call_sync(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "GetConnectionUnixProcessID",
        Some(&(SHIELD,).to_variant()),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        1000,
        gio::Cancellable::NONE,
    )
    .ok()?
    .child_value(0)
    .get()
}

fn message(reason: &str) -> String {
    format!(
        "\x1b[0m\x1b[2J\x1b[H\r\n  A5OS stopped this session. It only runs a desktop that can lock the screen.\r\n\r\n  \
         {reason}\r\n\r\n  \
         Try to sign in again. If this message returns, press Ctrl+Alt+F3, sign in\r\n  \
         there and run\r\n\r\n    \
         sudo dpkg --configure -a\r\n    \
         sudo apt update && sudo apt full-upgrade\r\n\r\n"
    )
}

/// Stop the Shell unit. The launcher shows the reason once GNOME has exited.
/// Without a launcher, use the text console that the session came from.
pub fn refuse(reason: &str) -> ExitCode {
    eprintln!(
        "<3>A5OS stopped this session. It only runs a desktop that can lock the screen. {reason}"
    );
    let reported =
        directory().is_ok_and(|directory| fs::write(directory.join("refused"), reason).is_ok());
    // GNOME does not tell its services which console it came from. This is the
    // visible one, and only the person signed in there can open it.
    if !reported
        && let Ok(console) = fs::read_to_string("/sys/class/tty/tty0/active")
        && let Ok(mut console) = OpenOptions::new()
            .write(true)
            .custom_flags(nix::libc::O_NOCTTY | nix::libc::O_NOFOLLOW)
            .open(Path::new("/dev").join(console.trim()))
    {
        let _ = console.write_all(message(reason).as_bytes());
    }
    ExitCode::from(REFUSED)
}

/// Explain on the sign-in console why there is no desktop, then return to the
/// greeter. Someone may take this for a password prompt, so echo nothing.
pub fn show(reason: &str) {
    use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
    use nix::sys::termios::{FlushArg, LocalFlags, SetArg, tcflush, tcgetattr, tcsetattr};
    let Ok(mut console) = OpenOptions::new().read(true).write(true).open("/dev/tty") else {
        return;
    };
    if let Ok(mut mode) = tcgetattr(&console) {
        mode.local_flags.remove(LocalFlags::ECHO);
        let _ = tcsetattr(&console, SetArg::TCSANOW, &mode);
    }
    let text = message(reason) + "  Press Enter to return to sign-in.\r\n";
    if console.write_all(text.as_bytes()).is_err() {
        return;
    }
    let _ = tcflush(&console, FlushArg::TCIFLUSH);
    let mut input = [PollFd::new(console.as_fd(), PollFlags::POLLIN)];
    let wait = PollTimeout::try_from(Duration::from_secs(60)).unwrap_or(PollTimeout::ZERO);
    if poll(&mut input, wait).is_ok_and(|ready| ready > 0) {
        let _ = (&console).read(&mut [0; 256]);
    }
    let _ = tcflush(&console, FlushArg::TCIFLUSH);
    let _ = console.write_all(b"\x1b[2J\x1b[H");
}
