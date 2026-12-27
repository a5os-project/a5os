//! Keep the Shell overlay private to one graphical login and remove it at logout.
use super::{LIB, Result};
use rustix::io::{FdFlags, fcntl_setfd};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

pub fn run(wallpaper: bool) -> Result<ExitCode> {
    if !Path::new("/run/systemd/seats").is_dir() {
        return Err("logind is required".into());
    }
    let runtime =
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").ok_or("Missing runtime directory")?);
    if !runtime.is_absolute() {
        return Err("Invalid runtime directory".into());
    }
    let directory = runtime.join("a5os-greeter");
    let env = directory.join("shell.env");
    let files = Command::new("/usr/bin/systemctl")
        .args([
            "--user",
            "show",
            "org.gnome.Shell@ubuntu.service",
            "--property=EnvironmentFiles",
            "--value",
        ])
        .output()?;
    if !files.status.success()
        || !std::str::from_utf8(&files.stdout)?
            .split_whitespace()
            .any(|file| Path::new(file) == env)
    {
        return Err("GNOME Shell service configuration missing".into());
    }

    // Take the lock before touching any state left by an interrupted session.
    let guard = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(directory.with_extension("lock"))?;
    guard.try_lock()?;
    match directory.symlink_metadata() {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(&directory)?,
        Ok(_) => return Err("Invalid session directory".into()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    DirBuilder::new().mode(0o700).create(&directory)?;
    let result = launch(&env, &guard, wallpaper);
    fs::remove_dir_all(directory)?;
    result
}

fn launch(env: &Path, guard: &fs::File, wallpaper: bool) -> Result<ExitCode> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(env)?;
    write!(file, "G_RESOURCE_OVERLAYS=/org/gnome/shell={LIB}/shell")?;
    if wallpaper {
        write!(
            file,
            ":/org/gnome/shell/ui/background.js={LIB}/background.js"
        )?;
    }
    writeln!(file)?;
    drop(file);
    // GNOME inherits the same lock if the waiting parent is interrupted.
    fcntl_setfd(guard, FdFlags::empty())?;
    let status = Command::new("/usr/bin/gnome-session")
        .arg("--session=ubuntu")
        .env("XDG_SESSION_CLASS", "user")
        .status()?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}
