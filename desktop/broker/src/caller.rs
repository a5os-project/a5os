//! Decide who is calling. A label is only a claim. A workspace must match the
//! systemd unit that its connection belongs to.
use a5os_actions::{Caller, Client, Code, Error, PERSON, Result};
use gio::{glib, prelude::*};

const SYSTEMD: &str = "org.freedesktop.systemd1";
const TIMEOUT: i32 = 2000;

#[derive(Clone, Debug)]
pub struct Identity {
    pub client: Client,
    pub caller: Caller,
    pub invocation: Option<String>,
}

impl Identity {
    /// Whoever approved a plan in Start.
    pub fn person() -> Self {
        Self {
            client: Client::Label(PERSON.into()),
            caller: Caller::Person,
            invocation: None,
        }
    }

    /// For the list of changes. No client can call itself this, since a client
    /// always has a prefix.
    pub fn name(&self) -> String {
        match self.caller {
            Caller::Person => PERSON.into(),
            _ => self.client.to_string(),
        }
    }
}

pub async fn identify(bus: &gio::DBusConnection, sender: &str, client: Client) -> Result<Identity> {
    let Client::Workspace(name) = &client else {
        return Ok(Identity {
            client,
            caller: Caller::Program,
            invocation: None,
        });
    };
    let Some(invocation) = workspace(bus, sender, name).await else {
        return Err(Error::new(
            Code::Denied,
            "This connection does not belong to that sandboxed workspace.",
        ));
    };
    Ok(Identity {
        client,
        caller: Caller::Workspace,
        invocation: Some(invocation),
    })
}

/// A plan counts as approved only while its sender is the focused launcher.
/// Shell decides that, so an open overview or a locked screen means no.
pub async fn focused_launcher(bus: &gio::DBusConnection, sender: &str) -> Result<()> {
    let reply = bus
        .call_future(
            Some("org.gnome.Shell"),
            "/io/github/lumen/Windows",
            "io.github.lumen.Windows",
            "IsFocused",
            Some(&(sender,).to_variant()),
            Some(glib::VariantTy::new("(b)").unwrap()),
            gio::DBusCallFlags::NO_AUTO_START,
            TIMEOUT,
        )
        .await
        .map_err(|_| {
            Error::new(
                Code::Unavailable,
                "Start cannot run plans in this session. Sign out and back in after an update.",
            )
        })?;
    if reply.child_get::<bool>(0) {
        Ok(())
    } else {
        Err(Error::new(
            Code::NoApproval,
            "Only a plan approved in Start can run.",
        ))
    }
}

fn unit_name(name: &str) -> String {
    format!("a5os-agent-{name}.service")
}

async fn workspace(bus: &gio::DBusConnection, sender: &str, name: &str) -> Option<String> {
    let pid = bus
        .call_future(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            Some(&(sender,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            TIMEOUT,
        )
        .await
        .ok()?;
    let (pid,) = pid.get::<(u32,)>()?;
    let unit = manager(bus, "GetUnitByPID", &(pid,).to_variant()).await?;
    let id = property(bus, &unit, "Unit", "Id").await?;
    if id.str() != Some(unit_name(name).as_str()) {
        return None;
    }
    let start = property(bus, &unit, "Service", "ExecStart").await?;
    if !sandboxed(&start, name) {
        return None;
    }
    invocation(bus, &unit).await
}

/// The dispatcher starts every workspace as `a5os-agent server NAME KIND`,
/// followed by `--sandbox` for a sandboxed one.
fn sandboxed(start: &glib::Variant, name: &str) -> bool {
    if start.type_().as_str() != "a(sasbttttuii)" || start.n_children() != 1 {
        return false;
    }
    let words: Vec<String> = start.child_value(0).child_get(1);
    matches!(words.as_slice(), [_, server, unit, _, flag, ..]
        if server == "server" && unit == name && flag == "--sandbox")
}

/// Identifies the current run of a workspace, or `None` once it stopped.
pub async fn current_run(bus: &gio::DBusConnection, client: &str) -> Option<String> {
    let name = client.strip_prefix("workspace:")?;
    let unit = manager(bus, "GetUnit", &(unit_name(name),).to_variant()).await?;
    invocation(bus, &unit).await
}

async fn invocation(bus: &gio::DBusConnection, unit: &str) -> Option<String> {
    let id: Vec<u8> = property(bus, unit, "Unit", "InvocationID").await?.get()?;
    (id.len() == 16).then(|| id.iter().map(|byte| format!("{byte:02x}")).collect())
}

async fn manager(bus: &gio::DBusConnection, method: &str, args: &glib::Variant) -> Option<String> {
    let reply = bus
        .call_future(
            Some(SYSTEMD),
            "/org/freedesktop/systemd1",
            "org.freedesktop.systemd1.Manager",
            method,
            Some(args),
            Some(glib::VariantTy::new("(o)").unwrap()),
            gio::DBusCallFlags::NO_AUTO_START,
            TIMEOUT,
        )
        .await
        .ok()?;
    reply.child_value(0).str().map(Into::into)
}

async fn property(
    bus: &gio::DBusConnection,
    unit: &str,
    interface: &str,
    name: &str,
) -> Option<glib::Variant> {
    let reply = bus
        .call_future(
            Some(SYSTEMD),
            unit,
            "org.freedesktop.DBus.Properties",
            "Get",
            Some(&(format!("{SYSTEMD}.{interface}"), name).to_variant()),
            Some(glib::VariantTy::new("(v)").unwrap()),
            gio::DBusCallFlags::NO_AUTO_START,
            TIMEOUT,
        )
        .await
        .ok()?;
    reply.child_value(0).as_variant()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_sandboxed_command_counts() {
        let start = |words: &[&str]| {
            let words: Vec<_> = words.iter().map(|w| (*w).to_owned()).collect();
            vec![(
                "a5os-agent".to_owned(),
                words,
                false,
                0u64,
                0u64,
                0u64,
                0u64,
                0u32,
                0i32,
                0i32,
            )]
            .to_variant()
        };
        let sandbox = ["a5os-agent", "server", "ui", "desktop", "--sandbox"];
        assert!(sandboxed(&start(&sandbox), "ui"));
        assert!(!sandboxed(&start(&sandbox), "other"));
        assert!(!sandboxed(&start(&sandbox[..4]), "ui"));
        assert!(!sandboxed(
            &start(&["sh", "-c", "server ui desktop --sandbox"]),
            "ui"
        ));
        assert!(!sandboxed(
            &start(&["a5os-agent", "server", "ui", "--sandbox"]),
            "ui"
        ));
        assert!(!sandboxed(&"--sandbox".to_variant(), "ui"));
    }
}
