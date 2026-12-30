//! What `full`, `--publish` and `--allow-local` add to the private network.
use crate::door::{self, Request};
use crate::{Res, clean, relay, signals};
use rustix::thread::{LinkNameSpaceType, move_into_link_name_space};
use serde::Deserialize;
use std::fs::{self, File};
use std::io::PipeReader;
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::thread;
use std::time::{Duration, Instant};

/// Answered by pasta with the host's own resolver, which listens on host loopback.
pub const RESOLVER: &str = "169.254.53.53";

#[derive(Deserialize)]
struct About {
    #[serde(rename = "child-pid")]
    child: u32,
}

/// Connects a sandbox to the internet, the local network and VPNs with pasta.
///
/// Pasta joins the sandbox from outside. Around bubblewrap, as its manual suggests, the
/// agent would be root with every capability and without bubblewrap's AppArmor label.
pub fn attach(about: PipeReader) -> Res<()> {
    let mut text = serde_json::Deserializer::from_reader(about);
    let child = About::deserialize(&mut text)
        .map_err(|_| "Bubblewrap did not start.")?
        .child;
    // Bubblewrap names the process before that one has written its user mapping. A program
    // that starts in a user namespace without one loses every capability there.
    let mapping = format!("/proc/{child}/uid_map");
    let end = Instant::now() + Duration::from_secs(20);
    while fs::read(&mapping)?.is_empty() {
        if Instant::now() > end {
            return Err("The sandbox did not start.".into());
        }
        thread::sleep(Duration::from_millis(2));
    }
    let path = format!("/proc/{child}/ns/net");
    let network = File::open(&path)?;
    // SAFETY: the call returns a new descriptor for the namespace that owns this one.
    let owner = unsafe {
        let number = libc::ioctl(
            std::os::fd::AsRawFd::as_raw_fd(&network),
            libc::NS_GET_USERNS,
        );
        if number < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        OwnedFd::from_raw_fd(number)
    };
    let mut command = signals::command("/usr/bin/pasta");
    command.args(["--quiet", "--config-net", "--netns-only", "--netns", &path]);
    // Nothing leads to host loopback: neither the gateway's address nor a port that is
    // open on both sides, which pasta forwards unless told otherwise.
    command.args([
        "--no-map-gw",
        "-t",
        "none",
        "-u",
        "none",
        "-T",
        "none",
        "-U",
        "none",
    ]);
    command.args(["--dns-forward", RESOLVER]);
    command.current_dir("/").env_clear().stdin(Stdio::null());
    // SAFETY: only a system call between fork and exec.
    unsafe {
        command.pre_exec(move || {
            let user = Some(LinkNameSpaceType::User);
            Ok(move_into_link_name_space(owner.as_fd(), user)?)
        })
    };
    // Returns once the network is ready. Pasta then ends with the namespace.
    let output = command.output().map_err(|e| format!("pasta: {e}"))?;
    if !output.status.success() {
        let text = clean(&String::from_utf8_lossy(&output.stderr), 300);
        return Err(format!("Could not connect the network. {text}").into());
    }
    Ok(())
}

/// Offers a port of the workspace on host loopback.
pub fn publish(port: u16, door: &Path) -> Res<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))
        .map_err(|e| format!("Port {port} on this computer: {e}"))?;
    let door = PathBuf::from(door);
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let door = door.clone();
            thread::spawn(move || {
                let inside = door::connect(&door, &Request::Port { port })?;
                Res::Ok(door::relay(inside, stream)?)
            });
        }
    });
    Ok(())
}

/// Name of the socket that leads to one host port.
pub fn local(port: u16) -> String {
    format!("local-{port}")
}

/// Lets the workspace use one service on host loopback.
pub fn allow_local(port: u16, shared: &Path) -> Res<()> {
    let listener = UnixListener::bind(shared.join(local(port)))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || {
                let outside = TcpStream::connect(("127.0.0.1", port))?;
                relay::join(stream, outside)
            });
        }
    });
    Ok(())
}
