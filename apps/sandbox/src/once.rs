//! `agent-sandbox once`: one request to a client in a sandbox that leaves nothing.
use crate::clients;
use crate::door::{self, Limits, Request};
use crate::policy::{Host, Mode, Network, Policy, Store, VERSION, private_dirs, write_private};
use crate::session::{self, Purpose};
use crate::workspace::Runtime;
use crate::{Res, signals, signin};
use a5os_clients::{AskFormat, RequestFiles};
use rustix::process::{Signal, pidfd_send_signal};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::Duration;

const PREFIX: &str = "a5os-sandbox-once.";
const REPLY: u64 = 64 * 1024;
const REQUEST: u64 = 1 << 20;
const TIME: Duration = Duration::from_secs(300);

/// A workspace in the runtime folder, which is in memory. Deleted when dropped, and by
/// the next one if this process was killed.
pub struct Temporary {
    pub runtime: Runtime,
    pub store: Store,
    _lock: File,
}

impl Temporary {
    pub fn new(client: Option<&str>, hosts: Vec<Host>) -> Res<(Self, Policy)> {
        let id = fs::read_to_string("/proc/sys/kernel/random/uuid")?;
        let runtime = Runtime::path(&format!("once.{}", id.trim()))?;
        clear_old(runtime.0.parent().ok_or("No runtime folder")?);
        private_dirs().create(&runtime.0)?;
        let lock = File::open(&runtime.0)?;
        lock.try_lock()?;
        private_dirs().create(runtime.shared())?;
        write_private(&runtime.shared().join("agent-sandbox"), b"")?;
        let store = Store {
            name: "once".into(),
            root: runtime.0.join("work"),
        };
        let temporary = Self {
            runtime,
            store,
            _lock: lock,
        };
        let store = &temporary.store;
        private_dirs().create(&store.root)?;
        private_dirs().create(store.home())?;
        private_dirs().create(store.tree())?;
        let policy = Policy {
            version: VERSION,
            name: "once".into(),
            client: client.map(Into::into),
            read: vec![],
            write: vec![],
            caches: false,
            actions: false,
            project: None,
            network: Network {
                mode: Mode::Hosts,
                hosts,
                denied: vec![],
                local: vec![],
                publish: vec![],
            },
        };
        store.save(&policy)?;
        Ok((temporary, policy))
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.runtime.0);
    }
}

fn clear_old(folder: &Path) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(PREFIX)
            && entry.file_type().is_ok_and(|t| t.is_dir())
            && let Ok(dir) = File::open(entry.path())
            && dir.try_lock().is_ok()
        {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

pub fn main(id: &str, schema: &str, instructions: Option<&str>) -> Res<()> {
    signals::block();
    let selected = clients::find(id)?;
    let schema = fs::read_to_string(schema).map_err(|e| format!("{schema}: {e}"))?;
    serde_json::from_str::<serde_json::Value>(&schema).map_err(|e| format!("Schema: {e}"))?;
    let instructions = match instructions {
        Some(path) => fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?,
        None => String::new(),
    };
    // An absolute path inside the private home, whichever home that is.
    let reply = format!("{}/reply", crate::workspace::home()?.display());
    let request = a5os_clients::Request {
        instructions: &instructions,
        schema: &schema,
        files: Some(RequestFiles {
            schema: &clients::shared("schema.json"),
            output: &reply,
        }),
    };
    let ask = selected.client.ask(&request);
    let ask = ask.map_err(|_| format!("{id} cannot answer single requests."))?;
    let mut input = ask.preamble.into_bytes();
    let start = input.len() as u64;
    io::stdin()
        .lock()
        .take(REQUEST + 1)
        .read_to_end(&mut input)?;
    if input.len() as u64 - start > REQUEST {
        return Err("The request is too long.".into());
    }
    let (temporary, policy) = Temporary::new(Some(id), vec![])?;
    write_private(
        &temporary.runtime.shared().join("schema.json"),
        schema.as_bytes(),
    )?;
    let session = session::open(
        &temporary.store,
        &policy,
        &temporary.runtime,
        Purpose::Single,
    )?;
    let process = session.sandbox.process()?;
    signals::watch(move |signal| {
        // Ending the sandbox ends the request below, and this process cleans up.
        if signal != libc::SIGWINCH {
            let _ = pidfd_send_signal(&process, Signal::KILL);
        }
    });
    let program = session.program.ok_or("No client")?;
    let mut argv = vec![program.to_str().ok_or("Unexpected path")?.to_owned()];
    argv.extend(ask.args);
    let door = &session.sandbox.door;
    let in_file = ask.format == AskFormat::CodexFile;
    let limits = Limits {
        // Progress on standard output is dropped when the reply is a file.
        bytes: if in_file { 1 << 24 } else { REPLY },
        time: TIME,
    };
    let mut standard = io::stdout();
    let mut nowhere = io::sink();
    let output: &mut dyn Write = if in_file { &mut nowhere } else { &mut standard };
    let (code, errors) = door::run(
        door,
        &Request::run(argv),
        io::Cursor::new(input),
        output,
        limits,
    )?;
    if code != 0 {
        // Lumen shows only the beginning, and the client's words can be long.
        let mut reason = format!("{id} failed ({code}).");
        for text in [signin::advice(id), errors] {
            if !text.is_empty() {
                reason = format!("{reason} {text}");
            }
        }
        return Err(reason.into());
    }
    if in_file {
        let limits = Limits {
            bytes: REPLY,
            time: Duration::from_secs(20),
        };
        standard.write_all(&door::output(door, &["/bin/cat", &reply], limits)?)?;
    }
    Ok(standard.flush()?)
}
