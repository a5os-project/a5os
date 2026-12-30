//! What a workspace may reach. Everything here is decided outside the sandbox.
use crate::Res;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub const VERSION: u32 = 1;
const PACKAGES: &[&str] = &[
    "registry.npmjs.org",
    "pypi.org",
    "files.pythonhosted.org",
    "index.crates.io",
    "static.crates.io",
    "crates.io",
    "proxy.golang.org",
    "sum.golang.org",
];

// Unknown fields may be restrictions from a newer version, so they are errors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub version: u32,
    pub name: String,
    pub client: Option<String>,
    pub read: Vec<PathBuf>,
    pub write: Vec<PathBuf>,
    pub caches: bool,
    pub actions: bool,
    pub project: Option<Project>,
    pub network: Network,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub source: PathBuf,
    pub base: String,
    pub branch: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    pub mode: Mode,
    pub hosts: Vec<Host>,
    /// Client hosts from the catalog that the person turned off.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub denied: Vec<Host>,
    pub local: Vec<u16>,
    pub publish: Vec<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Offline,
    Hosts,
    Full,
}

impl Mode {
    pub fn parse(text: &str) -> Res<Self> {
        match text {
            "offline" => Ok(Self::Offline),
            "hosts" => Ok(Self::Hosts),
            "full" => Ok(Self::Full),
            _ => Err("Choose --network offline, hosts or full.".into()),
        }
    }
}

/// A DNS name and port. Never an address, so the proxy alone picks where it leads.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Host {
    pub name: String,
    pub port: u16,
}

impl Host {
    pub fn parse(text: &str) -> Res<Self> {
        let (name, port) = match text.rsplit_once(':') {
            Some((name, port)) => (name, port.parse().ok().filter(|p| *p > 0)),
            None => (text, Some(443)),
        };
        let port = port.ok_or("Expected HOST or HOST:PORT.")?;
        let name = name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase();
        let label = |l: &str| {
            (1..=63).contains(&l.len())
                && l.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        };
        // Resolvers read a numeric last label as an IPv4 address, even 0x7f.1.
        let last = name.rsplit('.').next().unwrap_or_default();
        let numeric = last.starts_with("0x") || last.bytes().all(|b| b.is_ascii_digit());
        if name.len() > 253 || !name.contains('.') || !name.split('.').all(label) || numeric {
            return Err("Expected a full DNS name such as static.crates.io.".into());
        }
        Ok(Self { name, port })
    }

    /// One command line value, where `packages` stands for the public registries.
    pub fn expand(text: &str) -> Res<Vec<Self>> {
        if text == "packages" {
            return PACKAGES.iter().map(|h| Self::parse(h)).collect();
        }
        Ok(vec![Self::parse(text)?])
    }
}

impl TryFrom<String> for Host {
    type Error = String;
    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).map_err(|e| e.to_string())
    }
}

impl From<Host> for String {
    fn from(host: Host) -> Self {
        host.to_string()
    }
}

impl std::fmt::Display for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}:{}", self.name, self.port)
    }
}

pub fn valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    (1..=40).contains(&bytes.len())
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// A workspace's folder. `home`, `tree` and `cache` hold what the agent writes, and
/// the host never follows a link in them. Everything beside them stays outside.
#[derive(Clone)]
pub struct Store {
    pub name: String,
    pub root: PathBuf,
}

impl Store {
    pub fn new(home: &Path, name: &str) -> Res<Self> {
        if !valid_name(name) {
            return Err("Choose a name of 1–40 letters, digits, hyphens or underscores, starting with a letter or digit.".into());
        }
        Ok(Self {
            name: name.into(),
            root: home.join("Agents/sandboxes").join(name),
        })
    }

    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    pub fn tree(&self) -> PathBuf {
        self.root.join("tree")
    }

    pub fn exists(&self) -> bool {
        self.root.symlink_metadata().is_ok()
    }

    /// Fails if the name is taken, so two starts cannot share one folder.
    pub fn create(&self) -> Res<()> {
        let parent = self.root.parent().ok_or("No parent folder")?;
        private_dirs().recursive(true).create(parent)?;
        private_dirs().create(&self.root)?;
        private_dirs().create(self.home())?;
        Ok(())
    }

    /// Held while anything runs in or changes the workspace.
    pub fn lock(&self) -> Res<fs::File> {
        let dir = fs::File::open(&self.root)
            .map_err(|_| format!("No sandboxed workspace named {}.", self.name))?;
        dir.try_lock()
            .map_err(|_| format!("{} is running or busy.", self.name))?;
        Ok(dir)
    }

    pub fn load(&self) -> Res<Policy> {
        let mut text = String::new();
        fs::File::open(self.root.join("policy.json"))
            .map_err(|_| format!("No sandboxed workspace named {}.", self.name))?
            .take(1 << 20)
            .read_to_string(&mut text)?;
        let version = serde_json::from_str::<serde_json::Value>(&text)?["version"].as_u64();
        if version != Some(VERSION.into()) {
            return Err("This policy needs a different version of A5OS.".into());
        }
        let policy: Policy = serde_json::from_str(&text)?;
        if policy.name != self.name {
            return Err("This policy belongs to another workspace.".into());
        }
        Ok(policy)
    }

    /// Reads, changes and writes the policy without losing another command's change.
    pub fn edit(&self, change: impl FnOnce(&mut Policy) -> Res<()>) -> Res<()> {
        let mut options = fs::OpenOptions::new();
        options.create(true).append(true).mode(0o600);
        self.load()?;
        let lock = options.open(self.root.join("policy.lock"))?;
        lock.lock()?;
        let mut policy = self.load()?;
        change(&mut policy)?;
        self.save(&policy)
    }

    pub fn save(&self, policy: &Policy) -> Res<()> {
        let text = serde_json::to_string_pretty(policy)?;
        write_private(&self.root.join("policy.json"), text.as_bytes())
    }
}

pub fn private_dirs() -> fs::DirBuilder {
    let mut builder = fs::DirBuilder::new();
    builder.mode(0o700);
    builder
}

/// Replaces the file in one step, so a reader sees the old or the new content.
pub fn write_private(path: &Path, data: &[u8]) -> Res<()> {
    let temporary = path.with_extension(format!("{}.new", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)?;
    let written = file.write_all(data).and_then(|()| file.sync_all());
    if let Err(error) = written.and_then(|()| fs::rename(&temporary, path)) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_hosts_reject_everything_else() {
        assert!(valid_name("fix-parser_2"));
        for name in ["", "-x", ".once", "a/b", "a b", "a.b", &"x".repeat(41)] {
            assert!(!valid_name(name), "{name}");
        }
        assert_eq!(
            Host::parse("Static.Crates.io.").unwrap().to_string(),
            "static.crates.io:443"
        );
        assert_eq!(Host::parse("example.com:8443").unwrap().port, 8443);
        for text in [
            "localhost",
            "127.0.0.1",
            "0x7f.1",
            "1.0x7f",
            "[::1]:443",
            "::1",
            "a..b",
            "example.com:0",
            "example.com:x",
            "exa mple.com",
            "example.com/path",
            "",
            "user@example.com",
            "example.com:99999",
        ] {
            assert!(Host::parse(text).is_err(), "{text}");
        }
        assert_eq!(Host::expand("packages").unwrap().len(), PACKAGES.len());
    }

    #[test]
    fn unknown_versions_and_fields_never_load() {
        let home = std::env::temp_dir().join(format!("a5os-policy-{}", std::process::id()));
        let store = Store::new(&home, "demo").unwrap();
        store.create().unwrap();
        assert!(store.create().is_err());
        let policy = Policy {
            version: VERSION,
            name: "demo".into(),
            client: None,
            read: vec![],
            write: vec![],
            caches: true,
            actions: false,
            project: None,
            network: Network {
                mode: Mode::Offline,
                hosts: vec![Host::parse("example.com").unwrap()],
                denied: vec![],
                local: vec![],
                publish: vec![],
            },
        };
        store.save(&policy).unwrap();
        assert_eq!(store.load().unwrap(), policy);
        let path = store.root.join("policy.json");
        let text = fs::read_to_string(&path).unwrap();
        for changed in [
            text.replace("\"version\": 1", "\"version\": 2"),
            text.replace("\"caches\"", "\"unknown\": 1, \"caches\""),
            text.replace("\"demo\"", "\"other\""),
            text.replace("example.com:443", "127.0.0.1:443"),
        ] {
            assert_ne!(changed, text);
            fs::write(&path, changed).unwrap();
            assert!(store.load().is_err());
        }
        let _held = store.lock().unwrap();
        assert!(store.lock().is_err());
        fs::remove_dir_all(home).unwrap();
    }
}
