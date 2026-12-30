//! Keeps the state of a client that runs outside a workspace.
//!
//! The holder is the main process of the unit a5os-client-PID.service. It
//! sleeps until the client exits or reports through a private socket.
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use std::{env, fs, mem, thread};

use crate::process::{self, Process};
use crate::{Report, clean, runtime, send};

const LIMIT: usize = 16;

/// Reports for a client, starting its holder first if there is none.
pub fn report(pid: i32, name: &str, report: &Report) -> io::Result<()> {
    let client = Process::client(pid)
        .filter(|client| client.is_ancestor_of(std::process::id() as i32))
        .ok_or_else(|| io::Error::other("Name the client that runs this command."))?;
    let runtime = runtime()?;
    let socket = runtime.join(format!("a5os-client-{pid}/state"));
    if let Some(result) = attempt(&socket, report) {
        return result;
    }
    let holders = fs::read_dir(&runtime)?.flatten().filter(|entry| {
        entry
            .file_name()
            .to_string_lossy()
            .starts_with("a5os-client-")
    });
    if holders.count() >= LIMIT {
        return Err(io::Error::other("Too many clients report already."));
    }
    // A failure can mean that another report is starting the same unit. The
    // caller's time limit ends the wait.
    let _ = start(client, name).status()?;
    loop {
        if let Some(result) = attempt(&socket, report) {
            return result;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// None if nobody listens.
fn attempt(socket: &Path, report: &Report) -> Option<io::Result<()>> {
    match send(socket, report) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) =>
        {
            None
        }
        result => Some(result),
    }
}

fn start(client: Process, name: &str) -> Command {
    let unit = format!("a5os-client-{}", client.pid);
    let mut command = Command::new("/usr/bin/systemd-run");
    command
        .args(["--user", "--collect", "--quiet", "--service-type=notify"])
        .arg(format!("--unit={unit}.service"))
        .arg(format!("--description={}", describe(client, name)))
        .args(["-p", "NotifyAccess=main", "-p", "RuntimeDirectoryMode=0700"])
        .args(["-p", &format!("RuntimeDirectory={unit}"), "--"])
        .arg(env::current_exe().unwrap_or_else(|_| "/usr/lib/a5os/agent-state".into()))
        .args(["hold", &client.pid.to_string(), &client.start.to_string()])
        .stderr(std::process::Stdio::null());
    command
}

/// "Codex in site", or only the name in the home folder.
fn describe(client: Process, name: &str) -> String {
    let name = Some(clean(name, 40))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Coding agent".into());
    let folder = fs::read_link(format!("/proc/{}/cwd", client.pid)).ok();
    folder
        .filter(|folder| env::var_os("HOME").is_none_or(|home| folder != Path::new(&home)))
        .and_then(|folder| Some(clean(&folder.file_name()?.to_string_lossy(), 40)))
        .filter(|folder| !folder.is_empty())
        .map_or(name.clone(), |folder| format!("{name} in {folder}"))
}

pub fn hold(client: Process) -> io::Result<()> {
    let exited = client.open()?;
    let directory = env::var_os("RUNTIME_DIRECTORY")
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("agent-state starts this by itself."))?;
    let listener = UnixListener::bind(directory.join("state"))?;
    tell("READY=1")?;
    let mut status = String::new();
    while process::wait(&[&exited, &listener])? != 0 {
        let Ok((stream, _)) = listener.accept() else {
            continue;
        };
        // A failed report concerns only its sender.
        if let Err(error) = answer(client, &stream, &mut status) {
            let _ = writeln!(&stream, "error {}", clean(&error.to_string(), 120));
        }
    }
    Ok(())
}

fn answer(client: Process, mut stream: &UnixStream, status: &mut String) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_millis(500)))?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    if !client.is_ancestor_of(sender(stream)?) {
        return Err(io::Error::other("Not started by this client."));
    }
    let mut line = String::new();
    BufReader::new(stream.take(1024)).read_line(&mut line)?;
    let report =
        Report::from_request(&line).ok_or_else(|| io::Error::other("Not a state report."))?;
    *status = report.status(status);
    tell(&format!("STATUS={status}"))?;
    stream.write_all(b"ok\n")
}

fn sender(stream: &UnixStream) -> io::Result<i32> {
    // SAFETY: ucred holds three integers, for which zero is valid.
    let mut credentials: libc::ucred = unsafe { mem::zeroed() };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: the pointers describe a live ucred and its size.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut credentials).cast(),
            &raw mut size,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(credentials.pid)
}

/// The unit's main process stays alive, so it need not wait for the manager.
fn tell(message: &str) -> io::Result<()> {
    let socket =
        env::var_os("NOTIFY_SOCKET").ok_or_else(|| io::Error::other("No service manager."))?;
    UnixDatagram::unbound()?.send_to(message.as_bytes(), socket)?;
    Ok(())
}
