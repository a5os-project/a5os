//! Builds one sandbox from a policy, for a workspace or for a single command.
use crate::bwrap::HELPER;
use crate::clients;
use crate::desktop::DISPLAY;
use crate::inner::Setup;
use crate::policy::{Mode, Policy, Store, private_dirs, write_private};
use crate::proxy::Proxy;
use crate::sandbox::Sandbox;
use crate::workspace::{Runtime, spec};
use crate::{Res, network, signin};
use a5os_clients::Credential;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
pub enum Purpose {
    /// With the person's grants and the client's sign-in, and a screen for a desktop.
    Workspace { desktop: bool },
    /// One request with the client's sign-in.
    Single,
    /// The client signs in, so it has no credential yet.
    Login,
    /// Only the agent's own files, without a network or a client.
    Files,
}

pub struct Session {
    pub sandbox: Sandbox,
    pub proxy: Option<Arc<Proxy>>,
    /// The client's real program, without the options for interactive use.
    pub program: Option<PathBuf>,
    /// Removed after everything above has ended, because fields are dropped in order.
    _signin: Option<signin::Copy>,
}

pub fn open(store: &Store, policy: &Policy, runtime: &Runtime, purpose: Purpose) -> Res<Session> {
    let shared = runtime.shared();
    write_private(
        &shared.join("policy.json"),
        &serde_json::to_vec_pretty(policy)?,
    )?;
    let workspace = matches!(purpose, Purpose::Workspace { .. });
    let mut spec = spec(store, policy, runtime, workspace)?;
    let mut setup = Setup {
        services: workspace,
        desktop: purpose == Purpose::Workspace { desktop: true },
        ..Setup::default()
    };
    if setup.desktop {
        spec.env.extend(desktop_environment());
    }
    if workspace && policy.actions {
        let socket = clients::shared("actions");
        spec.env.push(("A5OS_ACTIONS_SOCKET".into(), socket.into()));
    }
    let (mut proxy, mut program, mut signin) = (None, None, None);
    private_dirs().create(shared.join("bin"))?;
    if workspace {
        let script = format!("#!/bin/sh\nexec {HELPER} chromium \"$@\"\n");
        script_file(&shared.join("bin/chromium"), &script)?;
    }
    if let (Some(id), true) = (&policy.client, purpose != Purpose::Files) {
        let selected = clients::find(id)?;
        let (path, mounts) = selected.locate()?;
        spec.mounts.extend(mounts);
        let (name, script) = selected.wrapper(&path)?;
        script_file(&shared.join(name), &script)?;
        for (name, value) in &selected.client.launch_env {
            spec.env.push((name.clone(), value.into()));
        }
        if workspace || purpose == Purpose::Single {
            match &selected.access.credential {
                Credential::Token { env, .. } => {
                    if let Some(token) = crate::keyring::read(id)? {
                        spec.env.push((env.clone(), token.into()));
                    }
                }
                Credential::File { path, .. } => {
                    let at = selected.credential_path(path)?;
                    signin = signin::Copy::place(store, id, path, &at)?;
                }
            }
        }
        program = Some(path);
    }
    if purpose != Purpose::Files {
        setup.internet = policy.network.mode == Mode::Full;
    }
    if workspace {
        for port in &policy.network.local {
            network::allow_local(*port, &shared)?;
        }
        setup.local.clone_from(&policy.network.local);
    }
    if policy.network.mode == Mode::Hosts && purpose != Purpose::Files {
        let created = Proxy::new(store, clients::model_hosts(policy)?)?;
        created.listen(UnixListener::bind(shared.join("proxy"))?);
        setup.proxy = true;
        proxy = Some(created);
    }
    let sandbox = Sandbox::start(&spec, setup, &runtime.door())?;
    Ok(Session {
        sandbox,
        proxy,
        program,
        _signin: signin,
    })
}

fn script_file(path: &Path, text: &str) -> Res<()> {
    write_private(path, text.as_bytes())?;
    Ok(fs::set_permissions(
        path,
        fs::Permissions::from_mode(0o500),
    )?)
}

fn desktop_environment() -> Vec<(String, OsString)> {
    let mut list = vec![
        ("DISPLAY", DISPLAY),
        ("XDG_SESSION_TYPE", "x11"),
        ("GDK_BACKEND", "x11"),
        ("QT_QPA_PLATFORM", "xcb"),
        // Without these two, apps never register for accessibility.
        ("ATSPI_DBUS_IMPLEMENTATION", "dbus-daemon"),
        ("ACCESSIBILITY_ENABLED", "1"),
    ];
    // There is no GPU inside, and NVIDIA's library crashes Xvfb without one.
    let mesa = "/usr/share/glvnd/egl_vendor.d/50_mesa.json";
    if Path::new(mesa).exists() {
        list.push(("__EGL_VENDOR_LIBRARY_FILENAMES", mesa));
    }
    list.into_iter()
        .map(|(name, value)| (name.into(), value.into()))
        .collect()
}
