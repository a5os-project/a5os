//! `agent-sandbox show`: what a workspace can reach, in words.
use crate::policy::{Host, Mode, Policy, Store};
use crate::workspace::{CACHES, Runtime, home};
use crate::{Res, clients, proxy};
use serde_json::json;
use std::path::Path;

pub fn main(name: &str, as_json: bool) -> Res<()> {
    let home = home()?;
    let store = Store::new(&home, name)?;
    let policy = store.load()?;
    let model = clients::model_hosts(&policy)?;
    let blocked = blocked(&store, &policy, &model);
    let running = Runtime::path(name)?.running();
    if as_json {
        let data = json!({
            "policy": policy, "running": running, "tree": store.tree(), "blocked": blocked,
        });
        println!("{}", serde_json::to_string_pretty(&data)?);
        return Ok(());
    }
    let short = |path: &Path| match path.strip_prefix(&home) {
        Ok(inside) => format!("~/{}", inside.display()),
        Err(_) => path.display().to_string(),
    };
    let row = |label: &str, text: &str| println!("{label:<9} {text}");
    row("State", if running { "running" } else { "stopped" });
    let copy = match &policy.project {
        Some(project) => format!(
            " (copy of {} at {})",
            short(&project.source),
            &project.base[..project.base.len().min(7)]
        ),
        None => " (empty at first)".into(),
    };
    row("Project", &(short(&store.tree()) + &copy));
    let mut read = vec!["system programs".to_owned()];
    if let Some(project) = &policy.project {
        read.push(format!("history of {}", short(&project.source)));
    }
    read.extend(policy.read.iter().map(|p| short(p)));
    if policy.caches {
        let found = CACHES.iter().filter(|c| home.join(c).is_dir());
        read.extend(found.map(|c| format!("~/{c}, with its own changes")));
    }
    row("Can read", &read.join(", "));
    if !policy.write.is_empty() {
        let write: Vec<_> = policy.write.iter().map(|p| short(p)).collect();
        row("Can write", &write.join(", "));
    }
    let mut hosts: Vec<_> = policy
        .network
        .hosts
        .iter()
        .map(ToString::to_string)
        .collect();
    let open = model
        .iter()
        .filter(|h| proxy::allowed(&policy, &model, h))
        .count();
    if let (Some(client), true) = (&policy.client, open > 0) {
        let plural = if open == 1 { "" } else { "s" };
        hosts.insert(0, format!("{open} model host{plural} for {client}"));
    }
    let network = match policy.network.mode {
        Mode::Offline => "none".into(),
        Mode::Hosts if hosts.is_empty() => "no hosts yet".into(),
        Mode::Hosts => hosts.join(", "),
        Mode::Full => "internet, local network and VPN".into(),
    };
    row("Network", &network);
    for port in &policy.network.local {
        row("", &format!("port {port} on this computer"));
    }
    for port in &policy.network.publish {
        row(
            "",
            &format!("its port {port} is published at 127.0.0.1:{port}"),
        );
    }
    for (index, host) in blocked.iter().take(20).enumerate() {
        let label = if index == 0 { "Blocked" } else { "" };
        let short = host.strip_suffix(":443").unwrap_or(host);
        row(
            label,
            &format!("{short}. Allow with: agent-sandbox allow {name} {short}"),
        );
    }
    if policy.actions {
        row(
            "Desktop",
            "may ask for actions on your desktop. You approve them",
        );
    }
    if let Some(client) = &policy.client {
        let note = "separate from your own. Programs the agent runs can read it.";
        row("Sign-in", &format!("{client}, {note}"));
    }
    Ok(())
}

/// Hosts the workspace asked for since its last start and still may not reach.
fn blocked(store: &Store, policy: &Policy, model: &[Host]) -> Vec<String> {
    let log = std::fs::read_to_string(store.root.join("network.log")).unwrap_or_default();
    let hosts = log.lines().filter_map(|line| line.split_once(" blocked "));
    hosts
        .filter_map(|(_, host)| Host::parse(host).ok())
        .filter(|host| !proxy::allowed(policy, model, host))
        .map(|host| host.to_string())
        .collect()
}
