use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::fs::MetadataExt,
    },
    path::Path,
};

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct OwnerName {
    pub uid: u32,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Target {
    pub owner: OwnerName,
    pub pid: u32,
    start: u64,
}

impl Target {
    pub fn allowed(&self) -> bool {
        // SAFETY: getuid takes no arguments and cannot fail.
        let uid = unsafe { libc::getuid() };
        uid != 0 && uid == self.owner.uid && self.pid > 1 && self.pid != std::process::id()
    }
}

struct Process {
    target: Target,
    ticks: u64,
    rss: u64,
}

fn stat(text: &str, uid: u32, page_size: u64) -> Option<Process> {
    // The comm field may itself contain spaces, newlines and parentheses.
    let (pid, rest) = text.split_once(" (")?;
    let (name, rest) = rest.rsplit_once(')')?;
    let mut fields = rest.split_ascii_whitespace();
    let user: u64 = fields.nth(11)?.parse().ok()?; // field 14
    let system = fields.next()?.parse().ok()?;
    let start = fields.nth(6)?.parse().ok()?; // field 22
    let pages: u64 = fields.nth(1)?.parse().ok()?;
    Some(Process {
        target: Target {
            owner: OwnerName {
                uid,
                name: name.replace(char::is_control, " "),
            },
            pid: pid.parse().ok()?,
            start,
        },
        ticks: user.checked_add(system)?,
        rss: pages.checked_mul(page_size)?,
    })
}

fn read(path: &Path, page_size: u64) -> Option<Process> {
    let mut file = File::open(path.join("stat")).ok()?;
    let uid = file.metadata().ok()?.uid();
    let mut bytes = Vec::with_capacity(512);
    file.read_to_end(&mut bytes).ok()?;
    stat(&String::from_utf8_lossy(&bytes), uid, page_size)
}

fn owned(status: &str, uid: u32) -> bool {
    status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:"))
        .is_some_and(|ids| {
            let mut ids = ids.split_ascii_whitespace();
            (0..4).all(|_| ids.next().and_then(|s| s.parse().ok()) == Some(uid))
        })
}

/// Pin the task before re-reading its identity. Never fall back to kill(pid).
pub fn end(target: &Target) -> io::Result<()> {
    if !target.allowed() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // SAFETY: pidfd_open takes a PID and zero flags, returning a fresh fd or -1.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, target.pid, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the successful syscall transfers ownership of this fd to us.
    let fd = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    let path = Path::new("/proc").join(target.pid.to_string());
    if !read(&path, 1).is_some_and(|p| p.target == *target)
        || !owned(&fs::read_to_string(path.join("status"))?, target.owner.uid)
    {
        return Err(io::Error::other(
            "The process exited or its identity changed.",
        ));
    }
    // SAFETY: fd stays open for this call. Null siginfo requests a normal SIGTERM.
    let result = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            libc::SIGTERM,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[derive(Default)]
pub struct Processes {
    ticks: HashMap<(u32, u64), u64>,
}

#[derive(Clone)]
pub struct Row {
    pub owner: OwnerName,
    pub target: Option<Target>,
    pub cpu: f64,
    pub rss: u64,
    pub cpu_text: String,
    pub memory: String,
    pub id: String,
    pub user: String,
}

pub struct Group {
    pub summary: Row,
    pub children: Vec<Row>,
    pub search: String,
}

impl Row {
    fn new(owner: OwnerName, target: Option<Target>, cpu: f64, rss: u64, id: String) -> Self {
        // SAFETY: getuid takes no arguments.
        let user = match owner.uid {
            0 => "System".into(),
            uid if uid == unsafe { libc::getuid() } => "You".into(),
            uid => uid.to_string(),
        };
        Self {
            owner,
            target,
            cpu,
            rss,
            user,
            id,
            cpu_text: format!("{cpu:.1}%"),
            memory: crate::metrics::bytes(rss as f64),
        }
    }
}

impl Processes {
    pub fn sample(&mut self, root: &Path, total: Option<u64>) -> io::Result<(Vec<Group>, usize)> {
        // SAFETY: sysconf reads a constant process setting.
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if page_size <= 0 {
            return Err(io::Error::last_os_error());
        }
        let processes = fs::read_dir(root)?.flatten().filter_map(|entry| {
            entry.file_name().to_str()?.parse::<u32>().ok()?;
            read(&entry.path(), page_size as u64)
        });
        Ok(self.group(processes, total))
    }

    fn group(
        &mut self,
        processes: impl Iterator<Item = Process>,
        total: Option<u64>,
    ) -> (Vec<Group>, usize) {
        let previous = std::mem::take(&mut self.ticks);
        let mut groups = HashMap::<OwnerName, Vec<Row>>::new();
        for Process { target, ticks, rss } in processes {
            let key = (target.pid, target.start);
            self.ticks.insert(key, ticks);
            let cpu = previous
                .get(&key)
                .zip(total.filter(|&n| n > 0))
                .map_or(0., |(&old, n)| {
                    100. * ticks.saturating_sub(old).min(n) as f64 / n as f64
                });
            let id = target.pid.to_string();
            let owner = target.owner.clone();
            groups.entry(owner.clone()).or_default().push(Row::new(
                owner,
                Some(target),
                cpu,
                rss,
                id,
            ));
        }
        let groups = groups
            .into_iter()
            .map(|(owner, mut children)| {
                let search = owner.name.to_lowercase();
                let summary = if children.len() == 1 {
                    children.pop().unwrap()
                } else {
                    children.sort_by_key(|r| r.target.as_ref().unwrap().pid);
                    Row::new(
                        owner,
                        None,
                        children.iter().map(|r| r.cpu).sum(),
                        children.iter().map(|r| r.rss).sum(),
                        format!("× {}", children.len()),
                    )
                };
                Group {
                    summary,
                    children,
                    search,
                }
            })
            .collect();
        (groups, self.ticks.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::process::ExitStatusExt, process::Command};

    fn task(pid: u32, start: u64, uid: u32, ticks: u64) -> Process {
        let data = format!("{pid} (a ) b) S 0 0 0 0 0 0 0 0 0 0 {ticks} 3 0 0 0 0 0 0 {start} 0 8");
        stat(&data, uid, 4096).unwrap()
    }

    #[test]
    fn grouping_keeps_users_and_reused_pids_separate() {
        let mut table = Processes::default();
        table.group([task(3, 10, 5, 6), task(4, 10, 5, 6)].into_iter(), None);
        let (groups, count) = table.group(
            [task(3, 10, 5, 16), task(4, 11, 5, 30), task(5, 10, 6, 40)].into_iter(),
            Some(100),
        );
        assert_eq!((groups.len(), count), (2, 3));
        let g = groups.iter().find(|g| g.summary.owner.uid == 5).unwrap();
        assert_eq!(g.search, "a ) b");
        assert_eq!(g.summary.cpu, 10.);
        assert_eq!(g.summary.rss, 65536);
        assert!(g.summary.target.is_none());
        assert_eq!(g.children[1].cpu, 0.);
        assert!(stat("not a process", 0, 0).is_none());
    }

    #[test]
    fn rejects_other_users_and_ambiguous_credentials() {
        assert!(!task(123, 123, 0, 0).target.allowed());
        assert!(!owned("Uid:\t5 5 0 5", 5));
        assert!(!owned("Uid:\t5 5", 5));
        assert!(owned("Name: test\nUid:\t5 5 5 5\n", 5));
    }

    #[test]
    fn only_a_matching_test_child_receives_term() {
        // SAFETY: getuid takes no arguments.
        if unsafe { libc::getuid() } == 0 {
            return;
        }
        let mut child = Command::new("/usr/bin/sleep").arg("5").spawn().unwrap();
        let path = Path::new("/proc").join(child.id().to_string());
        let target = read(&path, 1).unwrap().target;
        let mut stale = target.clone();
        stale.start += 1;
        assert!(end(&stale).is_err());
        assert!(child.try_wait().unwrap().is_none());
        end(&target).unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
        assert!(end(&target).is_err());
    }
}
