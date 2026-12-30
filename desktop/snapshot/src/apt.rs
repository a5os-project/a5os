//! One snapshot for each run of APT, before its first change. Whatever goes wrong
//! here, the update continues. A missing security fix is worse than a missing snapshot.
use crate::store::Kind;
use crate::{Result, disk, run, running_kernel, tools};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsRawFd;

const RUN: &str = "/run/a5os-snapshot/apt";

/// What APT tells its hooks, in version 3 of that format.
#[derive(Debug, Default, PartialEq)]
struct Plan {
    off: bool,
    packages: BTreeSet<String>,
    archives: BTreeSet<String>,
}

impl Plan {
    fn parse(text: &str) -> Self {
        let mut plan = Self::default();
        let mut lines = text.lines();
        for line in lines.by_ref().take_while(|line| !line.is_empty()) {
            plan.off |= line.eq_ignore_ascii_case("A5OS::Snapshots=false");
        }
        for line in lines {
            let mut words = line.split(' ');
            plan.packages.extend(words.next().map(str::to_owned));
            plan.archives.extend(
                words
                    .next_back()
                    .filter(|file| file.starts_with('/'))
                    .map(str::to_owned),
            );
        }
        plan
    }

    fn text(&self) -> String {
        match self.packages.first() {
            Some(name) if self.packages.len() == 1 => format!("before changing {name}"),
            _ => format!("before changing {} packages", self.packages.len()),
        }
    }

    /// What the new files take, roughly. Packages unpack to about four times their size.
    fn needed(&self) -> u64 {
        let sizes = self
            .archives
            .iter()
            .filter_map(|file| fs::metadata(file).ok());
        sizes.map(|data| data.len() * 4).sum()
    }
}

pub fn before() {
    // APT waits until its text is read.
    let mut text = Vec::new();
    let _ = std::io::stdin().lock().read_to_end(&mut text);
    let plan = Plan::parse(&String::from_utf8_lossy(&text));
    if plan.off || plan.packages.is_empty() {
        return;
    }
    match snapshot(&plan) {
        Ok(None) => {}
        Ok(Some(id)) => println!(
            "A5OS took snapshot {id} of the system. To undo this change: sudo a5os-snapshot restore {id}"
        ),
        // Not on standard error, which the hook discards. See 65a5os-snapshot.
        Err(error) => {
            println!("A5OS could not take a snapshot first. {error}. The change continues.")
        }
    }
}

fn snapshot(plan: &Plan) -> Result<Option<u32>> {
    if !tools() {
        return Ok(None);
    }
    let Some(disk) = disk::running()? else {
        return Ok(None);
    };
    // Also remember a failed attempt, so that its message appears once.
    let run = this_run().unwrap_or_default();
    if !run.is_empty() && fs::read_to_string(RUN).is_ok_and(|last| last == run) {
        return Ok(None);
    }
    fs::write(RUN, run).map_err(|e| e.to_string())?;
    if interrupted()? {
        // The snapshot from before the interrupted run is the one worth keeping.
        return Err("An earlier installation is unfinished".into());
    }
    disk.create(
        Kind::Update,
        &plan.text(),
        plan.needed(),
        &running_kernel()?,
    )
    .map(Some)
}

/// APT calls dpkg, and this hook, as often as it needs to. The process above the
/// hook's shell stays the same. unattended-upgrade forks for each of its many small
/// steps, and the copies have its name, so its first process counts.
fn this_run() -> Option<String> {
    let mut found = None;
    let mut next = std::os::unix::process::parent_id();
    while next > 1 {
        let process = Process::read(next)?;
        if process.name.starts_with("unattended-upgr") {
            found = Some(process.identity(next));
        }
        if found.is_none() && !["sh", "dash", "bash"].contains(&process.name.as_str()) {
            found = Some(process.identity(next));
        }
        next = process.parent;
    }
    found
}

#[derive(Debug, PartialEq)]
struct Process {
    name: String,
    parent: u32,
    started: String,
}

impl Process {
    fn read(id: u32) -> Option<Self> {
        Self::parse(&fs::read_to_string(format!("/proc/{id}/stat")).ok()?)
    }

    fn parse(stat: &str) -> Option<Self> {
        // The name can contain spaces and parentheses.
        let (left, right) = stat.rsplit_once(") ")?;
        let fields: Vec<_> = right.split(' ').collect();
        Some(Self {
            name: left.split_once(" (")?.1.to_owned(),
            parent: fields.get(1)?.parse().ok()?,
            started: (*fields.get(19)?).to_owned(),
        })
    }

    /// Numbers are used again, but not with the same start time.
    fn identity(&self, id: u32) -> String {
        format!("{id} {}", self.started)
    }
}

/// The same question as in updates.py: did dpkg stop halfway?
fn interrupted() -> Result<bool> {
    let journal = fs::read_dir("/var/lib/dpkg/updates")
        .into_iter()
        .flatten()
        .flatten();
    let numbered =
        |name: std::ffi::OsString| name.as_encoded_bytes().iter().all(u8::is_ascii_digit);
    if journal.map(|entry| entry.file_name()).any(numbered) {
        return Ok(true);
    }
    let format = "-f=${db:Status-Status} ${db:Status-Eflag}\n";
    let states = run("dpkg-query", &["-W".as_ref(), format.as_ref()])?;
    Ok(states.lines().any(|line| {
        !line.ends_with(" ok")
            || !["installed ", "config-files ", "not-installed "]
                .iter()
                .any(|s| line.starts_with(s))
    }))
}

/// Whether something installs packages right now.
pub fn busy() -> bool {
    let Ok(file) = File::options()
        .read(true)
        .write(true)
        .open("/var/lib/dpkg/lock-frontend")
    else {
        return false;
    };
    // SAFETY: the file is open, and the structure is valid for the call.
    unsafe {
        let mut lock: libc::flock = std::mem::zeroed();
        lock.l_type = libc::F_WRLCK as libc::c_short;
        libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &raw mut lock) == 0
            && lock.l_type != libc::F_UNLCK as libc::c_short
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apt_names_each_package_several_times() {
        let text = "VERSION 3\nAPT::Architecture=amd64\nA5OS::Snapshots=\"x\"\n\n\
                    probe - - none < 1 all none /var/cache/apt/archives/probe_1_all.deb\n\
                    probe - - none < 1 all none **CONFIGURE**\n\
                    old 1 all none > - - none **REMOVE**\n";
        let mut plan = Plan::parse(text);
        assert!(!plan.off);
        assert_eq!(plan.text(), "before changing 2 packages");
        assert_eq!(plan.archives.len(), 1);
        plan.packages.remove("old");
        assert_eq!(plan.text(), "before changing probe");
        assert!(
            Plan::parse("VERSION 3\nA5OS::Snapshots=false\n\nprobe - - none < 1 all none /x.deb\n")
                .off
        );
        assert_eq!(Plan::parse(""), Plan::default());
    }

    #[test]
    fn process_names_can_contain_anything() {
        let stat = format!("77 (a) b (c) S 12 {}4242 0", "0 ".repeat(17));
        let process = Process::parse(&stat).unwrap();
        assert_eq!((process.name.as_str(), process.parent), ("a) b (c", 12));
        assert_eq!(process.identity(77), "77 4242");
        assert!(this_run().is_some());
    }
}
