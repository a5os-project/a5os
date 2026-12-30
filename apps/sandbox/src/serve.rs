//! Runs outside, as the workspace's systemd unit. It owns the sandbox, the tmux
//! server and every socket the sandbox can see.
use crate::browser::Browsers;
use crate::clients::{self, Selected};
use crate::door::{self, Limits};
use crate::policy::{Mode, Policy, Store, write_private};
use crate::proxy::Proxy;
use crate::session::{self, Purpose};
use crate::workspace::{Runtime, home};
use crate::{Res, actions, host, network, project, signals};
use rustix::event::{PollFd, PollFlags, poll};
use std::fs;
use std::io::Write;
use std::os::unix::net::{UnixDatagram, UnixListener};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub fn main(name: &str, kind: &str) -> Res<()> {
    signals::block();
    let store = Store::new(&home()?, name)?;
    let _lock = store.lock()?;
    let policy = store.load()?;
    let runtime = Runtime::create(name)?;
    let result = run(&store, &policy, &runtime, kind == "desktop");
    runtime.remove();
    result
}

fn run(store: &Store, policy: &Policy, runtime: &Runtime, desktop: bool) -> Res<()> {
    let host = UnixListener::bind(runtime.shared().join("host"))?;
    if policy.actions {
        let listener = UnixListener::bind(runtime.shared().join("actions"))?;
        actions::listen(listener, &policy.name)?;
    }
    // Locked by a person who takes control of the desktop.
    write_private(&runtime.shared().join("control"), b"")?;
    let session = session::open(store, policy, runtime, Purpose::Workspace { desktop })?;
    let sandbox = &session.sandbox;
    let full = policy.network.mode == Mode::Full;
    let browsers = Browsers::new(
        &runtime.browsers(),
        &store.root,
        &runtime.door(),
        session.proxy.clone(),
        full,
    );

    watch_policy(store, runtime, session.proxy)?;
    if policy.project.is_some() {
        project::checkout(&sandbox.door)?;
    }
    if let (Some(id), Some(program)) = (&policy.client, &session.program) {
        register(store, policy, &clients::find(id)?, program, &sandbox.door)?;
    }
    for port in &policy.network.publish {
        network::publish(*port, &sandbox.door)?;
    }
    let mut tmux = Tmux::start(&policy.name, runtime)?;
    notify("READY=1");
    host::listen(host, |status| notify(&format!("STATUS={status}")), {
        let browsers = browsers.clone();
        move |stream| browsers.open(stream)
    });
    // Whichever ends first takes the rest with it.
    let (stop, mut wake) = std::io::pipe()?;
    signals::watch(move |signal| {
        if signal != libc::SIGWINCH {
            let _ = wake.write_all(b"x");
        }
    });
    let (inside, server) = (sandbox.process()?, tmux.process()?);
    let mut ends = [
        PollFd::new(&inside, PollFlags::IN),
        PollFd::new(&server, PollFlags::IN),
        PollFd::new(&stop, PollFlags::IN),
    ];
    while matches!(poll(&mut ends, None), Err(rustix::io::Errno::INTR)) {}
    tmux.stop();
    browsers.close();
    Ok(())
}

/// Connects the client in the private home to this workspace, once for each part. The
/// agent works without them, so a failure is only reported.
fn register(
    store: &Store,
    policy: &Policy,
    selected: &Selected,
    program: &Path,
    door: &Path,
) -> Res<()> {
    let list = store.root.join("registered");
    let mut done = fs::read_to_string(&list).unwrap_or_default();
    for (name, steps) in selected.registrations(policy.actions) {
        if done.lines().any(|line| line == name) {
            continue;
        }
        let run = |args: &Vec<String>| {
            let mut argv = vec![program.to_str().ok_or("Unexpected path")?];
            argv.extend(args.iter().map(String::as_str));
            let limits = Limits {
                bytes: 1 << 16,
                time: Duration::from_secs(15),
            };
            door::output(door, &argv, limits)
        };
        match steps.iter().try_for_each(|step| run(step).map(drop)) {
            Ok(()) => done += &format!("{name}\n"),
            Err(error) => eprintln!("Could not register {name}. {error}"),
        }
    }
    write_private(&list, done.as_bytes())
}

/// `allow` and `deny` connect here after they have saved the policy.
fn watch_policy(store: &Store, runtime: &Runtime, proxy: Option<Arc<Proxy>>) -> Res<()> {
    let listener = UnixListener::bind(runtime.0.join("changed"))?;
    let (store, copy) = (store.clone(), runtime.shared().join("policy.json"));
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            if let Some(proxy) = &proxy {
                proxy.recheck();
            }
            if let Ok(text) = store
                .load()
                .and_then(|p| Ok(serde_json::to_vec_pretty(&p)?))
            {
                let _ = write_private(&copy, &text);
            }
            let _ = stream.write_all(b".");
        }
    });
    Ok(())
}

/// Reports to systemd. Only this process may, because the unit uses NotifyAccess=main.
pub fn notify(message: &str) {
    if let Some(path) = std::env::var_os("NOTIFY_SOCKET")
        && let Ok(socket) = UnixDatagram::unbound()
    {
        let _ = socket.send_to(message.as_bytes(), Path::new(&path));
    }
}

/// The server stays outside. A server inside could tell an attaching client to run a
/// host command, and no socket of this one is visible inside.
struct Tmux {
    server: Child,
    socket: String,
}

impl Tmux {
    fn start(name: &str, runtime: &Runtime) -> Res<Self> {
        let helper = fs::canonicalize("/proc/self/exe")?;
        let helper = helper.to_str().ok_or("Unexpected installation folder")?;
        // This text passes through tmux and a shell.
        let plain = |b: u8| b.is_ascii_alphanumeric() || b"/._-+".contains(&b);
        if !helper.bytes().all(plain) {
            return Err("Unexpected installation folder.".into());
        }
        let enter = format!("exec {helper} enter {name}");
        let config = runtime.0.join("tmux.conf");
        write_private(
            &config,
            format!(
                "set -g default-shell /bin/sh\nset -g default-command '{enter}'\n\
                 set -s set-clipboard off\nset -gw allow-passthrough off\n\
                 set -gw allow-rename off\nset -gw allow-set-title off\n\
                 set -g update-environment ''\nset -g status-right ''\n\
                 new-session -d -s work -c /\nset -s exit-empty on\n"
            )
            .as_bytes(),
        )?;
        let socket = format!("a5os-{name}");
        let mut command = Self::client(&socket);
        command.args(["-D", "-f"]).arg(config).stdout(Stdio::null());
        let mut tmux = Self {
            server: command.spawn().map_err(|e| format!("tmux: {e}"))?,
            socket,
        };
        for _ in 0..100 {
            if tmux.answers(&["has-session", "-t", "work"]).is_some() {
                // tmux skips a setting it does not know. These may not be missing.
                let expected = [
                    ("-gv", "default-command", enter.as_str()),
                    ("-sv", "set-clipboard", "off"),
                    ("-gwv", "allow-passthrough", "off"),
                ];
                for (scope, option, value) in expected {
                    let found = tmux.answers(&["show-options", scope, option]);
                    if found.as_deref() != Some(value) {
                        tmux.stop();
                        return Err(format!("tmux did not accept {option}.").into());
                    }
                }
                return Ok(tmux);
            }
            if tmux.server.try_wait()?.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        tmux.stop();
        Err("The terminal server did not start.".into())
    }

    fn client(socket: &str) -> Command {
        let mut command = signals::command("/usr/bin/tmux");
        command.args(["-L", socket]).current_dir("/").env_clear();
        command.env("PATH", "/usr/bin:/bin");
        for name in ["HOME", "XDG_RUNTIME_DIR", "TMUX_TMPDIR", "LANG", "LC_ALL"] {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        command.stdin(Stdio::null()).stderr(Stdio::null());
        command
    }

    fn answers(&self, args: &[&str]) -> Option<String> {
        let output = Self::client(&self.socket).args(args).output().ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        output.status.success().then(|| text.trim_end().to_owned())
    }

    fn process(&self) -> Res<std::os::fd::OwnedFd> {
        let id = rustix::process::Pid::from_child(&self.server);
        Ok(rustix::process::pidfd_open(
            id,
            rustix::process::PidfdFlags::empty(),
        )?)
    }

    fn stop(&mut self) {
        let _ = self.answers(&["kill-server"]);
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}
