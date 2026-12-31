//! One snapshot for each run of APT, before its first change. Whatever goes wrong
//! here, the update continues. A missing security fix is worse than a missing snapshot.
use crate::store::Kind;
use crate::{Result, disk, run, running_kernel, tools};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RUN: &str = "/run/a5os-snapshot-apt";
/// For everything that happens before APT may go on.
const LIMIT: Duration = Duration::from_secs(30);
/// For older snapshots to go, and again for kernels to move.
pub const PATIENCE: Duration = Duration::from_secs(10);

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
    // Without the desktop package there is no boot menu entry and nobody cleans up. The
    // configuration file of this hook stays when that package is removed.
    if !tools() || !desktop() || !disk::present() {
        return;
    }
    // Also remember a failed attempt, so that its message appears once.
    let run = this_run();
    if run.is_some() && fs::read_to_string(RUN).ok() == run {
        return;
    }
    let _ = fs::write(RUN, run.as_deref().unwrap_or_default());
    if let Err(error) = limited(&plan, run.as_ref()) {
        refused(&error);
    }
}

/// Another process does the work, because a call into a busy disk cannot be ended. APT
/// only waits for this one. Without its parent the other one must not finish later, or
/// the snapshot would show a system that is half updated. It ends with this one, and
/// this one ends it when APT is gone.
fn limited(plan: &Plan, run: Option<&String>) -> Result<()> {
    let mut work = Command::new("/proc/self/exe");
    work.args(["take", &plan.text(), &plan.needed().to_string()])
        .stdin(Stdio::null())
        .process_group(0);
    let parent = std::process::id();
    // SAFETY: only two system calls without memory arguments happen before the start.
    unsafe {
        work.pre_exec(move || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            if std::os::unix::process::parent_id() == parent {
                Ok(())
            } else {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
        })
    };
    let mut child = work.spawn().map_err(|e| e.to_string())?;
    let end = Instant::now() + LIMIT;
    while Instant::now() < end && this_run().as_ref() == run {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    if let Ok(group) = i32::try_from(child.id()) {
        // SAFETY: a system call without memory arguments. The group is the child's own.
        unsafe { libc::kill(-group, libc::SIGKILL) };
    }
    Err("The disk is too busy".into())
}

// Not on standard error, which the hook discards. See 65a5os-snapshot.
fn refused(error: &str) {
    println!("A5OS could not take a snapshot first. {error}. The change continues.");
}

pub fn take(text: &str, needed: &str) {
    match snapshot(text, needed.parse().unwrap_or_default()) {
        Ok(None) => {}
        Ok(Some(id)) => println!(
            "A5OS took snapshot {id} of the system. To undo this change: sudo a5os-snapshot restore {id}"
        ),
        Err(error) => refused(&error),
    }
}

fn snapshot(text: &str, needed: u64) -> Result<Option<u32>> {
    let Some(disk) = disk::running()? else {
        return Ok(None);
    };
    // The unfinished installation can be one that found no room in /boot.
    disk.make_room(needed, PATIENCE);
    if interrupted()? {
        // The snapshot from before the interrupted run is the one worth keeping.
        return Err("An earlier installation is unfinished".into());
    }
    disk.create(Kind::Update, text, needed, &running_kernel()?)
        .map(Some)
}

/// Whether a5os-desktop is installed.
pub fn desktop() -> bool {
    Path::new("/usr/lib/a5os/grub-snapshots").exists()
}

/// APT calls dpkg, and this hook, as often as it needs to. The process above the
/// hook's shell stays the same. unattended-upgrade forks for each of its many small
/// steps, and the copies have its name, so its first process counts.
fn this_run() -> Option<String> {
    let mut found = None;
    let mut next = std::os::unix::process::parent_id();
    while next > 1 {
        let Some(process) = Process::read(next) else {
            break;
        };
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
