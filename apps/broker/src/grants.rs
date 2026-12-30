//! Permissions a person gave. The files are the only copy, so an edit or a
//! deletion counts at once.
use crate::{caller::Identity, store::Store};
use a5os_actions::{Code, Error, Result};
use gio::glib;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    pub id: String,
    pub client: String,
    pub scope: String,
    pub created: i64,
    /// The one run of a workspace that this belongs to. Its name can be reused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invocation: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    version: u32,
    grants: Vec<Grant>,
}

impl Default for Contents {
    fn default() -> Self {
        Self {
            version: VERSION,
            grants: vec![],
        }
    }
}

pub struct Grants {
    saved: Store,
    session: Store,
}

impl Grants {
    pub fn new(state: &Path, runtime: &Path) -> Self {
        let file = |folder: &Path, name| -> PathBuf { folder.join("a5os/actions").join(name) };
        Self {
            saved: Store::new(file(state, "grants.json")),
            session: Store::new(file(runtime, "workspaces.json")),
        }
    }

    fn read(store: &Store) -> Option<Vec<Grant>> {
        store
            .read(|contents: &Contents| contents.version == VERSION)
            .map(|contents| contents.grants)
    }

    fn write(store: &Store, grants: Vec<Grant>) -> Result<()> {
        let contents = Contents {
            version: VERSION,
            grants,
        };
        store.write(&contents).map_err(|error| {
            eprintln!("Permissions could not be saved: {error}");
            Error::new(Code::Unavailable, "Permissions could not be saved.")
        })
    }

    fn store(&self, identity: &Identity) -> &Store {
        match identity.invocation {
            Some(_) => &self.session,
            None => &self.saved,
        }
    }

    pub fn allows(&self, identity: &Identity, scope: &str) -> bool {
        let client = identity.client.to_string();
        Self::read(self.store(identity))
            .unwrap_or_default()
            .iter()
            .any(|grant| {
                grant.client == client
                    && grant.scope == scope
                    && grant.invocation == identity.invocation
            })
    }

    /// Returns whether it was saved. The approved call may still run once if not.
    pub fn add(&self, identity: &Identity, scope: &str) -> bool {
        let store = self.store(identity);
        let Some(mut grants) = Self::read(store) else {
            eprintln!(
                "The permissions file is damaged or from a newer version. Move it away to save permissions again."
            );
            return false;
        };
        grants.push(Grant {
            id: glib::uuid_string_random().into(),
            client: identity.client.to_string(),
            scope: scope.into(),
            created: glib::real_time() / 1_000_000,
            invocation: identity.invocation.clone(),
        });
        Self::write(store, grants).is_ok()
    }

    pub fn list(&self) -> Vec<Grant> {
        [&self.saved, &self.session]
            .into_iter()
            .flat_map(|store| Self::read(store).unwrap_or_default())
            .collect()
    }

    /// Remove matching grants and return them.
    pub fn remove(&self, matches: impl Fn(&Grant) -> bool) -> Result<Vec<Grant>> {
        let mut removed = vec![];
        for store in [&self.saved, &self.session] {
            let (gone, kept): (Vec<_>, Vec<_>) = Self::read(store)
                .unwrap_or_default()
                .into_iter()
                .partition(&matches);
            if !gone.is_empty() {
                Self::write(store, kept)?;
                removed.extend(gone);
            }
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use a5os_actions::{Caller, Client};
    use std::{fs, os::unix::fs::PermissionsExt};

    fn label(name: &str) -> Identity {
        Identity {
            client: Client::Label(name.into()),
            caller: Caller::Program,
            invocation: None,
        }
    }

    fn workspace(run: &str) -> Identity {
        Identity {
            client: Client::Workspace("ui".into()),
            caller: Caller::Workspace,
            invocation: Some(run.into()),
        }
    }

    fn scratch(name: &str) -> (PathBuf, Grants) {
        let root = std::env::temp_dir().join(format!("a5os-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let grants = Grants::new(&root.join("state"), &root.join("run"));
        (root, grants)
    }

    #[test]
    fn a_grant_covers_one_client_scope_and_run() {
        let (root, grants) = scratch("scope");
        assert!(!grants.allows(&label("a"), "windows"));
        assert!(grants.add(&label("a"), "windows"));
        assert!(grants.add(&workspace("1"), "windows"));
        assert!(grants.allows(&label("a"), "windows"));
        assert!(!grants.allows(&label("b"), "windows"));
        assert!(!grants.allows(&label("a"), "files.names"));
        assert!(!grants.allows(&label("ui"), "windows"));
        assert!(grants.allows(&workspace("1"), "windows"));
        assert!(!grants.allows(&workspace("2"), "windows"));
        let file = root.join("state/a5os/actions/grants.json");
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!fs::read_to_string(&file).unwrap().contains("invocation"));
        assert_eq!(grants.list().len(), 2);
        assert_eq!(grants.remove(|g| g.client == "label:a").unwrap().len(), 1);
        assert!(!grants.allows(&label("a"), "windows"));
        assert!(grants.allows(&workspace("1"), "windows"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unusable_files_give_nothing_and_are_left_alone() {
        let (root, grants) = scratch("corrupt");
        let folder = root.join("state/a5os/actions");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("grants.json");
        let row = r#"{"id":"1","client":"label:a","scope":"windows","created":1}"#;
        let valid = format!(r#"{{"version":1,"grants":[{row}]}}"#);
        fs::write(&file, &valid).unwrap();
        assert!(grants.allows(&label("a"), "windows"));
        for text in [
            String::new(),
            "{".into(),
            valid[..valid.len() - 1].into(),
            valid.replace("\"version\":1", "\"version\":2"),
            format!("[{row}]"),
            r#"{"version":1,"grants":[{"client":"label:a","scope":"windows"}]}"#.into(),
            format!("{valid}{}", " ".repeat(1024 * 1024)),
        ] {
            fs::write(&file, &text).unwrap();
            assert!(!grants.allows(&label("a"), "windows"));
            assert!(!grants.add(&label("a"), "windows"));
            assert!(grants.remove(|_| true).unwrap().is_empty());
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(!grants.allows(&label("a"), "windows") && !grants.add(&label("a"), "windows"));
        fs::remove_dir_all(root).unwrap();
    }
}
