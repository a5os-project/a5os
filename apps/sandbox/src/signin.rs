//! A separate sign-in for sandboxed workspaces. The person's own is never read.
//!
//! Only `login` ever writes the saved one. Each run gets a copy, and nothing comes back
//! from it. A program inside can put someone else's refresh token beside the real account
//! names, and only the provider could tell, so the next run and Ask would use that account.
use crate::clients;
use crate::door::{self, Limits};
use crate::once::Temporary;
use crate::paths::{place_file, remove_file, unchanged};
use crate::policy::{Store, private_dirs, write_private};
use crate::session::{self, Purpose};
use crate::workspace::home;
use crate::{Res, keyring, signals};
use a5os_clients::Credential;
use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LARGEST: u64 = 64 * 1024;

pub fn file(id: &str, path: &str) -> Res<PathBuf> {
    let name = Path::new(path)
        .file_name()
        .ok_or("Unexpected sign-in file.")?;
    Ok(home()?
        .join(".local/share/a5os/sandbox")
        .join(id)
        .join(name))
}

/// A sign-in file for one run, in the private home, where the client can also replace it.
pub struct Copy {
    store: Store,
    saved: PathBuf,
    inside: PathBuf,
    data: Vec<u8>,
}

impl Copy {
    /// Only for the holder of the workspace lock, before anything runs in it.
    pub fn place(store: &Store, id: &str, path: &str, at: &Path) -> Res<Option<Self>> {
        clear(store);
        let saved = file(id, path)?;
        let Some(data) = read(&saved)? else {
            return Ok(None);
        };
        if data.len() as u64 > LARGEST {
            return Err(format!("Sign in again with agent-sandbox login {id}").into());
        }
        let inside = at.strip_prefix(home()?)?.to_path_buf();
        // Says what to remove, also after a crash.
        let list = inside.to_str().ok_or("Unexpected path")?;
        write_private(&placed(store), list.as_bytes())?;
        place_file(&store.home(), &inside, &data)?;
        Ok(Some(Self {
            store: store.clone(),
            saved,
            inside,
            data,
        }))
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        // A renewed sign-in often ends the old one. Only this fact is kept, because an agent
        // can write anything into its copy. A login since then has replaced the old one.
        let current = read(&self.saved).is_ok_and(|now| now.as_ref() == Some(&self.data));
        if current && !unchanged(&self.store.home(), &self.inside, &self.data) {
            let _ = write_private(&changed(&self.saved), b"");
        }
        clear(&self.store);
    }
}

fn read(path: &Path) -> Res<Option<Vec<u8>>> {
    let mut data = Vec::new();
    match fs::File::open(path) {
        Ok(file) => file.take(LARGEST + 1).read_to_end(&mut data)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    Ok(Some(data))
}

fn placed(store: &Store) -> PathBuf {
    store.root.join("signin")
}

/// Marks a saved sign-in after some run has changed its copy.
fn changed(saved: &Path) -> PathBuf {
    saved.with_file_name("changed")
}

/// Removes the copy of a run that has ended, even one that was killed.
pub fn clear(store: &Store) {
    if let Ok(inside) = fs::read_to_string(placed(store)) {
        let _ = remove_file(&store.home(), Path::new(&inside));
        let _ = fs::remove_file(placed(store));
    }
}

/// What to do when a client no longer accepts its sign-in, if that is likely.
pub fn advice(id: &str) -> String {
    let saved = clients::find(id).map(|s| match &s.access.credential {
        Credential::File { path, .. } => file(id, path).ok(),
        Credential::Token { .. } => None,
    });
    match saved {
        Ok(Some(saved)) if changed(&saved).exists() => format!(
            "An earlier sandbox changed its copy of the {id} sign-in, so the saved one may no longer work. Run agent-sandbox login {id} if it asks you to sign in."
        ),
        _ => String::new(),
    }
}

fn ready(id: &str) -> Res<bool> {
    match &clients::find(id)?.access.credential {
        Credential::Token { .. } => keyring::has(id),
        Credential::File { path, .. } => Ok(file(id, path)?.is_file()),
    }
}

pub fn status(id: &str) -> Res<()> {
    println!(
        "{}",
        if ready(id)? {
            "Ready"
        } else {
            "Sign in to use"
        }
    );
    Ok(())
}

/// A workspace without a sign-in starts anyway, so say what is missing.
pub fn remind(id: &str) -> Res<()> {
    if !ready(id)? {
        eprintln!("{id} is not signed in for sandboxes. Run agent-sandbox login {id}");
    } else if let advice = advice(id)
        && !advice.is_empty()
    {
        eprintln!("{advice}");
    }
    Ok(())
}

pub fn login(id: &str) -> Res<()> {
    signals::block();
    let selected = clients::find(id)?;
    let access = &selected.access;
    // The client's sign-in hosts are open only here, in a sandbox without a project.
    let (temporary, policy) = Temporary::new(Some(id), selected.login_hosts()?)?;
    let session = session::open(
        &temporary.store,
        &policy,
        &temporary.runtime,
        Purpose::Login,
    )?;
    let program = session.program.ok_or("No client")?;
    let mut argv = vec![program.to_str().ok_or("Unexpected path")?.to_owned()];
    let (Credential::Token { login, .. } | Credential::File { login, .. }) = &access.credential;
    argv.extend(login.iter().cloned());
    if door::terminal(&session.sandbox.door, argv)? != 0 {
        return Err("The sign-in did not finish. Nothing was saved.".into());
    }
    match &access.credential {
        Credential::Token { .. } => {
            let token = ask("Paste the token from above. It will not be shown: ")?;
            keyring::store(id, &token)?;
        }
        Credential::File { path, .. } => {
            let inside = selected.credential_path(path)?;
            let inside = inside.to_str().ok_or("Unexpected path")?;
            let limits = Limits {
                bytes: LARGEST,
                time: Duration::from_secs(20),
            };
            let data = door::output(&session.sandbox.door, &["/bin/cat", inside], limits)
                .map_err(|_| "The client did not save a sign-in.")?;
            let target = file(id, path)?;
            private_dirs()
                .recursive(true)
                .create(target.parent().ok_or("No folder")?)?;
            write_private(&target, &data)?;
            let _ = fs::remove_file(changed(&target));
        }
    }
    println!("Signed in to {id} for sandboxed workspaces.");
    Ok(())
}

/// Reads one line without showing it.
fn ask(question: &str) -> Res<String> {
    let saved = tcgetattr(io::stdin())?;
    let mut hidden = saved.clone();
    hidden.local_modes.remove(LocalModes::ECHO);
    tcsetattr(io::stdin(), OptionalActions::Flush, &hidden)?;
    print!("{question}");
    io::stdout().flush()?;
    let mut line = String::new();
    let read = io::stdin().lock().take(LARGEST).read_line(&mut line);
    tcsetattr(io::stdin(), OptionalActions::Now, &saved)?;
    println!();
    read?;
    let token = line.trim();
    if token.len() < 8 || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("That is not a token. Nothing was saved.".into());
    }
    Ok(token.into())
}

pub fn logout(id: &str) -> Res<()> {
    let removed = match &clients::find(id)?.access.credential {
        Credential::Token { .. } => keyring::remove(id)?,
        Credential::File { path, .. } => {
            let saved = file(id, path)?;
            let _ = fs::remove_file(changed(&saved));
            fs::remove_file(saved).is_ok()
        }
    };
    if !removed {
        return Err(format!("{id} was not signed in for sandboxes.").into());
    }
    println!("Removed the sign-in. Running workspaces keep it until they stop.");
    Ok(())
}
