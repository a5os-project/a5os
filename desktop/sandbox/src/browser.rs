//! Chromium beside the sandbox, for agents that test web pages. It cannot run inside,
//! because its own sandbox needs the namespaces that ours withholds.
//!
//! It runs with a private home and bus, without a network, and with every permission
//! that its Flatpak asks for removed. `flatpak run --sandbox` would remove them all by
//! itself, but Chromium's own sandbox does not start that way. The workspace gets its
//! DevTools pipe as bytes and no say in its options.
//!
//! Its files go to a small file system in an unnamed file on the disk. The full size of that
//! is the limit, and nothing is left of it once the program that serves it has ended.
use crate::door::{self, Request};
use crate::policy::{Host, private_dirs, write_private};
use crate::proxy::Proxy;
use crate::sandbox::inherit;
use crate::{Res, relay, signals};
use rustix::fs::{CWD, Mode, OFlags, ftruncate, openat};
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

const LIMIT: usize = 4;
/// Everything that one browser can write, downloads and its profile included.
const DISK: u64 = 1 << 30;
const APP: &str = "org.chromium.Chromium";
const FLAGS: &[&str] = &[
    "--headless",
    "--remote-debugging-pipe",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-background-networking",
    "--disable-sync",
    "--window-size=1600,900",
    "--user-data-dir=/tmp/profile",
    "--proxy-server=socks5://127.0.0.1:1080",
    // Loopback goes to the workspace too, never to the Flatpak itself.
    "--proxy-bypass-list=<-loopback>",
];

/// A workspace's connection and the thread that serves it.
type Running = (UnixStream, JoinHandle<()>);

pub struct Browsers {
    folder: PathBuf,
    /// A folder on the disk that the workspace cannot see.
    disks: PathBuf,
    door: PathBuf,
    proxy: Option<Arc<Proxy>>,
    /// The workspace has a full network, so the browser uses that one.
    full: bool,
    next: AtomicUsize,
    /// Nothing starts any more once this is empty.
    running: Mutex<Option<Vec<Running>>>,
}

/// Each of these cleans up one part when a browser ends, whatever ended it.
struct Process(Child);
struct Folder(PathBuf);
struct Listener(UnixListener);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // The bus is gone by now, but its portal could have started one more part.
        end_instances(&self.0);
        thread::sleep(Duration::from_millis(100));
        end_instances(&self.0);
        unmount(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Ends browsers that a killed supervisor left behind. systemd calls this after the unit.
pub fn sweep(browsers: &Path) {
    for entry in fs::read_dir(browsers).into_iter().flatten().flatten() {
        end_instances(&entry.path());
        unmount(&entry.path());
    }
}

fn unmount(folder: &Path) {
    let disk = folder.join("disk");
    // A disk whose program was killed cannot even be looked at, but still be unmounted.
    if fs::symlink_metadata(&disk).is_ok_and(|_| !mounted(folder)) {
        return;
    }
    let mut command = signals::command("/usr/bin/fusermount3");
    command.args(["-u", "-z", "-q", "--"]).arg(disk);
    let _ = command.stdin(Stdio::null()).status();
}

fn mounted(folder: &Path) -> bool {
    let device = |path: &Path| fs::symlink_metadata(path).map(|data| data.dev()).ok();
    device(&folder.join("disk")) != device(folder)
}

/// Mounts an empty file system at `disk` in the folder, and leads every place that Flatpak
/// lets the browser write to it. The rest of the folder is in memory that the whole login
/// session shares, and only holds sockets and Flatpak's notes.
fn mount(folder: &Path, disks: &Path) -> Res<Process> {
    let file = openat(
        CWD,
        disks,
        OFlags::TMPFILE | OFlags::RDWR | OFlags::CLOEXEC,
        Mode::from_raw_mode(0o600),
    )?;
    ftruncate(&file, DISK)?;
    let image = format!("/proc/self/fd/{}", file.as_raw_fd());
    let files = [file];
    let run = |program: &str| {
        let mut command = signals::command(program);
        inherit(&mut command, &files);
        command.env_clear().env("PATH", "/usr/bin:/bin");
        command.stdin(Stdio::null()).stdout(Stdio::null());
        command.stderr(Stdio::null());
        command
    };
    let user = rustix::process::getuid().as_raw();
    let group = rustix::process::getgid().as_raw();
    let mut format = run("/usr/sbin/mke2fs");
    // Forced twice, because the disk of another workspace's browser can be mounted under the
    // same /proc/self/fd name. This file is new, and nobody else has it.
    format.args(["-q", "-F", "-F", "-t", "ext4"]);
    format.args(["-O", "^has_journal", "-m", "0"]);
    format.arg("-E").arg(format!(
        "root_owner={user}:{group},lazy_itable_init=1,nodiscard"
    ));
    // The reason is for the workspace's log. The agent only hears that it failed.
    format.stderr(Stdio::inherit());
    if !format.arg(&image).status()?.success() {
        return Err("The browser's disk could not be made.".into());
    }
    let disk = folder.join("disk");
    private_dirs().create(&disk)?;
    let mut serve = run("/usr/bin/fuse2fs");
    serve.args(["-f", "-o", "rw,nosuid,nodev"]).arg(image);
    let mut server = Process(serve.arg(&disk).spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            return "The browser needs the package fuse2fs.".into();
        }
        format!("fuse2fs: {error}")
    })?);
    for _ in 0..500 {
        if mounted(folder) {
            for name in ["home", "tmp", "app"] {
                private_dirs().create(disk.join(name))?;
            }
            // Flatpak binds these two to /tmp and /run/flatpak/app inside.
            for (link, name) in [
                (format!(".flatpak/{APP}/tmp"), "tmp"),
                (format!("app/{APP}"), "app"),
            ] {
                let link = folder.join("run").join(link);
                private_dirs()
                    .recursive(true)
                    .create(link.parent().ok_or("No folder")?)?;
                symlink(disk.join(name), link)?;
            }
            return Ok(server);
        }
        if server.0.try_wait()?.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    Err("The browser's disk did not start.".into())
}

/// Flatpak moves each part of the browser into a scope of its own, outside our unit, and
/// the parts that its portal starts do not end with the browser. The private runtime
/// folder lists exactly ours, and the scope's name contains the same number.
fn end_instances(folder: &Path) {
    let groups = fs::read_to_string("/proc/self/cgroup").unwrap_or_default();
    let user = format!("/user@{}.service/", rustix::process::getuid().as_raw());
    let Some((before, _)) = groups.trim().trim_start_matches("0::/").split_once(&user) else {
        return;
    };
    let slice = PathBuf::from(format!("/sys/fs/cgroup/{before}{user}app.slice"));
    for entry in fs::read_dir(folder.join("run/.flatpak"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.bytes().all(|b| b.is_ascii_digit()) {
            let scope = slice.join(format!("app-flatpak-{APP}-{name}.scope"));
            let _ = fs::write(scope.join("cgroup.kill"), "1");
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // Wakes the thread that waits for connections.
        let _ = rustix::net::shutdown(&self.0, rustix::net::Shutdown::Both);
    }
}

impl Browsers {
    pub fn new(
        folder: &Path,
        disks: &Path,
        door: &Path,
        proxy: Option<Arc<Proxy>>,
        full: bool,
    ) -> Arc<Self> {
        Arc::new(Self {
            folder: folder.into(),
            disks: disks.into(),
            door: door.into(),
            proxy,
            full,
            next: AtomicUsize::new(0),
            running: Mutex::new(Some(Vec::new())),
        })
    }

    /// Answers a `browser` request, then carries the DevTools pipe on the connection.
    pub fn open(self: &Arc<Self>, mut stream: UnixStream) {
        let mut running = self.running.lock().unwrap();
        let Some(list) = running.as_mut() else {
            return;
        };
        list.retain(|(_, thread)| !thread.is_finished());
        if list.len() >= LIMIT {
            let _ = writeln!(stream, "error Close another browser first");
            return;
        }
        let (browsers, Ok(kept)) = (self.clone(), stream.try_clone()) else {
            return;
        };
        // This thread has to outlive the browser, which ends with whoever started it.
        let thread = thread::spawn(move || {
            if let Err(error) = browsers.run(&mut stream) {
                let _ = writeln!(stream, "error {error}");
            }
            let _ = stream.shutdown(Shutdown::Both);
        });
        list.push((kept, thread));
    }

    /// Ends every browser and waits until each has cleaned up after itself.
    pub fn close(&self) {
        for (stream, thread) in self.running.lock().unwrap().take().into_iter().flatten() {
            let _ = stream.shutdown(Shutdown::Both);
            let _ = thread.join();
        }
    }

    fn run(self: &Arc<Self>, stream: &mut UnixStream) -> Res<()> {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let kept = Folder(self.folder.join(number.to_string()));
        let folder = &kept.0;
        let shared = folder.join("shared");
        for path in [folder, &shared, &folder.join("run")] {
            private_dirs().create(path)?;
        }
        let _disk = mount(folder, &self.disks)?;
        write_private(&shared.join("relay.py"), include_bytes!("relay.py"))?;
        let _listener = self.listen(UnixListener::bind(shared.join("proxy"))?)?;
        let _bus = start_bus(folder)?;
        let mut command = signals::command("/usr/bin/flatpak");
        environment(&mut command, folder);
        command.args(["run", "--system", "--no-a11y-bus", "--no-documents-portal"]);
        command.arg("--die-with-parent").args(removals(folder)?);
        command.arg(format!("--filesystem={}:ro", shared.display()));
        command.args(["--command=python3", &format!("{APP}//stable"), "-I"]);
        command.arg(shared.join("relay.py")).args(FLAGS);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut browser = Process(command.spawn().map_err(|e| format!("flatpak: {e}"))?);
        let mut commands = browser.0.stdin.take().ok_or("No pipe")?;
        let mut replies = browser.0.stdout.take().ok_or("No pipe")?;
        stream.set_read_timeout(None)?;
        stream.set_write_timeout(None)?;
        stream.write_all(b"ok\n")?;
        let mut input = stream.try_clone()?;
        let sending = thread::spawn(move || {
            let _ = relay::pass(&mut input, &mut commands);
        });
        let ended = stream.try_clone()?;
        let receiving = {
            let mut output = stream.try_clone()?;
            thread::spawn(move || {
                let _ = relay::pass(&mut replies, &mut output);
                let _ = ended.shutdown(Shutdown::Both);
            })
        };
        // Closing the pipe asks Chromium to quit. Dropping it insists.
        let _ = sending.join();
        for _ in 0..40 {
            if browser.0.try_wait()?.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        drop(browser);
        let _ = receiving.join();
        Ok(())
    }

    fn listen(self: &Arc<Self>, listener: UnixListener) -> Res<Listener> {
        let kept = Listener(listener.try_clone()?);
        let browsers = self.clone();
        thread::spawn(move || {
            while let Ok((stream, _)) = listener.accept() {
                let browsers = browsers.clone();
                thread::spawn(move || browsers.connect(stream).map_err(|e| e.to_string()));
            }
        });
        Ok(kept)
    }

    /// One SOCKS connection. Loopback means the workspace, as it does for programs
    /// inside. Everything else follows the same rules as their connections.
    fn connect(&self, mut stream: UnixStream) -> Res<()> {
        stream.set_read_timeout(Some(Duration::from_secs(20)))?;
        let target = read_target(&mut stream)?;
        let answer = |stream: &mut UnixStream, code: u8| {
            stream.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0])
        };
        let request = match &target {
            Target::Workspace(port) => Some(Request::Port { port: *port }),
            Target::Host(Host { name, port }) | Target::Other(name, port) if self.full => {
                Some(Request::Host {
                    name: name.clone(),
                    port: *port,
                })
            }
            _ => None,
        };
        if let Some(request) = request {
            let Ok(inside) = door::connect(&self.door, &request) else {
                return Ok(answer(&mut stream, 5)?);
            };
            answer(&mut stream, 0)?;
            stream.set_read_timeout(None)?;
            return Ok(door::relay(inside, stream)?);
        }
        match target {
            Target::Host(host) => {
                let opened = self.proxy.as_ref().ok_or(2).and_then(|proxy| {
                    let outside = proxy.admit(&host);
                    outside
                        .map(|o| (proxy, o))
                        .map_err(|e| if e.allowed { 4 } else { 2 })
                });
                match opened {
                    Ok((proxy, outside)) => {
                        answer(&mut stream, 0)?;
                        proxy.carry(stream, outside, &host)?;
                    }
                    Err(code) => answer(&mut stream, code)?,
                }
            }
            _ => answer(&mut stream, 2)?,
        }
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
enum Target {
    Workspace(u16),
    Host(Host),
    /// An address or a name that the host list cannot contain.
    Other(String, u16),
}

fn read_target(stream: &mut (impl Read + Write)) -> Res<Target> {
    let mut read = |count: usize| -> Res<Vec<u8>> {
        let mut data = vec![0; count];
        stream.read_exact(&mut data)?;
        Ok(data)
    };
    let greeting = read(2)?;
    read(greeting[1].into())?;
    if greeting[0] != 5 {
        return Err("Unexpected protocol".into());
    }
    stream.write_all(&[5, 0])?;
    let mut read = |count: usize| -> Res<Vec<u8>> {
        let mut data = vec![0; count];
        stream.read_exact(&mut data)?;
        Ok(data)
    };
    let head = read(4)?;
    if head[..3] != [5, 1, 0] {
        return Err("Unexpected request".into());
    }
    let name = match head[3] {
        1 => {
            let bytes: [u8; 4] = read(4)?.try_into().map_err(|_| "Short address")?;
            Ok(IpAddr::from(Ipv4Addr::from(bytes)))
        }
        4 => {
            let bytes: [u8; 16] = read(16)?.try_into().map_err(|_| "Short address")?;
            Ok(IpAddr::from(Ipv6Addr::from(bytes)))
        }
        3 => {
            let length = read(1)?[0];
            Err(String::from_utf8(read(length.into())?)?)
        }
        _ => return Err("Unexpected address".into()),
    };
    let port = read(2)?;
    Ok(classify(name, u16::from_be_bytes([port[0], port[1]])))
}

fn classify(name: Result<IpAddr, String>, port: u16) -> Target {
    match name {
        Ok(address) if address.is_loopback() => Target::Workspace(port),
        Ok(address) => Target::Other(address.to_string(), port),
        Err(name) => {
            let name = name.trim_end_matches('.').to_ascii_lowercase();
            // Chromium sends an address from a link in the form of a name.
            let plain = name.trim_start_matches('[').trim_end_matches(']');
            if let Ok(address) = plain.parse::<IpAddr>() {
                return classify(Ok(address), port);
            }
            if name == "localhost" || name.ends_with(".localhost") {
                return Target::Workspace(port);
            }
            match Host::parse(&format!("{name}:{port}")) {
                Ok(host) => Target::Host(host),
                Err(_) => Target::Other(name, port),
            }
        }
    }
}

fn environment(command: &mut Command, folder: &Path) {
    command
        .env_clear()
        .current_dir("/")
        .env("PATH", "/usr/bin:/bin");
    command
        .env("LANG", "C.UTF-8")
        .env("HOME", folder.join("disk/home"));
    // Lists only our own instances, which is how they are found again at the end.
    command.env("XDG_RUNTIME_DIR", folder.join("run"));
    let address = format!("unix:path={}", folder.join("run/bus").display());
    command.env("DBUS_SESSION_BUS_ADDRESS", &address);
    command.env("DBUS_SYSTEM_BUS_ADDRESS", address);
}

/// Options that take back what the installed version asks for. Read at every start, so
/// an update cannot add a permission unnoticed.
fn removals(folder: &Path) -> Res<Vec<String>> {
    let mut command = signals::command("/usr/bin/flatpak");
    environment(&mut command, folder);
    command.args(["info", "--system", "--show-permissions"]);
    let output = command.args([APP, "stable"]).output()?;
    if !output.status.success() {
        return Err(
            "Chromium is not installed for this computer. A person can install it from \
             Accounts in A5OS Welcome or with: \
             flatpak install --system flathub org.chromium.Chromium//stable"
                .into(),
        );
    }
    parse_permissions(&String::from_utf8(output.stdout)?)
}

fn parse_permissions(text: &str) -> Res<Vec<String>> {
    let (mut section, mut options) = ("", Vec::new());
    for line in text.lines() {
        if line.starts_with('[') {
            section = line;
        }
        // The private bus has none of the names that the other sections allow.
        let Some((key, values)) = line.split_once('=').filter(|_| section == "[Context]") else {
            continue;
        };
        let option = match key {
            "shared" => "--unshare",
            "sockets" => "--nosocket",
            "devices" => "--nodevice",
            "filesystems" => "--nofilesystem",
            "features" => "--disallow",
            // Folders in the private home.
            "persistent" => continue,
            _ => return Err(format!("Chromium asks for an unknown permission: {key}.").into()),
        };
        for value in values
            .split(';')
            .filter(|v| !v.is_empty() && !v.starts_with('!'))
        {
            let value = match value.rsplit_once(':') {
                Some((path, "ro" | "rw" | "create")) if key == "filesystems" => path,
                _ => value,
            };
            options.push(format!("{option}={value}"));
        }
    }
    Ok(options)
}

/// A bus that can start Flatpak's portal, which Chromium needs for its own sandbox, and
/// nothing else. The person's session bus stays out of reach.
fn start_bus(folder: &Path) -> Res<Process> {
    let services = folder.join("services");
    private_dirs().create(&services)?;
    write_private(
        &services.join("org.freedesktop.portal.Flatpak.service"),
        b"[D-BUS Service]\nName=org.freedesktop.portal.Flatpak\nExec=/usr/libexec/flatpak-portal\n",
    )?;
    let config = folder.join("bus.conf");
    write_private(
        &config,
        format!(
            "<busconfig><type>session</type><listen>unix:path={}</listen>\
             <servicedir>{}</servicedir><policy context=\"default\">\
             <allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/>\
             <allow own=\"*\"/></policy></busconfig>",
            folder.join("run/bus").display(),
            services.display()
        )
        .as_bytes(),
    )?;
    let mut command = signals::command("/usr/bin/dbus-daemon");
    environment(&mut command, folder);
    command.args(["--nofork", "--nosyslog"]);
    command.arg(format!("--config-file={}", config.display()));
    // The portal inherits these, so neither may be a pipe that closes.
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let bus = Process(command.spawn().map_err(|e| format!("dbus-daemon: {e}"))?);
    for _ in 0..100 {
        if UnixStream::connect(folder.join("run/bus")).is_ok() {
            return Ok(bus);
        }
        thread::sleep(Duration::from_millis(20));
    }
    Err("The browser's bus did not start.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(bytes: &[u8]) -> Res<Target> {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        client.write_all(bytes).unwrap();
        client.shutdown(Shutdown::Write).unwrap();
        read_target(&mut server)
    }

    #[test]
    fn every_permission_is_taken_back() {
        let text = "[Context]\nshared=network;ipc;\nsockets=x11;\ndevices=all;\n\
            filesystems=home;xdg-run/a:ro;!host;/run/b;\nfeatures=devel;\npersistent=.x;\n\n\
            [Session Bus Policy]\norg.example.Name=talk\n";
        let expected = [
            "--unshare=network",
            "--unshare=ipc",
            "--nosocket=x11",
            "--nodevice=all",
            "--nofilesystem=home",
            "--nofilesystem=xdg-run/a",
            "--nofilesystem=/run/b",
            "--disallow=devel",
        ];
        assert_eq!(parse_permissions(text).unwrap(), expected);
        assert!(parse_permissions("[Context]\nnew-thing=all;\n").is_err());
        assert!(parse_permissions("").unwrap().is_empty());
    }

    #[test]
    fn loopback_means_the_workspace_and_addresses_are_refused() {
        let name = |name: &str, port| {
            let mut bytes = vec![5, 1, 0, 5, 1, 0, 3, name.len() as u8];
            bytes.extend(name.as_bytes());
            bytes.extend(u16::to_be_bytes(port));
            ask(&bytes).unwrap()
        };
        for host in [
            "localhost",
            "LOCALHOST.",
            "decoy.localhost",
            "127.0.0.1",
            "[::1]",
            "::1",
        ] {
            assert_eq!(name(host, 3000), Target::Workspace(3000), "{host}");
        }
        let host = Host::parse("example.com").unwrap();
        assert_eq!(name("Example.com", 443), Target::Host(host));
        for host in [
            "192.168.1.1",
            "0.0.0.0",
            "[::]",
            "::ffff:127.0.0.1",
            "intranet",
            "",
            "0x7f.1",
            "a b.example.com",
        ] {
            assert!(matches!(name(host, 443), Target::Other(..)), "{host}");
        }
        let address = |bytes: &[u8]| {
            let kind = if bytes.len() == 4 { 1 } else { 4 };
            ask(&[&[5, 1, 0, 5, 1, 0, kind], bytes, &[1, 187]].concat()).unwrap()
        };
        assert_eq!(address(&[127, 0, 0, 9]), Target::Workspace(443));
        assert_eq!(
            address(&Ipv6Addr::LOCALHOST.octets()),
            Target::Workspace(443)
        );
        for bytes in [&[0, 0, 0, 0][..], &[10, 0, 0, 1], &[1, 1, 1, 1], &[0; 16]] {
            assert!(matches!(address(bytes), Target::Other(..)));
        }
        for bytes in [
            &[4, 1, 0][..],
            &[5, 1, 0, 5, 2, 0, 1],
            &[5, 1, 0, 5, 1, 0, 9],
            &[5],
        ] {
            assert!(ask(bytes).is_err());
        }
    }
}
