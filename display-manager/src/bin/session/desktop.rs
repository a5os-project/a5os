//! Keep the Shell overlay private to one graphical login and remove it at logout.
use super::{Installed, LIB, Result, guard, overlays, sleeps};
use gtk::{gio, glib, prelude::*};
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::process::{Pid, Signal, kill_process};
use std::cell::Cell;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::process::{Child, Command, ExitCode, ExitStatus};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

enum Event {
    Listening,
    Failed(String),
    Exited(std::io::Result<ExitStatus>),
}

// Without the checks around it, a Shell that cannot lock would keep running.
fn guarded(env: &Path) -> Result<bool> {
    let unit = Command::new("/usr/bin/systemctl")
        .args([
            "--user",
            "show",
            "org.gnome.Shell@a5os.service",
            "--property=EnvironmentFiles,ExecStartPre,ExecStartPost",
        ])
        .output()?;
    let text = String::from_utf8(unit.stdout)?;
    let has = |property: &str, value: &str| {
        text.lines()
            .any(|line| line.starts_with(property) && line.contains(value))
    };
    let command = |stage| format!("argv[]={LIB}/session --{stage}-shell ; ignore_errors=no ;");
    Ok(unit.status.success()
        && has("EnvironmentFiles=", &format!("{} ", env.display()))
        && has("ExecStartPre=", &command("before"))
        && has("ExecStartPost=", &command("after")))
}

pub fn run(installed: &Installed) -> Result<ExitCode> {
    if !Path::new("/run/systemd/seats").is_dir() {
        return Err("logind is required".into());
    }
    let directory = guard::directory()?;
    let (sender, events) = mpsc::channel();
    let listener = (sender.clone(), directory.join("listening"));
    std::thread::spawn(move || {
        let (events, heard) = listener;
        if let Err(error) = forward_lock_requests(&events, &heard) {
            let _ = events.send(Event::Failed(format!(
                "The login service could not be reached, so a request to lock could be missed. {error}"
            )));
        }
    });
    let env = directory.join("shell.env");
    if !guarded(&env)? {
        // A user manager that stays between logins can predate an update.
        Command::new("/usr/bin/systemctl")
            .args(["--user", "daemon-reload"])
            .status()?;
        if !guarded(&env)? {
            return Err("GNOME Shell service configuration missing".into());
        }
    }

    // Take the lock before touching any state left by an interrupted session.
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(directory.with_extension("lock"))?;
    lock.try_lock()
        .map_err(|_| "This account already has a desktop session open.")?;
    match directory.symlink_metadata() {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(&directory)?,
        Ok(_) => return Err("Invalid session directory".into()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => (),
        Err(err) => return Err(err.into()),
    }
    DirBuilder::new().mode(0o700).create(&directory)?;
    let result = launch(&env, &lock, installed, sender, &events);
    let refused = fs::read_to_string(directory.join("refused")).ok();
    fs::remove_dir_all(directory)?;
    match refused {
        Some(reason) => Err(reason.into()),
        None => result,
    }
}

fn launch(
    env: &Path,
    lock: &fs::File,
    installed: &Installed,
    sender: Sender<Event>,
    events: &Receiver<Event>,
) -> Result<ExitCode> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(env)?;
    writeln!(file, "G_RESOURCE_OVERLAYS={}", overlays(installed))?;
    drop(file);
    if installed.unreviewed.is_some() {
        std::thread::spawn(|| {
            // GNOME starts its notification service after the Shell.
            for _ in 0..120 {
                if notify().is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        });
    }
    // GNOME inherits the same lock if the waiting parent is interrupted.
    fcntl_setfd(lock, FdFlags::empty())?;
    // From here on no lock request is lost. Without a listener, start nothing.
    if let Event::Failed(reason) = events.recv()? {
        return Err(reason.into());
    }
    let session = Command::new("/usr/bin/gnome-session")
        .arg("--session=a5os")
        .env_remove(sleeps::VARIABLE)
        .env("XDG_SESSION_CLASS", "user")
        .spawn()?;
    let status = supervise(session, sender, events)?;
    Ok(ExitCode::from(status.code().unwrap_or(1) as u8))
}

// Wait for the end of the session. The listener can still fail until Shell hears
// lock requests by itself. That ends the session, with the reason on the screen.
// GNOME shuts down in order when its session leader receives SIGTERM.
fn supervise(
    mut session: Child,
    sender: Sender<Event>,
    events: &Receiver<Event>,
) -> Result<ExitStatus> {
    let leader = Pid::from_child(&session);
    std::thread::spawn(move || sender.send(Event::Exited(session.wait())));
    let mut failure = None;
    loop {
        match events.recv()? {
            Event::Listening => (),
            Event::Failed(reason) => {
                kill_process(leader, Signal::TERM)?;
                failure = Some(reason);
            }
            Event::Exited(status) => {
                return match failure {
                    Some(reason) => Err(reason.into()),
                    None => Ok(status?),
                };
            }
        }
    }
}

// A connection of our own. GLib ends a process that uses the shared one when the
// bus closes, and GNOME restarts the session bus at logout, before the session's
// files are gone.
fn connect(bus: gio::BusType) -> Result<gio::DBusConnection> {
    Ok(gio::DBusConnection::for_address_sync(
        &gio::dbus_address_get_for_bus_sync(bus, gio::Cancellable::NONE)?,
        gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
            | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
        None,
        gio::Cancellable::NONE,
    )?)
}

fn call(
    bus: &gio::DBusConnection,
    [name, path, interface, method]: [&str; 4],
    arguments: Option<glib::Variant>,
    timeout: i32,
) -> std::result::Result<glib::Variant, glib::Error> {
    bus.call_sync(
        Some(name),
        path,
        interface,
        method,
        arguments.as_ref(),
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        timeout,
        gio::Cancellable::NONE,
    )
}

const LOGIND: &str = "org.freedesktop.login1";

// GNOME hears lock requests once its Shell runs, a second or two after sign-in.
// Someone can close the lid before that. Keep requests from now on and repeat them
// as soon as Shell can lock. Asking twice does no harm. The greeter's note covers
// sleeps since the password. Nobody hears "loginctl lock-session" before this.
fn forward_lock_requests(events: &Sender<Event>, heard: &Path) -> Result<()> {
    let context = glib::MainContext::new();
    context.with_thread_default(|| {
        let system = connect(gio::BusType::System)?;
        let manager = ["/org/freedesktop/login1", "org.freedesktop.login1.Manager"];
        let id = std::env::var("XDG_SESSION_ID")?;
        let [path, interface] = manager;
        let session = call(
            &system,
            [LOGIND, path, interface, "GetSession"],
            Some((id,).to_variant()),
            5000,
        )?;
        let session = session.child_value(0);
        let session = session.str().ok_or("Invalid login session")?;
        let requested = Rc::new(Cell::new(false));
        let _lock = system.subscribe_to_signal(
            Some(LOGIND),
            Some("org.freedesktop.login1.Session"),
            Some("Lock"),
            Some(session),
            None,
            gio::DBusSignalFlags::NONE,
            glib::clone!(
                #[strong]
                requested,
                move |_| requested.set(true)
            ),
        );
        let _sleep = system.subscribe_to_signal(
            Some(LOGIND),
            Some(interface),
            Some("PrepareForSleep"),
            Some(path),
            None,
            gio::DBusSignalFlags::NONE,
            glib::clone!(
                #[strong]
                requested,
                // Before and after sleep. The first can predate this process.
                move |_| requested.set(true)
            ),
        );
        // Signals arrive from the moment the bus has answered a later call.
        let property = (interface, "PreparingForSleep").to_variant();
        call(
            &system,
            [LOGIND, path, "org.freedesktop.DBus.Properties", "Get"],
            Some(property),
            5000,
        )?;
        if sleeps::since(&std::env::var(sleeps::VARIABLE).unwrap_or_default()) {
            requested.set(true);
        }
        events.send(Event::Listening)?;
        let tick = Duration::from_millis(50);
        glib::timeout_source_new(tick, None, glib::Priority::DEFAULT, || {
            glib::ControlFlow::Continue
        })
        .attach(Some(&context));

        let user = connect(gio::BusType::Session)?;
        let mut hears: Option<Instant> = None;
        loop {
            context.iteration(true);
            // Shell writes this file once logind's requests reach it directly.
            // Requests from just before can still be on their way to us. Without
            // a Shell, the file is left over from an interrupted session.
            if hears.is_none() && heard.exists() && guard::lock_owner(&user).is_some() {
                hears = Some(Instant::now());
            }
            if requested.get() && guard::lock_owner(&user).is_some() {
                let shield = ["/org/gnome/ScreenSaver", "org.gnome.ScreenSaver", "Lock"];
                let [path, interface, method] = shield;
                // The reply comes when the lock is drawn, if it was not yet.
                match call(&user, [guard::SHIELD, path, interface, method], None, 1000) {
                    Err(error) if !error.matches(gio::IOErrorEnum::TimedOut) => (),
                    _ => requested.set(false),
                }
            }
            match hears {
                Some(since) if since.elapsed() > Duration::from_secs(5) && !requested.get() => {
                    return Ok(());
                }
                None if system.is_closed() || user.is_closed() => {
                    return Err("The connection was closed.".into());
                }
                _ => (),
            }
        }
    })?
}

// An update to a lock module can be a security fix, so do not leave the older
// reviewed copies unmentioned. Nothing depends on this message.
fn notify() -> Result<()> {
    let bus = connect(gio::BusType::Session)?;
    let body = "GNOME was updated before A5OS reviewed its screen lock. \
                The previous lock stays in use until the next A5OS update.";
    let arguments = glib::Variant::tuple_from_iter([
        "A5OS".to_variant(),
        0u32.to_variant(),
        "system-lock-screen-symbolic".to_variant(),
        "Screen lock update pending".to_variant(),
        body.to_variant(),
        Vec::<String>::new().to_variant(),
        glib::VariantDict::new(None).end(),
        (-1i32).to_variant(),
    ]);
    bus.call_sync(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        "org.freedesktop.Notifications",
        "Notify",
        Some(&arguments),
        None,
        gio::DBusCallFlags::NONE,
        5000,
        gio::Cancellable::NONE,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failing_listener_ends_the_session_with_its_reason() {
        let session = || Command::new("/usr/bin/sleep").arg("60").spawn().unwrap();
        let (sender, events) = mpsc::channel();
        sender.send(Event::Listening).unwrap();
        sender.send(Event::Failed("No answer".into())).unwrap();
        let start = Instant::now();
        let error = supervise(session(), sender, &events).unwrap_err();
        assert_eq!(error.to_string(), "No answer");
        assert!(start.elapsed() < Duration::from_secs(30));

        let (sender, events) = mpsc::channel();
        let done = Command::new("/usr/bin/true").spawn().unwrap();
        assert!(supervise(done, sender, &events).unwrap().success());
    }
}
