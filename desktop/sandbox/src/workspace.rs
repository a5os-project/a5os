//! Turns a policy into mounts and an environment.
use crate::Res;
use crate::bwrap::{Mount, SHARED, Spec};
use crate::inner::PROXY_PORT;
use crate::network::RESOLVER;
use crate::paths::{Access, check_grant};
use crate::policy::{Mode, Policy, Store, private_dirs, write_private};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Downloads that every project shares. Their parent folders can hold tokens.
pub const CACHES: &[&str] = &[
    ".cargo/registry",
    ".npm/_cacache",
    ".cache/uv",
    "go/pkg/mod",
];

/// Where this copy of A5OS is installed. Tests run from another folder than `/usr`.
pub fn prefix() -> Res<PathBuf> {
    let helper = fs::canonicalize("/proc/self/exe")?;
    let prefix = helper.ancestors().nth(3);
    Ok(prefix.ok_or("Unexpected installation folder")?.into())
}

pub fn home() -> Res<PathBuf> {
    let home = env::var_os("HOME").ok_or("HOME is not set.")?;
    Ok(fs::canonicalize(home)?)
}

/// Sockets of a running workspace. `shared` in it is what the workspace sees.
pub struct Runtime(pub PathBuf);

impl Runtime {
    pub fn path(name: &str) -> Res<Self> {
        let base = env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set.")?;
        Ok(Self(Path::new(&base).join(format!("a5os-sandbox-{name}"))))
    }

    /// Only the holder of the workspace lock may call this. systemd creates the folder
    /// for a unit, and a killed command can leave one behind.
    pub fn create(name: &str) -> Res<Self> {
        let runtime = Self::path(name)?;
        crate::browser::sweep(&runtime.browsers());
        empty_folder(&runtime.browsers())?;
        empty_folder(&runtime.0)?;
        private_dirs().create(runtime.shared())?;
        // Mount point for the helper in a folder that is read-only inside.
        write_private(&runtime.shared().join("agent-sandbox"), b"")?;
        Ok(runtime)
    }

    /// Browsers get a short path, because Flatpak adds a long one and a socket's path may
    /// not exceed 107 bytes. The number comes from the name, so a later command finds it.
    pub fn browsers(&self) -> PathBuf {
        let name = self.0.file_name().unwrap_or_default().as_encoded_bytes();
        let mix = |hash: u64, byte: &u8| (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3);
        let hash = name.iter().fold(0xcbf2_9ce4_8422_2325, mix);
        self.0.with_file_name(format!("a5os-browser-{hash:016x}"))
    }

    pub fn shared(&self) -> PathBuf {
        self.0.join("shared")
    }

    pub fn door(&self) -> PathBuf {
        self.0.join("door")
    }

    /// Tells a running workspace to read its policy again, and waits until it has.
    pub fn changed(&self) -> Res<()> {
        if self.running() {
            let mut stream = std::os::unix::net::UnixStream::connect(self.0.join("changed"))?;
            stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
            std::io::Read::read_exact(&mut stream, &mut [0])?;
        }
        Ok(())
    }

    pub fn remove(&self) {
        crate::browser::sweep(&self.browsers());
        for path in [&self.browsers(), &self.0] {
            let _ = fs::remove_dir_all(path);
        }
    }

    pub fn running(&self) -> bool {
        let data = fs::symlink_metadata(self.door());
        data.is_ok_and(|d| d.file_type().is_socket())
            && std::os::unix::net::UnixStream::connect(self.door()).is_ok()
    }
}

fn empty_folder(path: &Path) -> Res<()> {
    let Err(error) = private_dirs().create(path) else {
        return Ok(());
    };
    let data = fs::symlink_metadata(path).map_err(|_| error)?;
    let owner = rustix::process::getuid().as_raw();
    if !data.is_dir() || data.uid() != owner || data.permissions().mode() & 0o077 != 0 {
        return Err(format!("{} is not private.", path.display()).into());
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

/// `serving` is false for the short sandboxes that export or list a stopped
/// workspace. Those need none of the person's grants.
pub fn spec(store: &Store, policy: &Policy, runtime: &Runtime, serving: bool) -> Res<Spec> {
    let home = home()?;
    let mut mounts = Vec::new();
    if let Some(project) = &policy.project {
        let objects = crate::project::objects(&project.source)?;
        mounts.extend(objects.into_iter().map(Mount::Read));
    }
    if serving {
        // Checked again at each start, because folders change between starts.
        for path in &policy.read {
            same(path, check_grant(&home, path, Access::Read)?)?;
            mounts.push(Mount::Read(path.clone()));
        }
        for path in &policy.write {
            same(path, check_grant(&home, path, Access::Write)?)?;
            mounts.push(Mount::Write(path.clone()));
        }
    }
    if serving && policy.caches {
        for name in CACHES {
            let lower = home.join(name);
            // Skip a link, because it could lead to a folder that must stay hidden.
            if fs::canonicalize(&lower).is_ok_and(|real| real == lower && real.is_dir()) {
                let layer = store.root.join("cache").join(name.replace('/', "-"));
                for part in ["upper", "work"] {
                    private_dirs().recursive(true).create(layer.join(part))?;
                }
                let at = lower.clone();
                mounts.push(Mount::Overlay { lower, layer, at });
            }
        }
    }
    let prefix = prefix()?;
    if prefix != Path::new("/usr") {
        mounts.push(Mount::Read(prefix.clone()));
    }
    let env = environment(&home, &prefix, policy);
    Ok(Spec {
        name: policy.name.clone(),
        private_home: store.home(),
        tree: store.tree(),
        shared: runtime.shared(),
        home,
        mounts,
        resolver: (policy.network.mode == Mode::Full).then_some(RESOLVER),
        env,
    })
}

/// A grant names a resolved path. If a link now leads elsewhere, ask again.
fn same(path: &Path, real: PathBuf) -> Res<()> {
    if path != real {
        return Err(format!("{} changed since it was shared.", path.display()).into());
    }
    Ok(())
}

fn environment(home: &Path, prefix: &Path, policy: &Policy) -> Vec<(String, OsString)> {
    let mut env = Vec::new();
    let mut set = |name: &str, value: OsString| env.push((name.to_owned(), value));
    for name in [
        "LANG", "LANGUAGE", "LC_ALL", "LC_CTYPE", "USER", "LOGNAME", "TZ",
    ] {
        if let Some(value) = env::var_os(name) {
            set(name, value);
        }
    }
    let mut path = OsString::from(format!("{SHARED}/bin:"));
    for folder in [
        prefix.join("bin"),
        home.join(".local/bin"),
        home.join(".cargo/bin"),
    ] {
        path.push(folder);
        path.push(":");
    }
    path.push("/usr/local/bin:/usr/bin:/bin:");
    path.push(prefix.join("share/a5os/agent-bin"));
    set("PATH", path);
    set("HOME", home.into());
    set("SHELL", "/bin/bash".into());
    let runtime = format!("/run/user/{}", rustix::process::getuid().as_raw());
    set(
        "DBUS_SESSION_BUS_ADDRESS",
        format!("unix:path={runtime}/bus").into(),
    );
    set("XDG_RUNTIME_DIR", runtime.into());
    if policy.network.mode == Mode::Hosts {
        for name in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
            set(name, format!("http://127.0.0.1:{PROXY_PORT}").into());
        }
        for name in ["NO_PROXY", "no_proxy"] {
            set(name, "localhost,127.0.0.1,::1".into());
        }
        // Node's own fetch ignores the variables above without this one.
        set("NODE_USE_ENV_PROXY", "1".into());
    }
    set("AGENT_WORKSPACE", policy.name.clone().into());
    set("A5OS_SANDBOX", policy.name.clone().into());
    env
}
