//! `agent-start NAME --sandbox`: creates a workspace or restarts it, then hands it to
//! the systemd user manager.
use crate::inner::PROXY_PORT;
use crate::paths::{Access, check_grant, overlap};
use crate::policy::{Host, Mode, Network, Policy, Store, VERSION, private_dirs};
use crate::workspace::{Runtime, home, prefix};
use crate::{Res, clients, project, signin};
use std::env;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

pub fn main(kind: &str, args: &[String]) -> Res<()> {
    let name = args.first().ok_or("Choose a name.")?;
    let home = home()?;
    let store = Store::new(&home, name)?;
    let (mut detach, mut changes) = (false, false);
    let mut policy = Policy {
        version: VERSION,
        name: name.clone(),
        client: None,
        read: vec![],
        write: vec![],
        caches: true,
        actions: false,
        project: None,
        network: Network {
            mode: Mode::Hosts,
            hosts: vec![],
            denied: vec![],
            local: vec![],
            publish: vec![],
        },
    };
    let mut rest = args[1..].iter();
    while let Some(option) = rest.next() {
        let mut value = || rest.next().ok_or(format!("{option} needs a value."));
        match option.as_str() {
            "--sandbox" => continue,
            "--detach" => {
                detach = true;
                continue;
            }
            "--client" => {
                let selected = clients::find(value()?)?;
                selected.locate()?;
                policy.client = Some(selected.client.id);
            }
            "--publish" => policy.network.publish.push(port(value()?)?),
            "--allow-local" => policy.network.local.push(port(value()?)?),
            "--no-caches" => policy.caches = false,
            "--actions" => policy.actions = true,
            "--read" => add_grant(&home, &mut policy, value()?, Access::Read)?,
            "--write" => add_grant(&home, &mut policy, value()?, Access::Write)?,
            "--network" => policy.network.mode = Mode::parse(value()?)?,
            "--allow-host" => policy.network.hosts.extend(Host::expand(value()?)?),
            _ => return Err(format!("Unknown option {option}.").into()),
        }
        changes = true;
    }
    let ports = [&policy.network.publish[..], &policy.network.local].concat();
    if ports
        .iter()
        .enumerate()
        .any(|(i, p)| ports[..i].contains(p))
    {
        return Err("Use each port once.".into());
    }
    if store.exists() {
        if changes {
            return Err(format!(
                "{name} exists. Change it with agent-sandbox grant, allow or deny, or choose another name."
            )
            .into());
        }
        store.load()?;
        drop(store.lock()?);
    } else {
        let here = env::current_dir()?;
        if here != home && here.parent().is_some() {
            policy.project = project::find(&here, name)?;
        }
        if policy.project.is_none() {
            eprintln!("Not in a Git repository. Starting with an empty project.");
        }
        create(&store, &policy)?;
    }
    if let Some(id) = &store.load()?.client {
        signin::remind(id)?;
    }
    start(&store, kind)?;
    if detach {
        println!("Started {name}");
        return Ok(());
    }
    let dispatcher = prefix()?.join("bin/a5os-agent");
    Err(Command::new(dispatcher)
        .args(["attach", name])
        .exec()
        .into())
}

/// Lower ports need rights that neither side has here.
fn port(text: &str) -> Res<u16> {
    let port = text.parse().ok().filter(|p| *p >= 1024 && *p != PROXY_PORT);
    Ok(port.ok_or("Choose a port from 1024 to 65535, except 3128.")?)
}

/// `agent-sandbox grant`: takes effect at the next start.
pub fn grant(name: &str, path: &str, access: Access) -> Res<()> {
    let home = home()?;
    let store = Store::new(&home, name)?;
    store.edit(|policy| add_grant(&home, policy, path, access))?;
    println!("Shared with {name} from its next start");
    Ok(())
}

pub fn add_grant(
    home: &std::path::Path,
    policy: &mut Policy,
    path: &str,
    access: Access,
) -> Res<()> {
    let path: PathBuf = check_grant(home, path.as_ref(), access)?;
    let mut all = policy.read.iter().chain(&policy.write);
    if let Some(other) = all.find(|p| overlap(p, &path)) {
        return Err(format!("{} is already shared.", other.display()).into());
    }
    match access {
        Access::Read => policy.read.push(path),
        Access::Write => policy.write.push(path),
    }
    Ok(())
}

fn create(store: &Store, policy: &Policy) -> Res<()> {
    store.create()?;
    let result = private_dirs()
        .create(store.tree())
        .map_err(Into::into)
        .and_then(|()| match &policy.project {
            Some(project) => project::copy(store, project),
            None => Ok(()),
        })
        .and_then(|()| store.save(policy));
    if result.is_err() {
        // Nothing ran in it yet, so this removes only what was just made.
        let _ = fs::remove_dir_all(&store.root);
    }
    result
}

fn start(store: &Store, kind: &str) -> Res<()> {
    let name = &store.name;
    let unit = format!("a5os-agent-{name}.service");
    let browsers = Runtime::path(name)?.browsers();
    let browsers = browsers.file_name().unwrap_or_default().display();
    let mut command = Command::new("systemd-run");
    command.args(["--user", "--quiet", "--collect", "--service-type=notify"]);
    command.args(["--slice=a5osagents.slice", "--expand-environment=no"]);
    command.arg(format!("--unit={unit}"));
    for property in [
        "Nice=5",
        "TasksMax=4096",
        "MemoryMax=6G",
        "MemorySwapMax=1G",
        "NotifyAccess=main",
        "TimeoutStartSec=15min",
        "TimeoutStopSec=20s",
        "RuntimeDirectoryMode=0700",
        &format!("RuntimeDirectory=a5os-sandbox-{name} {browsers}"),
    ] {
        command.args(["-p", property]);
    }
    let helper = fs::canonicalize("/proc/self/exe")?;
    command.arg("-p");
    command.arg(format!("ExecStopPost={} sweep {name}", helper.display()));
    command.arg("--working-directory=/");
    for name in ["HOME", "PATH", "TMUX_TMPDIR"] {
        if env::var_os(name).is_some() {
            command.args(["-E", name]);
        }
    }
    let dispatcher = prefix()?.join("bin/a5os-agent");
    command.arg("--").arg(dispatcher);
    // The top bar and the broker recognize a sandbox by these words.
    command.args(["server", name, kind, "--sandbox"]);
    if !command.status()?.success() {
        return Err(format!("{name} did not start. Inspect journalctl --user -u {unit}").into());
    }
    Ok(())
}

pub fn change_host(name: &str, host: &str, allow: bool) -> Res<()> {
    let store = Store::new(&home()?, name)?;
    let hosts = Host::expand(host)?;
    let model = clients::model_hosts(&store.load()?)?;
    store.edit(|policy| {
        let network = &mut policy.network;
        if network.mode != Mode::Hosts {
            return Err(format!("{name} does not use --network hosts.").into());
        }
        for host in &hosts {
            network.hosts.retain(|h| h != host);
            network.denied.retain(|h| h != host);
            if allow && !model.contains(host) {
                network.hosts.push(host.clone());
            } else if !allow && model.contains(host) {
                network.denied.push(host.clone());
            }
        }
        Ok(())
    })?;
    Runtime::path(name)?.changed()?;
    println!(
        "{} {host} for {name}",
        if allow { "Allowed" } else { "Blocked" }
    );
    Ok(())
}
