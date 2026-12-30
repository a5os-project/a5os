//! The private desktop. Xvfb, Openbox, the bus and the VNC server run inside, where a
//! program that attacks one of them gains nothing new.
use crate::door::{self, Limits, Request};
use crate::policy::{Store, private_dirs};
use crate::workspace::{Runtime, home, prefix};
use crate::{Res, clean, filter};
use rustix::fs::{FlockOperation, flock};
use rustix::process::{Resource, Rlimit, setrlimit};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const TEXT: u64 = 1 << 20;
const PICTURE: u64 = 1 << 26;
const VIEW: &str = "/tmp/a5os-view";

/// The agent can replace the server, so the viewer may not do anything it asks for beyond
/// showing pictures. `agent-view` repeats this list for workspaces without a sandbox.
const VIEWER: &[&str] = &[
    // Every other type opens a dialog for a password, a certificate or a key.
    "-SecurityTypes=None",
    // These two dialogs would show the server's own words.
    "-AlertOnFatalError=0",
    "-ReconnectOnError=0",
    "-SendClipboard=0",
    "-SendPrimary=0",
    "-AcceptClipboard=0",
    "-SetPrimary=0",
    // The viewer also takes clipboard text that it never asked for, whatever the options
    // above say. It drops text that is longer than this.
    "-MaxCutText=0",
    "-RemoteResize=0",
    "-Shared=1",
];
/// Address space of the viewer, which normally needs half. The server picks the size of the
/// picture, and one message could otherwise claim gigabytes.
const VIEWER_MEMORY: u64 = 1 << 30;

/// Inside, there is one screen and nothing else uses its number.
pub const DISPLAY: &str = ":0";

/// Runs one `agent-screen` operation with the dispatcher inside.
pub fn screen(name: &str, args: &[&str]) -> Res<()> {
    let store = Store::new(&home()?, name)?;
    store.load()?;
    let door = Runtime::path(name)?.door();
    let picture = matches!(args, ["png" | "screenshot"]);
    let mut words = args.to_vec();
    if args == ["screenshot"] {
        words = vec!["png"];
    }
    let dispatcher = prefix()?.join("bin/a5os-agent");
    let mut argv = vec![
        dispatcher.to_str().ok_or("Unexpected path")?,
        "screen",
        name,
    ];
    argv.extend(words);
    let limits = Limits {
        bytes: if picture { PICTURE } else { TEXT },
        time: Duration::from_secs(60),
    };
    let mut data = Vec::new();
    let (code, errors) = door::run(&door, &Request::run(argv), io::empty(), &mut data, limits)?;
    if code != 0 {
        return Err(clean(errors.trim_start_matches("a5os-agent: "), 500).into());
    }
    let mut output = io::stdout().lock();
    if !picture {
        for line in String::from_utf8_lossy(&data).lines() {
            writeln!(output, "{}", clean(line, 4096))?;
        }
        return Ok(());
    }
    if !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("Screen capture failed.".into());
    }
    if args == ["png"] {
        return Ok(output.write_all(&data)?);
    }
    let folder = home()?.join("Agents/screenshots");
    fs::create_dir_all(&folder)?;
    let id = fs::read_to_string("/proc/sys/kernel/random/uuid")?;
    let path = folder.join(format!("{name}.{}.png", &id[..8]));
    let mut options = OpenOptions::new();
    let mut file = options
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    file.write_all(&data)?;
    writeln!(output, "{}", path.display())?;
    Ok(())
}

struct Folder(std::path::PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Shows the desktop in a local viewer. The server runs inside, and its bytes arrive
/// through the door on a private socket.
pub fn view(name: &str, control: bool) -> Res<()> {
    if std::env::var_os("DISPLAY").is_none() {
        return Err("Open the viewer from your graphical session.".into());
    }
    filter::no_crash_handler_or_stop()?;
    let runtime = Runtime::path(name)?;
    let door = runtime.door();
    let _held = if control {
        Some(hold_control(&runtime.shared().join("control"))?)
    } else {
        None
    };
    let id = fs::read_to_string("/proc/sys/kernel/random/uuid")?;
    let folder = Folder(runtime.0.join(format!("view-{}", &id[..8])));
    private_dirs().create(&folder.0)?;
    let inside = format!("{VIEW}-{}", &id[..8]);
    let accept = u8::from(control);
    let server = Request::run([
        "/usr/bin/X0tigervnc".into(),
        "-display".into(),
        DISPLAY.into(),
        "-desktop".into(),
        format!("A5OS • {name}"),
        "-rfbport".into(),
        "-1".into(),
        "-rfbunixpath".into(),
        inside.clone(),
        "-rfbunixmode".into(),
        "0600".into(),
        "-SecurityTypes".into(),
        "None".into(),
        format!("-AcceptKeyEvents={accept}"),
        format!("-AcceptPointerEvents={accept}"),
        "-AcceptSetDesktopSize=0".into(),
        "-AcceptCutText=0".into(),
        "-SendCutText=0".into(),
        "-MaxDisconnectionTime=10".into(),
    ]);
    let (ended, server_ended) = mpsc::channel();
    let server_door = door.clone();
    thread::spawn(move || {
        let limits = Limits {
            bytes: TEXT,
            time: Duration::from_secs(7 * 24 * 3600),
        };
        let result = door::run(&server_door, &server, io::empty(), &mut io::sink(), limits);
        let _ = ended.send(result.map_or_else(|e| e.to_string(), |(_, errors)| errors));
    });
    let request = Request::Socket {
        path: inside.into(),
    };
    let mut tries = 0;
    while door::connect(&door, &request).is_err() {
        tries += 1;
        if let Ok(problem) = server_ended.try_recv() {
            return Err(format!("Cannot start local screen sharing. {problem}").into());
        }
        if tries == 100 {
            return Err("Local screen sharing timed out.".into());
        }
        thread::sleep(Duration::from_millis(50));
    }
    let socket = folder.0.join("view");
    let listener = UnixListener::bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if let Ok(inside) = door::connect(&door, &request) {
                thread::spawn(move || door::relay(inside, stream));
            }
        }
    });
    let mut viewer = Command::new("/usr/bin/xtigervncviewer");
    viewer
        .args(VIEWER)
        .arg(format!("-ViewOnly={}", 1 - accept))
        .arg(&socket)
        .env("XDG_CONFIG_HOME", &folder.0)
        .stdin(Stdio::null())
        // Its log repeats what the server says, control characters included.
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: one system call between fork and exec.
    unsafe {
        viewer.pre_exec(|| {
            let limit = Rlimit {
                current: Some(VIEWER_MEMORY),
                maximum: Some(VIEWER_MEMORY),
            };
            Ok(setrlimit(Resource::As, limit)?)
        })
    };
    let started = Instant::now();
    if !viewer.status()?.success() {
        return Err("The viewer ended with an error.".into());
    }
    if started.elapsed() < Duration::from_secs(1) {
        eprintln!("The viewer closed at once. The workspace did not offer its screen as expected.");
    }
    Ok(())
}

/// Input tools take a shared lock on the same file and wait while a person holds this.
fn hold_control(path: &Path) -> Res<File> {
    let file = File::open(path).map_err(|_| "The workspace is not running.")?;
    for _ in 0..20 {
        if flock(&file, FlockOperation::NonBlockingLockExclusive).is_ok() {
            return Ok(file);
        }
        thread::sleep(Duration::from_millis(100));
    }
    // The agent can hold a shared lock for as long as it likes.
    eprintln!("The agent did not pause its input. You can both move the pointer.");
    Ok(file)
}
