//! Signals arrive on one thread, so a command can clean up before it ends.
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::thread;

const HANDLED: [i32; 4] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGWINCH];

fn set() -> libc::sigset_t {
    // SAFETY: sigemptyset initializes the set before any other use.
    unsafe {
        let mut set = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for signal in HANDLED {
            libc::sigaddset(&mut set, signal);
        }
        set
    }
}

/// Call before starting a thread, which would otherwise keep the default action.
/// Child processes inherit this, so start them with [`command`].
pub fn block() {
    // SAFETY: the set is initialized and the old mask is not requested.
    unsafe { libc::pthread_sigmask(libc::SIG_BLOCK, &set(), std::ptr::null_mut()) };
}

pub fn watch(mut handle: impl FnMut(i32) + Send + 'static) {
    thread::spawn(move || {
        loop {
            let mut signal = 0;
            // SAFETY: both pointers refer to live values of the expected types.
            if unsafe { libc::sigwait(&set(), &mut signal) } == 0 {
                handle(signal);
            }
        }
    });
}

/// A command whose program gets signals as usual, whatever this process blocks and
/// whatever its own caller ignored.
pub fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    // SAFETY: only async-signal-safe calls on a local, initialized set.
    unsafe {
        command.pre_exec(|| {
            for signal in 1..32 {
                libc::signal(signal, libc::SIG_DFL);
            }
            let mut none = std::mem::zeroed();
            libc::sigemptyset(&mut none);
            match libc::pthread_sigmask(libc::SIG_SETMASK, &none, std::ptr::null_mut()) {
                0 => Ok(()),
                error => Err(io::Error::from_raw_os_error(error)),
            }
        })
    };
    command
}
