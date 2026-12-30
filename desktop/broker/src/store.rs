//! Small private JSON files. A file that this version cannot read counts as
//! empty and is never overwritten.
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 1024 * 1024;

pub struct Store(PathBuf);

impl Store {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    /// `None` means that the file exists but cannot be used.
    pub fn read<T: DeserializeOwned + Default>(&self, check: impl Fn(&T) -> bool) -> Option<T> {
        let mut bytes = Vec::new();
        match fs::File::open(&self.0) {
            Ok(file) if file.metadata().is_ok_and(|m| m.is_file()) => {
                file.take(MAX_FILE + 1).read_to_end(&mut bytes).ok()?;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Some(T::default()),
            _ => return None,
        }
        if bytes.len() as u64 > MAX_FILE {
            return None;
        }
        serde_json::from_slice(&bytes).ok().filter(check)
    }

    pub fn write(&self, value: &impl Serialize) -> io::Result<()> {
        let folder = self.0.parent().unwrap_or(Path::new("/"));
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
        let temporary = self
            .0
            .with_extension(format!("{}.new", gio::glib::uuid_string_random()));
        let result = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .and_then(|mut file| {
                file.write_all(&serde_json::to_vec(value)?)?;
                file.sync_all()
            })
            .and_then(|()| fs::rename(&temporary, &self.0));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}
