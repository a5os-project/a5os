//! Starts bubblewrap with `inner` and waits until the probe has passed.
use crate::bwrap::{self, HELPER, Spec, memory};
use crate::inner::{READY, Setup};
use crate::{Res, clean, filter, network, signals};
use rustix::io::{FdFlags, fcntl_setfd};
use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Ends with its owner. Bubblewrap also ends if the thread that started it does, so
/// start it from the main thread.
pub struct Sandbox {
    child: Child,
    pub door: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Lets `command` keep these files. Everything else closes when it starts.
pub fn inherit(command: &mut Command, files: &[OwnedFd]) {
    let numbers: Vec<_> = files.iter().map(AsRawFd::as_raw_fd).collect();
    // SAFETY: only system calls between fork and exec, on files the caller holds open.
    unsafe {
        command.pre_exec(move || {
            for number in &numbers {
                fcntl_setfd(BorrowedFd::borrow_raw(*number), FdFlags::empty())?;
            }
            Ok(())
        })
    };
}

impl Sandbox {
    pub fn start(spec: &Spec, mut setup: Setup, door: &Path) -> Res<Self> {
        filter::no_crash_handler_or_stop()?;
        let mut args = bwrap::arguments(spec)?;
        setup.door = args.file(UnixListener::bind(door)?.into()).parse()?;
        let mut list = Vec::new();
        for item in std::mem::take(&mut args.list) {
            if item.as_bytes().contains(&0) {
                return Err("Unexpected character in a path.".into());
            }
            list.extend(item.as_bytes());
            list.push(0);
        }
        // Bubblewrap says which process to connect, and waits until that is done.
        let attach = if setup.internet {
            let ((about, info), (block, go)) = (std::io::pipe()?, std::io::pipe()?);
            for (option, file) in [("--info-fd", info.into()), ("--block-fd", block.into())] {
                list.extend(format!("{option}\0{}\0", args.file(file)).bytes());
            }
            Some((about, go))
        } else {
            None
        };
        // The list can hold a sign-in token, which must not show up in ps.
        let options = args.file(memory(&list)?);
        let (reader, writer) = std::io::pipe()?;
        let mut command = signals::command("/usr/bin/bwrap");
        command
            .args(["--args", &options, "--", HELPER, "inner"])
            .arg(OsString::from(serde_json::to_string(&setup)?))
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .stdout(writer.try_clone()?)
            .stderr(writer);
        inherit(&mut command, &args.files);
        let child = command.spawn().map_err(|e| format!("bwrap: {e}"))?;
        drop(command);
        drop(args);
        let sandbox = Self {
            child,
            door: door.into(),
        };
        if let Some((about, mut go)) = attach {
            network::attach(about)?;
            go.write_all(b".")?;
        }
        sandbox.wait_ready(reader)?;
        Ok(sandbox)
    }

    fn wait_ready(&self, reader: std::io::PipeReader) -> Res<()> {
        let (send, lines) = mpsc::channel();
        thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            loop {
                // Keep reading for as long as anything inside can write, so a full
                // pipe never blocks it.
                let mut line = Vec::new();
                match reader.by_ref().take(4096).read_until(b'\n', &mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => _ = send.send(clean(&String::from_utf8_lossy(&line), 500)),
                }
            }
        });
        let mut problem = String::new();
        loop {
            match lines.recv_timeout(Duration::from_secs(30)) {
                Ok(line) if line == READY => return Ok(()),
                Ok(line) if problem.is_empty() => problem = line,
                Ok(_) => {}
                Err(_) if problem.is_empty() => return Err("The sandbox did not start.".into()),
                Err(_) => return Err(format!("The sandbox did not start. {problem}").into()),
            }
        }
    }

    pub fn process(&self) -> Res<OwnedFd> {
        let id = rustix::process::Pid::from_child(&self.child);
        Ok(rustix::process::pidfd_open(
            id,
            rustix::process::PidfdFlags::empty(),
        )?)
    }
}
