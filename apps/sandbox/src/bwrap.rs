//! The bubblewrap command. The root starts empty, so whatever is not listed here
//! does not exist inside.
use crate::Res;
use crate::paths::{group_only, mount_point, open_exact, overlap};
use rustix::fs::{MemfdFlags, SeekFrom, memfd_create, seek};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::Write;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};

pub const SHARED: &str = "/run/a5os";
pub const HELPER: &str = "/run/a5os/agent-sandbox";

pub enum Mount {
    Read(PathBuf),
    Write(PathBuf),
    Overlay {
        lower: PathBuf,
        layer: PathBuf,
        at: PathBuf,
    },
}

impl Mount {
    fn at(&self) -> &Path {
        match self {
            Self::Read(at) | Self::Write(at) => at,
            Self::Overlay { at, .. } => at,
        }
    }
}

pub struct Spec {
    pub name: String,
    /// The person's home path. Inside, a private folder is mounted there.
    pub home: PathBuf,
    pub private_home: PathBuf,
    pub tree: PathBuf,
    /// Read-only folder at `/run/a5os` with the policy copy and sockets.
    pub shared: PathBuf,
    pub mounts: Vec<Mount>,
    /// Address of the name server, for a workspace with a network of its own.
    pub resolver: Option<&'static str>,
    pub env: Vec<(String, OsString)>,
}

/// Arguments for `bwrap --args FD`, and the files those arguments refer to.
#[derive(Default)]
pub struct Arguments {
    pub list: Vec<OsString>,
    pub files: Vec<OwnedFd>,
}

impl Arguments {
    pub fn add<S: Into<OsString>>(&mut self, items: impl IntoIterator<Item = S>) {
        self.list.extend(items.into_iter().map(Into::into));
    }

    pub fn file(&mut self, file: OwnedFd) -> String {
        let number = file.as_raw_fd().to_string();
        self.files.push(file);
        number
    }

    fn bind(&mut self, option: &str, source: &Path, at: &Path) -> Res<()> {
        let number = self.file(open_exact(source)?);
        self.add([option.into(), number.into(), OsString::from(at)]);
        Ok(())
    }
}

/// A file that exists only in memory and at the given descriptor.
pub fn memory(data: &[u8]) -> Res<OwnedFd> {
    let mut file = File::from(memfd_create("a5os", MemfdFlags::CLOEXEC)?);
    file.write_all(data)?;
    seek(&file, SeekFrom::Start(0))?;
    Ok(file.into())
}

pub fn arguments(spec: &Spec) -> Res<Arguments> {
    let mut args = Arguments::default();
    args.add([
        "--unshare-user",
        "--disable-userns",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--unshare-cgroup",
        "--unshare-net",
        "--die-with-parent",
        "--new-session",
        "--clearenv",
        "--cap-drop",
        "ALL",
        "--hostname",
        &spec.name,
        "--ro-bind",
        "/usr",
        "/usr",
    ]);
    for name in ["bin", "sbin", "lib", "lib32", "lib64"] {
        let link = Path::new("/").join(name);
        if let Ok(target) = fs::read_link(&link) {
            args.add(["--symlink".into(), target.into_os_string(), link.into()]);
        }
    }
    args.add(["--ro-bind", "/etc", "/etc"]);
    hide_etc(&mut args);
    let machine = fs::read_to_string("/proc/sys/kernel/random/uuid")?.replace('-', "");
    let machine = args.file(memory(machine.as_bytes())?);
    args.add(["--ro-bind-data", &machine, "/etc/machine-id"]);
    args.add(["--proc", "/proc", "--dev", "/dev"]);
    // Kernel keyrings are not namespaced, and their names show up here.
    for keys in ["/proc/keys", "/proc/key-users"] {
        args.add(["--ro-bind", "/dev/null", keys]);
    }
    for path in ["/tmp", "/var/tmp", "/run"] {
        args.add(["--tmpfs", path]);
    }
    if let Some(address) = spec.resolver {
        // Usually a link to the host's `/run`, which does not exist inside.
        let link = fs::read_link("/etc/resolv.conf").unwrap_or_default();
        let file = match link.strip_prefix("../run").or(link.strip_prefix("/run")) {
            Ok(inside) => Path::new("/run").join(inside),
            Err(_) => "/etc/resolv.conf".into(),
        };
        let data = args.file(memory(format!("nameserver {address}\n").as_bytes())?);
        args.add(["--ro-bind-data".into(), data.into(), file.into_os_string()]);
    }
    let runtime = format!("/run/user/{}", rustix::process::getuid().as_raw());
    args.add(["--perms", "0700", "--dir", &runtime]);
    args.add(["--perms", "1777", "--dir", "/tmp/.X11-unix"]);
    args.bind("--bind-fd", &spec.private_home, &spec.home)?;
    mount_below(spec, &spec.tree, false)?;
    args.bind("--bind-fd", &spec.tree, &spec.tree)?;
    for (index, mount) in spec.mounts.iter().enumerate() {
        let at = mount.at();
        // One mount inside another would put a mount point in a folder the agent can
        // write, or hide part of what the person allowed.
        let clash = |other: &Path| overlap(at, other);
        if clash(&spec.tree) || spec.mounts[..index].iter().any(|m| clash(m.at())) {
            return Err(format!("{} overlaps another shared folder.", at.display()).into());
        }
        let source = match mount {
            Mount::Read(path) | Mount::Write(path) => path,
            Mount::Overlay { lower, .. } => lower,
        };
        mount_below(spec, at, !source.is_dir())?;
        match mount {
            Mount::Read(path) => args.bind("--ro-bind-fd", path, path)?,
            Mount::Write(path) => args.bind("--bind-fd", path, path)?,
            Mount::Overlay { lower, layer, at } => args.add([
                "--overlay-src".into(),
                OsString::from(lower),
                "--overlay".into(),
                layer.join("upper").into(),
                layer.join("work").into(),
                at.into(),
            ]),
        }
    }
    args.bind("--ro-bind-fd", &spec.shared, Path::new(SHARED))?;
    let helper = fs::canonicalize("/proc/self/exe")?;
    args.bind("--ro-bind-fd", &helper, Path::new(HELPER))?;
    let filter = args.file(crate::filter::file()?);
    args.add(["--seccomp", &filter, "--remount-ro", "/"]);
    for (name, value) in &spec.env {
        args.add(["--setenv".into(), name.into(), value.clone()]);
    }
    args.add(["--chdir".into(), OsString::from(&spec.tree)]);
    Ok(args)
}

fn hide_etc(args: &mut Arguments) {
    let mut hidden = Vec::new();
    for name in ["ppp", "chatscripts", "cups"] {
        let path = Path::new("/etc").join(name);
        if path.is_dir() {
            hidden.push((path, true));
        }
    }
    let mut found = Vec::new();
    group_only(Path::new("/etc"), &mut found);
    found.retain(|(path, _)| !hidden.iter().any(|(h, _)| path.starts_with(h)));
    hidden.extend(found);
    for (path, folder) in hidden {
        if folder {
            args.add(["--perms", "0555", "--tmpfs"]);
            args.add([path.clone().into_os_string(), "--remount-ro".into()]);
        } else {
            args.add(["--ro-bind", "/dev/null"]);
        }
        args.add([path]);
    }
}

fn mount_below(spec: &Spec, at: &Path, file: bool) -> Res<()> {
    match at.strip_prefix(&spec.home) {
        Ok(inside) => mount_point(&spec.private_home, inside, file),
        // Bubblewrap creates these on its own empty root.
        Err(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_isolate_by_default_and_refuse_overlaps() {
        let top = std::env::temp_dir().join(format!("a5os-bwrap-{}", std::process::id()));
        for dir in ["home", "tree", "shared", "docs/sub"] {
            fs::create_dir_all(top.join(dir)).unwrap();
        }
        let top = fs::canonicalize(top).unwrap();
        let spec = |mounts| Spec {
            name: "demo".into(),
            home: "/home/person".into(),
            private_home: top.join("home"),
            tree: top.join("tree"),
            shared: top.join("shared"),
            mounts,
            resolver: None,
            env: vec![("TOKEN".into(), "value".into())],
        };
        let args = arguments(&spec(vec![Mount::Read(top.join("docs"))])).unwrap();
        let text: Vec<_> = args.list.iter().map(|a| a.to_string_lossy()).collect();
        for option in [
            "--unshare-user",
            "--disable-userns",
            "--unshare-pid",
            "--unshare-ipc",
            "--unshare-net",
            "--clearenv",
            "--die-with-parent",
            "--cap-drop",
            "--seccomp",
            "--new-session",
        ] {
            assert!(text.iter().any(|a| a == option), "{option}");
        }
        // Options that continue after a failed step would weaken the sandbox silently.
        assert!(
            !text
                .iter()
                .any(|a| a.contains("-try") || a == "--not-a-security-boundary")
        );
        let root = text.iter().rposition(|a| a == "--remount-ro").unwrap();
        assert_eq!(text[root + 1], "/");
        let write: Vec<_> = text
            .iter()
            .enumerate()
            .filter(|(_, a)| *a == "--bind-fd" || *a == "--bind")
            .map(|(i, _)| text[i + 2].to_string())
            .collect();
        let tree = top.join("tree").display().to_string();
        assert_eq!(write, ["/home/person".to_owned(), tree]);
        for mounts in [
            vec![
                Mount::Read(top.join("docs")),
                Mount::Write(top.join("docs/sub")),
            ],
            vec![Mount::Write(top.clone())],
        ] {
            assert!(arguments(&spec(mounts)).is_err());
        }
        fs::remove_dir_all(top).unwrap();
    }
}
