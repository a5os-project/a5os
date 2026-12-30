//! Sandboxed agent workspaces. One bubblewrap per workspace, and no fallback: when
//! any part of the sandbox cannot be built, nothing starts.
mod actions;
mod browser;
mod bwrap;
mod chromium;
mod clients;
mod desktop;
mod door;
mod filter;
mod host;
mod inner;
mod keyring;
mod network;
mod once;
mod paths;
mod policy;
mod project;
mod proxy;
mod relay;
mod sandbox;
mod serve;
mod session;
mod show;
mod signals;
mod signin;
mod start;
mod tls;
mod workspace;

use std::process::ExitCode;

pub type Res<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

const USAGE: &str = "\
agent-start|desktop NAME --sandbox [--detach] [--client ID] [--network offline|hosts|full]
    [--allow-host HOST[:PORT]] [--read DIR] [--write DIR] [--actions]
    [--publish PORT] [--allow-local PORT] [--no-caches]
agent-sandbox show NAME [--json]
agent-sandbox allow|deny NAME HOST[:PORT]|packages
agent-sandbox grant NAME --read|--write DIR
agent-sandbox login [--status] CLIENT
agent-sandbox logout CLIENT
agent-sandbox once CLIENT --schema FILE [--instructions FILE]
agent-sandbox put NAME FILE
agent-sandbox export NAME [--files DIR]
agent-sandbox remove NAME";

/// Text from inside, made safe for a terminal, a log or the top bar. Control and
/// direction characters could rewrite what surrounds it.
pub fn clean(text: &str, limit: usize) -> String {
    let hidden = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{61c}');
    let shown = text.trim().chars().filter(|c| !hidden(*c));
    shown
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(limit)
        .collect()
}

fn main() -> ExitCode {
    // Nothing the caller left open may reach the sandbox.
    // SAFETY: this only marks descriptors, and the program has not opened any.
    unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3,
            u32::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Everything that this program starts handles data from a workspace: the sandbox itself,
    // the browser, the viewer and the helpers beside them. They all inherit this. The first
    // and the last of these also check it.
    let _ = filter::no_crash_handler();
    match run(&args) {
        Ok(code) => ExitCode::from(code as u8),
        Err(error) => {
            eprintln!("agent-sandbox: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Res<i32> {
    let words: Vec<_> = args.iter().map(String::as_str).collect();
    let inside = std::path::Path::new("/run/a5os/policy.json").exists();
    match words[..] {
        ["inner", setup] => inner::main(setup)?,
        ["chromium", ..] if inside => chromium::main(&args[1..])?,
        ["pack"] if inside => project::pack()?,
        _ if inside => return Err("Not available inside a sandboxed workspace.".into()),
        _ if rustix::process::geteuid().is_root() => {
            return Err("Run this as your normal account.".into());
        }
        [kind @ ("start" | "desktop"), ..] => start::main(kind, &args[1..])?,
        ["serve", name, kind @ ("start" | "desktop")] => serve::main(name, kind)?,
        ["sweep", name] => sweep(name)?,
        ["enter", name] => {
            signals::block();
            let shell = ["/bin/bash", "--noprofile", "--norc", "-i"];
            let door = workspace::Runtime::path(name)?.door();
            return door::terminal(&door, shell.map(Into::into).into());
        }
        ["screen", name] => desktop::screen(name, &["info"])?,
        ["screen", name, ..] => desktop::screen(name, &words[2..])?,
        ["view", name] => desktop::view(name, false)?,
        ["view", name, "--control"] => desktop::view(name, true)?,
        ["show", name] => show::main(name, false)?,
        ["show", name, "--json"] => show::main(name, true)?,
        ["allow", name, host] => start::change_host(name, host, true)?,
        ["deny", name, host] => start::change_host(name, host, false)?,
        ["login", "--status", client] => signin::status(client)?,
        ["login", client] => signin::login(client)?,
        ["logout", client] => signin::logout(client)?,
        ["once", client, "--schema", schema] => once::main(client, schema, None)?,
        ["once", client, "--schema", schema, "--instructions", text] => {
            once::main(client, schema, Some(text))?;
        }
        ["grant", name, "--read", dir] => start::grant(name, dir, paths::Access::Read)?,
        ["grant", name, "--write", dir] => start::grant(name, dir, paths::Access::Write)?,
        ["put", name, file] => project::put(name, file.as_ref())?,
        ["export", name] => project::export(name)?,
        ["export", name, "--files", dir] => project::export_files(name, dir.as_ref())?,
        ["remove", name] => project::remove(name)?,
        [] | ["help" | "-h" | "--help"] => println!("{USAGE}"),
        _ => return Err(format!("Unknown command.\n{USAGE}").into()),
    }
    Ok(0)
}

/// systemd calls this after a workspace's unit, however it ended.
fn sweep(name: &str) -> Res<()> {
    workspace::Runtime::path(name)?.remove();
    let store = policy::Store::new(&workspace::home()?, name)?;
    // While another command uses the workspace, its next start does this.
    if let Ok(_lock) = store.lock() {
        signin::clear(&store);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn text_from_inside_cannot_control_a_terminal() {
        let text = "ok\u{1b}]52;c;AAAA\u{7}\nSTOPPING=1\u{202e}\u{9b}31m";
        assert_eq!(super::clean(text, 100), "ok ]52;c;AAAA  STOPPING=1 31m");
        assert_eq!(super::clean(&"é".repeat(9), 3), "ééé");
    }
}
