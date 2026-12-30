//! Reports what an agent is doing to the top bar.
//!
//! systemd keeps the report as the status text of the workspace's own unit.
//! See docs/design/agents/presence.md for the formats.
mod holder;
mod process;

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{env, fs, thread};

const HOST: &str = "/run/a5os/host";
const LIMIT: Duration = Duration::from_secs(2);
const USAGE: &str = "Usage: agent-state working|waiting|done [MESSAGE]
       agent-state clear
       agent-state STATE --client PID --name LABEL [MESSAGE]   outside a workspace";

#[derive(Debug, PartialEq)]
struct Report {
    /// None clears the state.
    word: Option<&'static str>,
    message: String,
}

impl Report {
    fn new(word: &str, message: &str) -> Option<Self> {
        let word = match word {
            "clear" => None,
            _ => Some(
                ["working", "waiting", "done"]
                    .into_iter()
                    .find(|w| *w == word)?,
            ),
        };
        let message = clean(message, 120);
        (word.is_some() || message.is_empty()).then_some(Self { word, message })
    }

    /// The unit's status text, such as "waiting 1798571110 Which database?".
    /// Hooks repeat a state after every step, so it keeps its first time.
    fn status(&self, previous: &str) -> String {
        let mut old = previous.split(' ');
        if let (true, Some(Ok(first))) = (old.next() == self.word, old.next().map(str::parse)) {
            return self.status_at(first);
        }
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.status_at(seconds)
    }

    fn status_at(&self, seconds: u64) -> String {
        self.word.map_or_else(String::new, |word| {
            format!("{word} {seconds} {}", self.message)
                .trim_end()
                .into()
        })
    }

    /// One request line for a holder or a supervisor outside a sandbox.
    fn request(&self) -> String {
        let line = format!("state {} {}", self.word.unwrap_or("clear"), self.message);
        format!("{}\n", line.trim_end())
    }

    fn from_request(line: &str) -> Option<Self> {
        let request = line.strip_suffix('\n')?.strip_prefix("state ")?;
        let (word, message) = request.split_once(' ').unwrap_or((request, ""));
        Self::new(word, message)
    }
}

/// One line without characters that reorder text, at most `limit` characters.
fn clean(text: &str, limit: usize) -> String {
    let text: String = text
        .chars()
        .filter(|c| {
            !matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .map(|c| if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') { ' ' } else { c })
        .collect();
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.into();
    }
    text.chars().take(limit - 1).chain(['…']).collect()
}

/// The workspace's unit in a cgroup path from /proc/PID/cgroup.
fn workspace(cgroup: &str) -> Option<&str> {
    cgroup
        .trim_end()
        .split('/')
        .find(|part| part.starts_with("a5os-agent-") && part.ends_with(".service"))
}

/// The login session's runtime directory. A workspace can have its own.
fn runtime() -> io::Result<PathBuf> {
    // SAFETY: getuid has no arguments and cannot fail.
    let login = PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() }));
    env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .into_iter()
        .chain([login])
        .find(|dir| dir.join("systemd/notify").exists())
        .ok_or_else(|| io::Error::other("No systemd user manager."))
}

fn notify(unit: &str, report: &Report) -> io::Result<()> {
    let runtime = runtime()?;
    let previous = Command::new("/usr/bin/systemctl")
        .args(["--user", "show", "--value", "--property=StatusText", unit])
        .env("XDG_RUNTIME_DIR", &runtime)
        .output()?;
    // This waits until the manager has read the message. It finds the unit from
    // the sender's cgroup, so the sender must still exist by then.
    let status = Command::new("/usr/bin/systemd-notify")
        .arg(format!(
            "--status={}",
            report.status(&String::from_utf8_lossy(&previous.stdout))
        ))
        .env("NOTIFY_SOCKET", runtime.join("systemd/notify"))
        .status()?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| io::Error::other("systemd did not take the report."))
}

fn send(socket: &Path, report: &Report) -> io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(report.request().as_bytes())?;
    let mut reply = String::new();
    BufReader::new(stream.take(256)).read_line(&mut reply)?;
    match reply.trim_end() {
        "ok" => Ok(()),
        reply => Err(io::Error::other(format!(
            "The report was refused: {}",
            clean(reply, 120)
        ))),
    }
}

struct Options {
    report: Report,
    client: Option<i32>,
    name: String,
}

fn parse(arguments: Vec<String>) -> Option<Options> {
    let (mut words, mut client, mut name) = (Vec::new(), None, String::new());
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--client" => client = Some(arguments.next()?.parse().ok()?),
            "--name" => name = arguments.next()?,
            "--" => words.extend(arguments.by_ref()),
            option if option.starts_with("--") => return None,
            _ => words.push(argument),
        }
    }
    let report = match words.as_slice() {
        [word] => Report::new(word, ""),
        [word, message] => Report::new(word, message),
        _ => None,
    }?;
    Some(Options {
        report,
        client,
        name,
    })
}

fn run(arguments: Vec<String>) -> io::Result<()> {
    // The dispatcher and the holder's unit use these two.
    if let [command, pid, start] = arguments.as_slice()
        && command == "hold"
        && let (Ok(pid), Ok(start)) = (pid.parse(), start.parse())
    {
        return holder::hold(process::Process { pid, start });
    }
    if let [command, pid] = arguments.as_slice()
        && command == "wait"
        && let Ok(pid) = pid.parse()
    {
        return match process::open(pid) {
            Ok(exit) => process::wait(&[&exit]).map(drop),
            Err(error) if error.raw_os_error() == Some(libc::ESRCH) => Ok(()),
            Err(error) => Err(error),
        };
    }
    let options =
        parse(arguments).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, USAGE))?;

    // A hook must never hold up its client.
    thread::spawn(|| {
        thread::sleep(LIMIT);
        eprintln!("agent-state: No answer within two seconds.");
        std::process::exit(1);
    });
    if Path::new(HOST).exists() {
        return send(Path::new(HOST), &options.report);
    }
    // One hook command works everywhere. A workspace needs no client.
    if let Some(unit) = workspace(&fs::read_to_string("/proc/self/cgroup")?) {
        return notify(unit, &options.report);
    }
    let client = options.client.ok_or_else(|| {
        io::Error::other("Outside an agent workspace, name the client with --client PID.")
    })?;
    holder::report(client, &options.name, &options.report)
}

fn main() -> ExitCode {
    let arguments = env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    match run(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
            eprintln!("{error}");
            ExitCode::from(2)
        }
        Err(error) => {
            eprintln!("agent-state: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports() {
        let report = Report::new("waiting", " Which\ndatabase\u{202e}?\u{7f} ").unwrap();
        assert_eq!(report.status_at(17), "waiting 17 Which database?");
        assert_eq!(report.request(), "state waiting Which database?\n");
        let report = Report::new("working", "").unwrap();
        assert_eq!(report.status_at(17), "working 17");
        assert_eq!(report.request(), "state working\n");
        let report = Report::new("clear", "").unwrap();
        assert_eq!(report.status_at(17), "");
        assert_eq!(report.request(), "state clear\n");
        let report = Report::new("working", "Tests").unwrap();
        assert_eq!(report.status("working 17 Build"), "working 17 Tests");
        for other in ["", "waiting 17", "working", "working soon", "working 17x"] {
            assert_ne!(report.status(other), "working 17 Tests", "{other}");
        }
        assert_eq!(Report::new("clear", "").unwrap().status("done 17"), "");
        assert_eq!(Report::new("clear", "text"), None);
        assert_eq!(Report::new("Working", ""), None);
        assert_eq!(Report::new("idle", ""), None);
    }

    #[test]
    fn requests() {
        for report in [
            Report::new("waiting", "Which  database?"),
            Report::new("done", ""),
            Report::new("clear", ""),
        ] {
            assert_eq!(
                Report::from_request(&report.as_ref().unwrap().request()),
                report
            );
        }
        for line in [
            "state working",
            "working\n",
            "state\n",
            "state busy\n",
            "state clear x\n",
        ] {
            assert_eq!(Report::from_request(line), None, "{line:?}");
        }
        let line = format!("state done {}\n", "x".repeat(900));
        let message = Report::from_request(&line).unwrap().message;
        assert_eq!(message.chars().count(), 120);
    }

    #[test]
    fn arguments() {
        let parse = |line: &str| super::parse(line.split('|').map(String::from).collect());
        let options = parse("waiting|--client|42|--name|Codex|Which one?").unwrap();
        assert_eq!((options.client, &*options.name), (Some(42), "Codex"));
        assert_eq!(options.report.message, "Which one?");
        assert_eq!(parse("done|--|--name").unwrap().report.message, "--name");
        for wrong in [
            "",
            "--client|42",
            "done|--client",
            "done|--client|x",
            "done|--force",
            "done|a|b",
        ] {
            assert!(parse(wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn messages_are_short_lines() {
        assert_eq!(clean("a\u{2029}b\tc", 9), "a b c");
        assert_eq!(clean(&"é".repeat(120), 120), "é".repeat(120));
        let long = clean(&"é".repeat(121), 120);
        assert_eq!(long.chars().count(), 120);
        assert!(long.ends_with("é…"));
        assert_eq!(clean("\u{200f}\n", 120), "");
    }

    #[test]
    fn workspaces() {
        let slice = "0::/user.slice/user-1000.slice/user@1000.service/a5osagents.slice";
        let unit = |rest: &str| workspace(&format!("{slice}/{rest}\n")).map(String::from);
        assert_eq!(
            unit("a5os-agent-ui.service").as_deref(),
            Some("a5os-agent-ui.service")
        );
        assert_eq!(
            unit("a5os-agent-a.service/sub").as_deref(),
            Some("a5os-agent-a.service")
        );
        assert_eq!(unit("run-u12.scope"), None);
        assert_eq!(unit("a5os-client-12.service"), None);
        assert_eq!(workspace("0::/\n"), None);
    }
}
