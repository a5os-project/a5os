//! The last changes and how to undo them, until the person logs out.
use crate::{settings::Undo, store::Store};
use a5os_actions::{Code, Error, Result};
use gio::glib;
use serde::{Deserialize, Serialize};
use std::path::Path;

const VERSION: u32 = 1;
const KEEP: usize = 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Change {
    pub id: String,
    pub client: String,
    pub summary: String,
    pub time: i64,
    pub undo: Undo,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    version: u32,
    changes: Vec<Change>,
}

impl Default for Contents {
    fn default() -> Self {
        Self {
            version: VERSION,
            changes: vec![],
        }
    }
}

pub struct Changes(Store);

impl Changes {
    pub fn new(runtime: &Path) -> Self {
        Self(Store::new(runtime.join("a5os/actions/changes.json")))
    }

    /// Fails if a new change could not be recorded. Then nothing may change.
    pub fn list(&self) -> Result<Vec<Change>> {
        self.0
            .read(|contents: &Contents| contents.version == VERSION)
            .map(|contents| contents.changes)
            .ok_or_else(unusable)
    }

    fn write(&self, changes: Vec<Change>) -> Result<()> {
        let contents = Contents {
            version: VERSION,
            changes,
        };
        self.0.write(&contents).map_err(|_| unusable())
    }

    pub fn add(&self, client: &str, summary: String, undo: Undo) -> Result<()> {
        let mut changes = self.list()?;
        changes.push(Change {
            id: glib::uuid_string_random().into(),
            client: client.into(),
            summary,
            time: glib::real_time() / 1_000_000,
            undo,
        });
        let excess = changes.len().saturating_sub(KEEP);
        changes.drain(..excess);
        self.write(changes)
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut changes = self.list()?;
        changes.retain(|change| change.id != id);
        self.write(changes)
    }
}

fn unusable() -> Error {
    Error::new(
        Code::Unavailable,
        "Changes cannot be recorded, so they could not be undone.",
    )
}
