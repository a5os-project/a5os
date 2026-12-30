//! A client from the shared catalog, as the sandbox starts it.
use crate::Res;
use crate::bwrap::{Mount, SHARED};
use crate::policy::{Host, Policy};
use crate::workspace::{home, prefix};
use a5os_clients::{Catalog, CatalogError, Client, Link, Program, Sandbox};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Selected {
    catalog: Catalog,
    pub client: Client,
    pub access: Sandbox,
}

fn host() -> Res<a5os_clients::Host> {
    let mut host = a5os_clients::Host::current();
    host.home = home()?;
    host.usr = prefix()?;
    Ok(host)
}

fn hosts(names: &[String]) -> Res<Vec<Host>> {
    names.iter().map(|name| Host::parse(name)).collect()
}

pub fn find(id: &str) -> Res<Selected> {
    let catalog = Catalog::load(&host()?).map_err(|error| match error {
        CatalogError::Newer => "Update A5OS to use this client catalog.",
        CatalogError::Unreadable => "The client catalog is not installed or cannot be read.",
    })?;
    let client = catalog.client(id).ok_or(format!("Unknown client {id}."))?;
    let access = client.sandbox.clone();
    Ok(Selected {
        client: client.clone(),
        access: access.ok_or(format!("{id} has no sandbox support yet."))?,
        catalog,
    })
}

/// Hosts a workspace may reach because of its client.
pub fn model_hosts(policy: &Policy) -> Res<Vec<Host>> {
    match &policy.client {
        Some(id) => hosts(&find(id)?.access.hosts),
        None => Ok(vec![]),
    }
}

impl Selected {
    pub fn login_hosts(&self) -> Res<Vec<Host>> {
        hosts(&self.access.login_hosts)
    }

    /// Where the client expects a sign-in file inside.
    pub fn credential_path(&self, file: &str) -> Res<PathBuf> {
        let folder = self.client.state.paths.first();
        let folder = folder.ok_or("Unexpected client folder.")?;
        Ok(host()?.expand_home(folder).join(file))
    }

    /// The program a workspace would start, resolved so that its own folder can stay
    /// hidden, and what has to be mounted for it.
    pub fn locate(&self) -> Res<(PathBuf, Vec<Mount>)> {
        let host = host()?;
        let missing = format!("{} is not installed.", self.client.name);
        let Program { mut path, .. } = host.find(&self.client).ok_or(missing.clone())?;
        if path.starts_with(host.home.join(".local/share/mise/shims")) {
            // A shim only works together with mise and its settings. Ask it for the program.
            let output = Command::new(fs::canonicalize(&path)?)
                .args(["which", &self.client.program])
                .output()?;
            path = String::from_utf8(output.stdout)?.trim_end().into();
            if !output.status.success() || !path.is_absolute() {
                return Err(missing.into());
            }
        }
        let program = fs::canonicalize(path)?;
        let mounts = shared_part(&host.home, &program).map(Mount::Read);
        Ok((program, mounts.into_iter().collect()))
    }

    /// Name and content of a script that starts the client with the options it needs in
    /// a sandbox.
    pub fn wrapper(&self, program: &Path) -> Res<(String, String)> {
        let program = program.to_str().ok_or("Unexpected path")?;
        let script = script(program, &self.access.args);
        Ok((format!("bin/{}", self.client.program), script))
    }

    /// Commands that connect the client to this workspace, each with a stable name.
    pub fn registrations(&self, actions: bool) -> Vec<(&'static str, Vec<Vec<String>>)> {
        let mut links = vec![("a5os-screen", Link::Server("a5os-screen"))];
        if actions {
            links.push(("a5os-actions", Link::Server("a5os-actions")));
        }
        links.push(("activity", Link::Activity));
        let plan = |link| self.client.plan(&self.catalog, link);
        links
            .into_iter()
            .filter_map(|(name, link)| Some((name, plan(link)?.add)))
            .collect()
    }
}

fn script(program: &str, args: &[String]) -> String {
    let quote = |text: &str| format!(" '{}'", text.replace('\'', r"'\''"));
    let args: String = args.iter().map(|a| quote(a)).collect();
    format!("#!/bin/sh\nexec{}{args} \"$@\"\n", quote(program))
}

/// The smallest folder or file that contains everything the program needs.
fn shared_part(home: &Path, program: &Path) -> Option<PathBuf> {
    let tools = home.join(".local/share/a5os/agent-tools");
    if program.starts_with("/usr") {
        return None;
    }
    if program.starts_with(&tools) {
        return Some(tools);
    }
    // A script from npm needs its package, which also holds its dependencies.
    let parts: Vec<_> = program.iter().collect();
    if let Some(at) = parts.iter().position(|p| *p == "node_modules")
        && let Some(name) = parts.get(at + 1)
    {
        let scoped = name.to_string_lossy().starts_with('@');
        let end = at + if scoped { 3 } else { 2 };
        if end < parts.len() {
            return Some(parts[..end].iter().collect());
        }
    }
    Some(program.into())
}

/// Path of a script from the shared folder, as seen inside.
pub fn shared(name: &str) -> String {
    format!("{SHARED}/{name}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packaged_catalog_has_valid_hosts_and_folders() {
        let text =
            include_str!("../../../packages/a5os-desktop/usr/share/a5os/agents/clients.json");
        for client in Catalog::parse(text).unwrap().clients {
            let access = client.sandbox.unwrap();
            assert!(!hosts(&access.hosts).unwrap().is_empty());
            assert!(!hosts(&access.login_hosts).unwrap().is_empty());
            assert!(client.state.paths[0].starts_with("~/"));
        }
    }

    #[test]
    fn scripts_quote_every_argument() {
        let args = ["--mode".into(), "a b".into(), "$(x)".into(), "it's".into()];
        assert_eq!(
            script("/opt/it's/demo", &args),
            "#!/bin/sh\nexec '/opt/it'\\''s/demo' '--mode' 'a b' '$(x)' 'it'\\''s' \"$@\"\n"
        );
    }

    #[test]
    fn only_the_program_is_shared_from_its_folder() {
        let shared = |path: &str| shared_part(Path::new("/h"), Path::new(path));
        let own = |path: &str| Some(PathBuf::from(path));
        assert_eq!(shared("/usr/bin/demo"), None);
        assert_eq!(shared("/h/.demo/bin/demo"), own("/h/.demo/bin/demo"));
        assert_eq!(
            shared("/h/.local/share/a5os/agent-tools/bin/demo"),
            own("/h/.local/share/a5os/agent-tools")
        );
        assert_eq!(
            shared("/n/node_modules/@a/b/bin/x.js"),
            own("/n/node_modules/@a/b")
        );
        assert_eq!(shared("/n/node_modules/c/x.js"), own("/n/node_modules/c"));
        assert_eq!(shared("/n/node_modules/x.js"), own("/n/node_modules/x.js"));
    }
}
