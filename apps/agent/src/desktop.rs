//! The private desktop. Its dispatcher does all X11 work and owns the unit.
use crate::wake::Wake;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

pub const HELD: &str = "A person is controlling this desktop. Wait and try again.";

/// One window as the X server sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub id: u32,
    pub pid: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub title: String,
}

impl Place {
    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.splitn(7, ' ');
        let mut number = || parts.next()?.parse::<i64>().ok();
        let mut next = [0; 6];
        for value in &mut next {
            *value = number()?;
        }
        let [id, pid, x, y, width, height] = next;
        Some(Self {
            id: id.try_into().ok()?,
            pid: pid.try_into().ok()?,
            x: x.try_into().ok()?,
            y: y.try_into().ok()?,
            width: width.try_into().ok()?,
            height: height.try_into().ok()?,
            title: parts.next().unwrap_or_default().into(),
        })
    }
}

pub struct Desktop {
    dispatcher: PathBuf,
    pub name: String,
    started: bool,
}

/// Reports window list changes until it is dropped.
pub struct Watching(Child);

impl Drop for Watching {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Desktop {
    pub fn new(dispatcher: PathBuf, name: String) -> Self {
        Self {
            dispatcher,
            name,
            started: false,
        }
    }

    /// The unit that owns the desktop. A sandbox has one desktop and one bus,
    /// and no view of the unit it runs in.
    pub fn unit(&self) -> Option<String> {
        let sandboxed = Path::new("/run/a5os/policy.json").exists();
        (!sandboxed).then(|| format!("a5os-agent-{}.service", self.name))
    }

    fn command(&self, action: &str) -> Command {
        let mut command = Command::new(&self.dispatcher);
        command.args([action, &self.name]).stdin(Stdio::null());
        command
    }

    /// A stopped desktop is not replaced, because its apps would be gone.
    pub fn start(&mut self) -> Result<(), String> {
        if !self.started {
            run(self.command("temporary").arg("--detach"))?;
            self.started = true;
        }
        Ok(())
    }

    pub fn screen(&self, action: &str, args: &[&str]) -> Result<Vec<u8>, String> {
        run(self.command("screen").arg(action).args(args)).map_err(|error| self.explain(error))
    }

    fn explain(&self, error: String) -> String {
        if error.contains("No private desktop for") || error.contains("Screen no longer available")
        {
            return format!(
                "The private desktop {} was stopped. Reconnect this MCP server to get a new one.",
                self.name
            );
        }
        if error.contains("Use info, windows, screenshot") {
            return "Update a5os-desktop to use this tool.".into();
        }
        error
    }

    /// Windows from bottom to top.
    pub fn places(&self) -> Result<Vec<Place>, String> {
        let list = self.screen("places", &[])?;
        Ok(String::from_utf8_lossy(&list)
            .lines()
            .filter_map(Place::parse)
            .collect())
    }

    /// The private session bus and the control lock.
    pub fn bus(&self) -> Result<(String, PathBuf), String> {
        let reply = String::from_utf8_lossy(&self.screen("bus", &[])?).into_owned();
        let mut lines = reply.lines();
        match (lines.next(), lines.next()) {
            (Some(address), Some(lock)) => Ok((address.into(), lock.into())),
            _ => Err("The private desktop has no session bus.".into()),
        }
    }

    pub fn watch(&self, wake: Arc<Wake>) -> Result<Watching, String> {
        let mut child = self
            .command("screen")
            .arg("watch")
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|error| error.to_string())?;
        let output = child.stdout.take().expect("piped");
        std::thread::spawn(move || {
            for _ in BufReader::new(output).lines().map_while(Result::ok) {
                wake.event(None);
            }
        });
        Ok(Watching(child))
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if self.started {
            let _ = self.command("stop").output();
        }
    }
}

/// Input holds the lock shared. A person who takes control holds it alone.
/// Workspaces from before the lock have no such file.
pub fn hold(lock: &Path) -> Result<Option<File>, String> {
    let Ok(file) = File::open(lock) else {
        return Ok(None);
    };
    match file.try_lock_shared() {
        Ok(()) => Ok(Some(file)),
        Err(_) => Err(HELD.into()),
    }
}

pub fn run(command: &mut Command) -> Result<Vec<u8>, String> {
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_lines_keep_titles_with_spaces() {
        let place = Place::parse("4194309 812 710 -4 500 400 Notes  1 2 - Editor").unwrap();
        assert_eq!(
            (place.id, place.pid, place.x, place.y),
            (4194309, 812, 710, -4)
        );
        assert_eq!((place.width, place.height), (500, 400));
        assert_eq!(place.title, "Notes  1 2 - Editor");
        assert_eq!(Place::parse("1 2 3 4 5 6").unwrap().title, "");
        assert!(Place::parse("1 2 3").is_none());
    }

    #[test]
    fn a_person_in_control_blocks_input() {
        let path = std::env::temp_dir().join(format!("a5os-agent-lock-{}", std::process::id()));
        assert!(hold(&path).unwrap().is_none());
        let person = File::create(&path).unwrap();
        let (one, two) = (hold(&path).unwrap(), hold(&path).unwrap());
        assert!(one.is_some() && two.is_some() && person.try_lock().is_err());
        drop((one, two));
        person.lock().unwrap();
        assert_eq!(hold(&path).unwrap_err(), HELD);
        std::fs::remove_file(path).unwrap();
    }
}
