//! Runs inside. It checks the sandbox before anything else starts, then opens
//! programs for the door. Nothing outside may rely on it after that.
use crate::bwrap::SHARED;
use crate::desktop::DISPLAY;
use crate::door::{self, Request, Tty};
use crate::{Res, network, relay};
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::{Pid, Signal, ioctl_tiocsctty, kill_process_group, setsid};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};
use rustix::thread::{UnshareFlags, unshare_unsafe};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::Duration;

#[derive(Default, Serialize, Deserialize)]
pub struct Setup {
    /// Descriptor of the listening door socket.
    pub door: i32,
    /// Whether an interface besides `lo` is expected.
    pub internet: bool,
    /// Host ports that the workspace may use under the same number.
    pub local: Vec<u16>,
    /// Whether to offer the proxy's socket as an ordinary HTTP proxy.
    pub proxy: bool,
    /// Whether to start the session bus, and a screen with it.
    pub services: bool,
    pub desktop: bool,
}

pub const PROXY_PORT: u16 = 3128;

pub fn main(setup: &str) -> Res<()> {
    let setup: Setup = serde_json::from_str(setup)?;
    probe(&setup)?;
    // SAFETY: serve passed this descriptor for us alone, and the probe saw it.
    let door = unsafe { OwnedFd::from_raw_fd(setup.door) };
    fcntl_setfd(&door, FdFlags::CLOEXEC)?;
    if setup.proxy {
        offer(PROXY_PORT, "proxy".into())?;
    }
    for port in &setup.local {
        offer(*port, network::local(*port))?;
    }
    if setup.services {
        services(setup.desktop)?;
    }
    println!("{READY}");
    for stream in UnixListener::from(door).incoming().flatten() {
        thread::spawn(move || {
            let _ = serve(stream);
        });
    }
    Ok(())
}

pub const READY: &str = "ready";

/// Leads a port on the private loopback to one of the supervisor's sockets.
fn offer(port: u16, name: String) -> Res<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let path = format!("{SHARED}/{name}");
            thread::spawn(move || relay::join(stream, UnixStream::connect(path)?));
        }
    });
    Ok(())
}

/// Refuses to continue unless the kernel confirms what the arguments asked for.
fn probe(setup: &Setup) -> Res<()> {
    let status = fs::read_to_string("/proc/self/status")?;
    let field = |name: &str| {
        let line = status.lines().find_map(|l| l.strip_prefix(name));
        line.unwrap_or_default().trim().to_owned()
    };
    for name in ["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"] {
        if u64::from_str_radix(&field(name), 16) != Ok(0) {
            return Err("The sandbox kept a capability.".into());
        }
    }
    if field("NoNewPrivs:") != "1" || field("Seccomp:") != "2" {
        return Err("The system call filter is not active.".into());
    }
    // SAFETY: a new namespace shares no memory or files, and success ends the process.
    if unsafe { unshare_unsafe(UnshareFlags::NEWUSER) }.is_ok() {
        return Err("The sandbox allows nested namespaces.".into());
    }
    // SAFETY: plain system calls without pointers.
    let (key, vsock) = unsafe {
        let key = libc::syscall(libc::SYS_keyctl, 0, -3, 0);
        (key, libc::socket(libc::AF_VSOCK, libc::SOCK_STREAM, 0))
    };
    if key != -1 || vsock != -1 {
        return Err("The system call filter has a gap.".into());
    }
    for entry in fs::read_dir("/proc/self/fd")? {
        let entry = entry?;
        let number: i32 = entry.file_name().to_string_lossy().parse()?;
        let target = fs::read_link(entry.path()).unwrap_or_default();
        // The listing itself is open while it is read.
        let listing = target.to_string_lossy().ends_with("/fd");
        if number > 2 && number != setup.door && !listing {
            return Err(format!("The sandbox inherited {}.", target.display()).into());
        }
    }
    let devices = fs::read_to_string("/proc/self/net/dev")?;
    let mut names = devices.lines().skip(2).filter_map(|l| l.split(':').next());
    if names.any(|name| name.trim() != "lo") != setup.internet {
        return Err("Unexpected network interfaces.".into());
    }
    Ok(())
}

fn serve(mut stream: UnixStream) -> io::Result<()> {
    let Some((door::REQUEST, data)) = door::receive(&mut stream)? else {
        return Ok(());
    };
    let result = match serde_json::from_slice(&data) {
        Ok(Request::Run {
            argv,
            cwd,
            tty: Some(tty),
        }) => run_terminal(&stream, &argv, cwd.as_deref(), &tty),
        Ok(Request::Run { argv, cwd, .. }) => run_pipes(&stream, &argv, cwd.as_deref()),
        Ok(Request::Port { port }) => {
            let target = TcpStream::connect(("127.0.0.1", port));
            relay_to(&stream, target.map(Into::into), &format!("port {port}"))
        }
        Ok(Request::Host { name, port }) => {
            let target = TcpStream::connect((name.as_str(), port));
            relay_to(&stream, target.map(Into::into), &name)
        }
        Ok(Request::Socket { path }) => {
            let target = UnixStream::connect(&path);
            relay_to(&stream, target.map(Into::into), &path.display().to_string())
        }
        Err(error) => Err(error.into()),
    };
    if let Err(error) = result {
        door::send(&mut stream, door::FAILED, error.to_string().as_bytes())?;
    }
    Ok(())
}

fn command(argv: &[String], cwd: Option<&std::path::Path>) -> Res<Command> {
    let mut command = Command::new(argv.first().ok_or("Empty command")?);
    command.args(&argv[1..]);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    Ok(command)
}

fn run_terminal(
    stream: &UnixStream,
    argv: &[String],
    cwd: Option<&std::path::Path>,
    tty: &Tty,
) -> Res<()> {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    resize(&master, tty)?;
    let path = ptsname(&master, Vec::new())?.into_string()?;
    let slave = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NOCTTY)
        .open(path)?;
    let mut command = command(argv, cwd)?;
    command
        .env("TERM", &tty.term)
        .stdin(slave.try_clone()?)
        .stdout(slave.try_clone()?)
        .stderr(slave);
    // SAFETY: only system calls between fork and exec.
    unsafe {
        command.pre_exec(|| {
            setsid()?;
            Ok(ioctl_tiocsctty(io::stdin())?)
        })
    };
    let child = command.spawn().map_err(|e| format!("{}: {e}", argv[0]))?;
    drop(command);
    let output = Progress::new(File::from(master.try_clone()?));
    let input = File::from(master);
    attend(
        stream,
        child,
        vec![(output, door::DATA)],
        Input::Terminal(input),
    )
}

fn run_pipes(stream: &UnixStream, argv: &[String], cwd: Option<&std::path::Path>) -> Res<()> {
    let mut command = command(argv, cwd)?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = command.spawn().map_err(|e| format!("{}: {e}", argv[0]))?;
    let out = File::from(OwnedFd::from(child.stdout.take().ok_or("No output")?));
    let err = File::from(OwnedFd::from(child.stderr.take().ok_or("No output")?));
    let input = File::from(OwnedFd::from(child.stdin.take().ok_or("No input")?));
    let outputs = vec![
        (Progress::new(out), door::DATA),
        (Progress::new(err), door::ERRORS),
    ];
    attend(stream, child, outputs, Input::Pipe(input))
}

enum Input {
    Terminal(File),
    Pipe(File),
}

/// Counts reads, to tell a finished terminal from one that is still printing.
struct Progress {
    file: File,
    count: Arc<AtomicU64>,
}

impl Progress {
    fn new(file: File) -> Self {
        Self {
            file,
            count: Arc::default(),
        }
    }
}

impl Read for Progress {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read(buffer)?;
        self.count.fetch_add(1, Ordering::Relaxed);
        Ok(count)
    }
}

/// Copies between the door and one program until either side ends.
fn attend(
    stream: &UnixStream,
    mut child: Child,
    outputs: Vec<(Progress, u8)>,
    input: Input,
) -> Res<()> {
    let writer = Arc::new(Mutex::new(stream.try_clone()?));
    let group = Pid::from_child(&child);
    let terminal = matches!(input, Input::Terminal(_));
    let counts: Vec<_> = outputs.iter().map(|(o, _)| o.count.clone()).collect();
    let (done, finished) = mpsc::channel::<()>();
    for (output, kind) in outputs {
        let (writer, done) = (writer.clone(), done.clone());
        thread::spawn(move || {
            let _ = door::forward(output, &writer, kind);
            drop(done);
        });
    }
    drop(done);
    thread::spawn(move || {
        let status = child.wait();
        // A background job can hold a terminal open after its shell has left. Other
        // commands must deliver everything they wrote.
        let seen = || {
            counts
                .iter()
                .map(|c| c.load(Ordering::Relaxed))
                .sum::<u64>()
        };
        let mut last = None;
        while terminal && last != Some(seen()) {
            last = Some(seen());
            let wait = finished.recv_timeout(Duration::from_millis(200));
            if wait == Err(mpsc::RecvTimeoutError::Disconnected) {
                break;
            }
        }
        if !terminal {
            let _ = finished.recv();
        }
        let code = status.map_or(1, |s| s.code().unwrap_or(128 + s.signal().unwrap_or(0)));
        let mut stream = writer.lock().unwrap();
        let _ = door::send(&mut *stream, door::EXIT, &[code as u8]);
        let _ = stream.shutdown(Shutdown::Both);
    });
    let mut input = Some(input);
    let mut reader = stream;
    while let Ok(Some((kind, data))) = door::receive(&mut reader) {
        match (kind, &mut input) {
            (door::DATA, Some(Input::Terminal(file) | Input::Pipe(file))) => {
                if file.write_all(&data).is_err() {
                    input = None;
                }
            }
            (door::WINDOW, Some(Input::Terminal(file))) => {
                if let Ok(size) = serde_json::from_slice::<Tty>(&data) {
                    let _ = resize(&file, &size);
                }
            }
            (door::CLOSE, Some(Input::Pipe(_))) => input = None,
            _ => {}
        }
    }
    // Either the program has left, or the person closed the window.
    let end = if terminal { Signal::HUP } else { Signal::KILL };
    let _ = kill_process_group(group, end);
    let _ = kill_process_group(group, Signal::CONT);
    Ok(())
}

fn resize(terminal: &impl AsFd, tty: &Tty) -> rustix::io::Result<()> {
    let size = Winsize {
        ws_row: tty.rows,
        ws_col: tty.cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    tcsetwinsize(terminal, size)
}

/// An empty data frame says that the server inside has answered.
fn relay_to(stream: &UnixStream, target: io::Result<OwnedFd>, name: &str) -> Res<()> {
    let target = target.map_err(|_| format!("Nothing is listening on {name} inside."))?;
    door::send(&mut &*stream, door::DATA, &[])?;
    Ok(door::relay(stream.try_clone()?, target)?)
}

/// Starts a program and waits until it prints a line that says it is ready.
fn service(command: &mut Command, ready: impl Fn(&str) -> bool) -> Res<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{name}: {e}"))?;
    let output = child.stdout.take().ok_or("No output")?;
    let mut lines = io::BufReader::new(output).lines().map_while(Result::ok);
    if !lines.any(|line| ready(&line)) {
        return Err(format!("{name} did not start.").into());
    }
    thread::spawn(move || {
        // Later messages would end the program if nobody read them.
        lines.for_each(drop);
        child.wait()
    });
    Ok(())
}

fn services(desktop: bool) -> Res<()> {
    let address = std::env::var("DBUS_SESSION_BUS_ADDRESS")?;
    let mut bus = Command::new("/usr/bin/dbus-daemon");
    bus.args(["--session", "--nofork", "--nosyslog", "--print-address=1"]);
    let started = |line: &str| !line.is_empty();
    service(bus.arg(format!("--address={address}")), started)?;
    if desktop {
        let mut screen = Command::new("/usr/bin/Xvfb");
        screen.args([DISPLAY, "-displayfd", "1", "-screen", "0", "1920x1080x24"]);
        service(screen.args(["-nolisten", "tcp"]), started)?;
        // Openbox never manages a window that opens while it is still starting.
        let mut windows = Command::new("/usr/bin/openbox");
        windows.args(["--sm-disable", "--startup", "/bin/echo ready"]);
        service(&mut windows, |line| line == "ready")?;
    }
    Ok(())
}
