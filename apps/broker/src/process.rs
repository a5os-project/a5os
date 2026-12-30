//! Short-lived helper programs. Dropping the future stops the program.
use a5os_actions::{Code, Error, Result};
use gio::glib;
use std::{ffi::OsStr, os::fd::OwnedFd, time::Duration};

struct Child(gio::Subprocess);

impl Drop for Child {
    fn drop(&mut self) {
        // Does nothing once the program has ended.
        self.0.force_exit();
    }
}

/// Returns what it printed, or `None` if it failed.
pub async fn output(
    words: &[&OsStr],
    input: Option<OwnedFd>,
    limit: Duration,
) -> Result<Option<Vec<u8>>> {
    let launcher = gio::SubprocessLauncher::new(
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    );
    launcher.setenv("LC_ALL", "C.UTF-8", true);
    if input.is_some() {
        launcher.take_stdin_fd(input);
    }
    let child = launcher.spawn(words).map(Child).map_err(|_| {
        Error::new(
            Code::Unavailable,
            "A program that this action needs is not installed.",
        )
    })?;
    let (bytes, _) = glib::future_with_timeout(limit, child.0.communicate_future(None))
        .await
        .map_err(|_| Error::new(Code::TimedOut, "The desktop took too long."))?
        .map_err(|_| Error::new(Code::Unavailable, "The action failed."))?;
    Ok(child
        .0
        .is_successful()
        .then(|| bytes.map(|bytes| bytes.to_vec()).unwrap_or_default()))
}
