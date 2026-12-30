//! The way from a workspace to the action broker. The MCP server runs outside, in the
//! workspace's unit, so the agent cannot change which workspace it speaks for.
use crate::Res;
use crate::signals;
use crate::workspace::prefix;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixListener;
use std::process::{Child, Stdio};
use std::thread;

const LIMIT: usize = 4;

pub fn listen(listener: UnixListener, name: &str) -> Res<()> {
    let program = prefix()?.join("lib/a5os/agent-actions");
    if !program.is_file() {
        return Err("Desktop actions are not installed.".into());
    }
    let program = program
        .to_str()
        .ok_or("Unexpected installation folder")?
        .to_owned();
    let name = name.to_owned();
    thread::spawn(move || {
        let mut running: Vec<Child> = Vec::new();
        for stream in listener.incoming().flatten() {
            running.retain_mut(|child| matches!(child.try_wait(), Ok(None)));
            // Closing the connection is the answer to a fifth client.
            let (true, Ok(input)) = (running.len() < LIMIT, stream.try_clone()) else {
                continue;
            };
            let mut command = signals::command(&program);
            command.args(["--workspace", &name]).current_dir("/");
            command.env_remove("NOTIFY_SOCKET").stderr(Stdio::null());
            command
                .stdin(OwnedFd::from(input))
                .stdout(OwnedFd::from(stream));
            match command.spawn() {
                Ok(child) => running.push(child),
                Err(error) => eprintln!("agent-actions: {error}"),
            }
        }
    });
    Ok(())
}
