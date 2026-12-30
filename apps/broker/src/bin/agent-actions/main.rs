//! MCP server for the person's own desktop, over standard input and output.
//! The broker checks every call. This program holds no permission of its own.
mod relay;
mod server;

use a5os_actions::{Caller, Client, Code, Error, scope_title};
use gio::{glib, prelude::*};
use std::process::ExitCode;

const NAME: &str = "org.a5os.Actions";
const PATH: &str = "/org/a5os/Actions";
const USAGE: &str = "Usage: agent-actions [--client ID]
       agent-actions grants
       agent-actions revoke ID|--all";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let socket = std::env::var_os("A5OS_ACTIONS_SOCKET").filter(|path| !path.is_empty());
    let result = match (args.as_slice(), socket) {
        // The program at the other end knows which workspace this is.
        ([] | ["--client", _], Some(socket)) => {
            relay::run(socket.as_ref()).map_err(|error| error.to_string())
        }
        ([], None) => serve(None, Caller::Program),
        (["--client", id], None) => match Client::parse(&format!("label:{id}")) {
            Ok(client) => serve(Some(client), Caller::Program),
            Err(error) => Err(error.message),
        },
        // Started by the sandbox, outside it, in the workspace's own unit.
        (["--workspace", name], _) => match Client::parse(&format!("workspace:{name}")) {
            Ok(client) => serve(Some(client), Caller::Workspace),
            Err(error) => Err(error.message),
        },
        (["grants"] | ["revoke", _], Some(_)) => {
            Err("Permissions are managed outside the workspace.".into())
        }
        (["grants"], None) => block_on(list()),
        (["revoke", "--all"], None) => block_on(manage("RevokeAll", "")),
        (["revoke", id], None) => block_on(manage("Revoke", id)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("agent-actions: {message}");
            ExitCode::FAILURE
        }
    }
}

fn serve(client: Option<Client>, caller: Caller) -> Result<(), String> {
    glib::MainContext::default()
        .block_on(server::run(client, caller))
        .map_err(|error| error.to_string())
}

fn block_on(work: impl Future<Output = a5os_actions::Result<()>>) -> Result<(), String> {
    glib::MainContext::default()
        .block_on(work)
        .map_err(|error| error.message)
}

/// A workspace has its own session bus, where the broker does not run.
async fn connect() -> Result<gio::DBusConnection, glib::Error> {
    let bus = if std::env::var_os("AGENT_WORKSPACE").is_some() {
        let address = format!("unix:path={}/bus", glib::user_runtime_dir().display());
        gio::DBusConnection::for_address_future(
            &address,
            gio::DBusConnectionFlags::AUTHENTICATION_CLIENT
                | gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION,
            None,
        )
        .await?
    } else {
        gio::bus_get_future(gio::BusType::Session).await?
    };
    // Report the loss on the next call instead of dying in the middle of one.
    bus.set_exit_on_close(false);
    Ok(bus)
}

/// Calls the broker, which systemd starts if needed.
async fn call(
    bus: &gio::DBusConnection,
    method: &str,
    args: Option<glib::Variant>,
    timeout: i32,
) -> a5os_actions::Result<glib::Variant> {
    bus.call_future(
        Some(NAME),
        PATH,
        NAME,
        method,
        args.as_ref(),
        None,
        gio::DBusCallFlags::NONE,
        timeout,
    )
    .await
    .map_err(failure)
}

fn failure(mut error: glib::Error) -> Error {
    let code = gio::DBusError::remote_error(&error).and_then(|name| Code::from_dbus_name(&name));
    if let Some(code) = code {
        gio::DBusError::strip_remote_error(&mut error);
        return Error::new(code, error.message());
    }
    if error.matches(gio::IOErrorEnum::TimedOut) {
        return Error::new(Code::TimedOut, "The desktop did not answer in time.");
    }
    unavailable()
}

fn unavailable() -> Error {
    Error::new(
        Code::Unavailable,
        "Desktop actions are not available in this session.",
    )
}

async fn list() -> a5os_actions::Result<()> {
    let bus = connect().await.map_err(|_| unavailable())?;
    let reply = call(&bus, "ListGrants", None, 10_000).await?;
    let (rows,) = reply
        .get::<(Vec<(String, String, String, i64)>,)>()
        .ok_or_else(unavailable)?;
    if rows.is_empty() {
        println!("No agent has permission to use this desktop.");
    }
    for (id, client, scope, created) in rows {
        let date = glib::DateTime::from_unix_local(created)
            .and_then(|date| date.format("%Y-%m-%d %H:%M"))
            .unwrap_or_default();
        println!("{id}  {date}  {client}  {}", scope_title(&scope));
    }
    Ok(())
}

async fn manage(method: &str, argument: &str) -> a5os_actions::Result<()> {
    let bus = connect().await.map_err(|_| unavailable())?;
    call(&bus, method, Some((argument,).to_variant()), 10_000).await?;
    Ok(())
}
