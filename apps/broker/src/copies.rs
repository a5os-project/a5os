//! Files that a sandboxed agent may still be able to change.
//!
//! A program that has mapped a file into its memory changes it without a trace: even the time
//! of the last change stays as it was, for a moment on a disk and for good in memory. So no
//! check of such a file holds until an app has opened it. The app gets a copy instead, and
//! what the person approved covers its whole content.
use a5os_actions::{Code, Error, Result};
use gio::glib;
use serde_json::Value;
use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io::{self, Read, Seek, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// Copying more could take longer than anyone wants to wait.
const LARGEST: u64 = 256 << 20;
/// An app may read its file again while it is open.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);
const START: usize = 4096;
/// The libc crate lacks it.
const F_SETSIG: i32 = 10;

/// What the workspaces on this computer can write, from their policies.
pub struct Workspaces {
    any: bool,
    /// A policy that this version cannot read. It may share any folder.
    unclear: bool,
    folders: Vec<PathBuf>,
}

impl Workspaces {
    /// `folder` holds one folder for each workspace, whether it runs or not.
    pub fn read(folder: &Path) -> Self {
        let mut found = Self {
            any: false,
            unclear: false,
            folders: vec![folder.to_owned()],
        };
        match fs::read_dir(folder) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    found.any = true;
                    match fs::read(entry.path().join("policy.json")) {
                        Ok(policy) => match shared(&policy) {
                            Some(folders) => found.folders.extend(folders),
                            None => found.unclear = true,
                        },
                        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                        Err(_) => found.unclear = true,
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => found.unclear = true,
        }
        let real: Vec<_> = found
            .folders
            .iter()
            .filter_map(|folder| fs::canonicalize(folder).ok())
            .collect();
        found.folders.extend(real);
        found
    }

    fn reach(&self, real: &Path) -> bool {
        self.unclear || self.folders.iter().any(|folder| real.starts_with(folder))
    }

    /// Whether an agent may still change this file. In doubt, yes.
    pub fn can_change(&self, file: &File, metadata: &Metadata, real: &Path) -> bool {
        // A file that the person moved out of a workspace has a new path, but a
        // program inside can still hold it open. It can also have a second name.
        self.reach(real) || self.any && (metadata.nlink() > 1 || has_writer(file))
    }
}

/// The folders of `--write`, or nothing if the policy is not of the known version.
fn shared(policy: &[u8]) -> Option<Vec<PathBuf>> {
    let policy: Value = serde_json::from_slice(policy).ok()?;
    if policy["version"] != 1 {
        return None;
    }
    let folders = policy["write"].as_array()?.iter();
    folders.map(|path| Some(path.as_str()?.into())).collect()
}

/// Whether any program has the file open for writing or mapped into its memory. The kernel
/// grants a read lease only if none has. It says no for some file systems, too.
fn has_writer(file: &File) -> bool {
    let file = file.as_raw_fd();
    // SAFETY: system calls on an open file. Someone who opens the file in the meantime
    // causes a signal. SIGIO would end this program, and SIGURG does nothing.
    unsafe {
        libc::fcntl(file, F_SETSIG, libc::SIGURG);
        if libc::fcntl(file, libc::F_SETLEASE, libc::F_RDLCK) < 0 {
            return true;
        }
        libc::fcntl(file, libc::F_SETLEASE, libc::F_UNLCK);
    }
    false
}

/// The content of a file at one moment.
pub struct Content {
    pub start: Vec<u8>,
    pub hash: String,
    /// The private copy with exactly this content.
    pub copy: Option<PathBuf>,
}

impl Content {
    pub fn discard(&self) {
        if let Some(folder) = self.copy.as_deref().and_then(Path::parent) {
            let _ = fs::remove_dir_all(folder);
        }
    }
}

/// Read the whole file, and copy it under `name` if there is one.
pub fn content(file: &mut File, workspaces: &Workspaces, name: Option<&Path>) -> Result<Content> {
    let failed = |_| Error::new(Code::Unavailable, "The file could not be copied.");
    let mut copy = None;
    if let Some(name) = name {
        let folder = folder();
        private(&folder).map_err(failed)?;
        let real = fs::canonicalize(&folder).map_err(failed)?;
        if workspaces
            .folders
            .iter()
            .any(|shared| real.starts_with(shared))
        {
            return Err(Error::new(
                Code::Unavailable,
                "A workspace can change the folder for private copies, so nothing was opened.",
            ));
        }
        tidy(&folder);
        let own = real.join(glib::uuid_string_random());
        private(&own).map_err(failed)?;
        let path = own.join(name);
        let mut options = OpenOptions::new();
        options.write(true).create_new(true).mode(0o400);
        copy = Some((options.open(&path).map_err(failed)?, path));
    }
    let (mut target, copy) = copy.unzip();
    let mut found = Content {
        start: Vec::with_capacity(START),
        hash: String::new(),
        copy,
    };
    let result = (|| {
        let mut hash = glib::Checksum::new(glib::ChecksumType::Sha256).expect("SHA-256");
        file.rewind().map_err(failed)?;
        let (mut buffer, mut size) = (vec![0; 1 << 20], 0);
        loop {
            let count = file.read(&mut buffer).map_err(failed)?;
            if count == 0 {
                break;
            }
            size += count as u64;
            if size > LARGEST {
                return Err(Error::new(
                    Code::Denied,
                    "A workspace can change this file, and it is too large to copy first. Open it in Files instead.",
                ));
            }
            let part = &buffer[..count];
            hash.update(part);
            let missing = START - found.start.len();
            found.start.extend(&part[..count.min(missing)]);
            if let Some(target) = &mut target {
                target.write_all(part).map_err(failed)?;
            }
        }
        Ok(hash.string().unwrap_or_default())
    })();
    match result {
        Ok(hash) => {
            found.hash = hash;
            Ok(found)
        }
        Err(error) => {
            found.discard();
            Err(error)
        }
    }
}

fn folder() -> PathBuf {
    glib::user_cache_dir().join("a5os/opened")
}

fn private(folder: &Path) -> io::Result<()> {
    DirBuilder::new().mode(0o700).recursive(true).create(folder)
}

/// Remove copies from more than a day ago.
fn tidy(folder: &Path) {
    let old = SystemTime::now() - KEPT;
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry
            .metadata()
            .and_then(|data| data.modified())
            .is_ok_and(|time| time < old)
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Without waiting for the next copy.
pub fn tidy_later() {
    gio::spawn_blocking(|| tidy(&folder()));
}
