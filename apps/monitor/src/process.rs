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
    state: char,
    rss: u64,
}

fn stat(text: &str, uid: u32, page_size: u64) -> Option<Process> {
    // The comm field may itself contain spaces, newlines and parentheses.
    let (pid, rest) = text.split_once(" (")?;
    let (name, rest) = rest.rsplit_once(')')?;
    let mut fields = rest.split_ascii_whitespace();
    let state = fields.next()?.chars().next()?;
    let user: u64 = fields.nth(10)?.parse().ok()?; // field 14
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
        state,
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

#[derive(Default)]
pub struct Threads {
    previous: HashMap<(u32, u64), u64>,
    last: Option<std::time::Instant>,
}

impl Threads {
    pub fn sample(&mut self, process: &Target) -> io::Result<Vec<[String; 4]>> {
        self.read_tasks(&Path::new("/proc").join(process.pid.to_string()), process)
    }

    fn read_tasks(&mut self, root: &Path, process: &Target) -> io::Result<Vec<[String; 4]>> {
        let matches = || read(root, 1).is_some_and(|p| p.target == *process);
        if !matches() {
            return Err(io::ErrorKind::NotFound.into());
        }
        // SAFETY: sysconf only reads the clock tick frequency.
        let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let now = std::time::Instant::now();
        let elapsed = self
            .last
            .replace(now)
            .map(|then| now.duration_since(then).as_secs_f64() * hz as f64);
        let old = std::mem::take(&mut self.previous);
        let mut rows = Vec::new();
        for entry in fs::read_dir(root.join("task"))?.flatten() {
            let Some(thread) = read(&entry.path(), 1) else {
                continue;
            };
            let key = (thread.target.pid, thread.target.start);
            self.previous.insert(key, thread.ticks);
            let cpu = old
                .get(&key)
                .zip(elapsed)
                .filter(|(_, ticks)| *ticks > 0.)
                .map(|(last, ticks)| {
                    (100. * thread.ticks.saturating_sub(*last) as f64 / ticks).min(100.)
                });
            let state = match thread.state {
                'R' => "Running",
                'S' => "Sleeping",
                'D' => "Waiting",
                'I' => "Idle",
                'Z' => "Zombie",
                'T' | 't' => "Stopped",
                'X' | 'x' => "Exited",
                'P' => "Parked",
                _ => "Other",
            };
            let value = cpu.map_or_else(|| "—".into(), |v| format!("{v:.1}%"));
            rows.push((
                cpu.unwrap_or_default(),
                key.0,
                [
                    thread.target.owner.name,
                    key.0.to_string(),
                    state.to_string(),
                    value,
                ],
            ));
        }
        // Reject the whole snapshot if the PID was reused during enumeration.
        if !matches() {
            return Err(io::ErrorKind::NotFound.into());
        }
        rows.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        Ok(rows.into_iter().map(|(_, _, row)| row).collect())
    }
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
    history: HashMap<OwnerName, (u64, u64)>,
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Processes,
    Users,
    Details,
    History,
}

impl Mode {
    pub fn title(self) -> &'static str {
        match self {
            Self::Processes => "Processes",
            Self::Users => "Users",
            Self::Details => "Details",
            Self::History => "App History",
        }
    }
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
    pub fn suspend(&mut self) {
        self.ticks.clear();
    }

    pub fn sample(
        &mut self,
        root: &Path,
        total: Option<u64>,
        mode: Mode,
    ) -> io::Result<(Vec<Group>, usize)> {
        // SAFETY: sysconf reads a constant process setting.
        let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        if page_size <= 0 {
            return Err(io::Error::last_os_error());
        }
        let processes = fs::read_dir(root)?.flatten().filter_map(|entry| {
            entry.file_name().to_str()?.parse::<u32>().ok()?;
            read(&entry.path(), page_size as u64)
        });
        Ok(self.group(processes, total, mode))
    }

    fn group(
        &mut self,
        processes: impl Iterator<Item = Process>,
        total: Option<u64>,
        mode: Mode,
    ) -> (Vec<Group>, usize) {
        let previous = std::mem::take(&mut self.ticks);
        let mut groups = HashMap::<OwnerName, Vec<Row>>::new();
        let mut current = HashMap::<OwnerName, (u64, u64)>::new();
        let mut details = Vec::new();
        for Process {
            target, ticks, rss, ..
        } in processes
        {
            let key = (target.pid, target.start);
            self.ticks.insert(key, ticks);
            let elapsed = previous
                .get(&key)
                .map_or(0, |old| ticks.saturating_sub(*old));
            let cpu = total
                .filter(|&n| n > 0)
                .map_or(0., |n| 100. * elapsed.min(n) as f64 / n as f64);
            let owner = target.owner.clone();
            let usage = current.entry(owner.clone()).or_default();
            usage.0 += elapsed;
            usage.1 += rss;
            if mode == Mode::History {
                continue;
            }
            let id = target.pid.to_string();
            let row = Row::new(owner.clone(), Some(target), cpu, rss, id);
            match mode {
                Mode::Details => details.push(Group {
                    search: owner.name.to_lowercase(),
                    summary: row,
                    children: vec![],
                }),
                Mode::Users => {
                    let name = match row.user.as_str() {
                        "System" | "You" => row.user.clone(),
                        _ => format!("User {}", owner.uid),
                    };
                    groups
                        .entry(OwnerName {
                            uid: owner.uid,
                            name,
                        })
                        .or_default()
                        .push(row);
                }
                _ => groups.entry(owner).or_default().push(row),
            }
        }
        // Keep only in-memory observations from active process views. Cap the
        // number of distinct owner/name pairs even on long-running desktops.
        for (owner, (ticks, rss)) in current {
            if self.history.len() >= 4096 && !self.history.contains_key(&owner) {
                continue;
            }
            let record = self.history.entry(owner).or_default();
            record.0 = record.0.saturating_add(ticks);
            record.1 = record.1.max(rss);
        }
        if mode == Mode::Details {
            return (details, self.ticks.len());
        }
        if mode == Mode::History {
            // SAFETY: sysconf only reads the system's clock tick frequency.
            let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
            let history = self
                .history
                .iter()
                .map(|(owner, &(ticks, peak))| {
                    let seconds = ticks as f64 / hz;
                    let mut summary = Row::new(owner.clone(), None, seconds, peak, String::new());
                    summary.cpu_text = format!("{seconds:.2} s");
                    Group {
                        summary,
                        search: owner.name.to_lowercase(),
                        children: vec![],
                    }
                })
                .collect();
            return (history, self.history.len());
        }
        let groups = groups
            .into_iter()
            .map(|(owner, mut children)| {
                let search = owner.name.to_lowercase();
                let summary = if children.len() == 1 && mode != Mode::Users {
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
        table.group(
            [task(3, 10, 5, 6), task(4, 10, 5, 6)].into_iter(),
            None,
            Mode::Processes,
        );
        let (groups, count) = table.group(
            [task(3, 10, 5, 16), task(4, 11, 5, 30), task(5, 10, 6, 40)].into_iter(),
            Some(100),
            Mode::Processes,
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
    fn views_preserve_identity_and_history_without_counting_hidden_time() {
        let mut table = Processes::default();
        let tasks = |ticks| [task(3, 10, 5, ticks), task(4, 11, 5, ticks)].into_iter();
        let (users, _) = table.group(tasks(10), None, Mode::Users);
        assert_eq!(users[0].children.len(), 2);
        let (details, _) = table.group(tasks(20), Some(100), Mode::Details);
        assert_eq!(details.len(), 2);
        assert!(details.iter().all(|g| g.summary.target.is_some()));
        table.suspend();
        let (history, _) = table.group(tasks(500), Some(100), Mode::History);
        assert_eq!(history.len(), 1);
        assert!(history[0].summary.target.is_none());
        assert_eq!(table.history[&history[0].summary.owner], (20, 65536));
    }

    #[test]
    fn rejects_other_users_and_ambiguous_credentials() {
        assert!(!task(123, 123, 0, 0).target.allowed());
        assert!(!owned("Uid:\t5 5 0 5", 5));
        assert!(!owned("Uid:\t5 5", 5));
        assert!(owned("Name: test\nUid:\t5 5 5 5\n", 5));
    }

    #[test]
    fn thread_details_verify_parent_identity_and_track_thread_start() {
        let root = std::env::temp_dir().join(gtk::glib::uuid_string_random());
        let child = root.join("task/45");
        fs::create_dir_all(&child).unwrap();
        let write = |dir: &Path, pid, start| {
            fs::write(
                dir.join("stat"),
                format!("{pid} (sample worker) S 0 0 0 0 0 0 0 0 0 0 10 3 0 0 0 0 0 0 {start} 0 8"),
            )
            .unwrap()
        };
        write(&root, 44, 1);
        write(&child, 45, 2);
        let target = read(&root, 1).unwrap().target;
        let mut sampler = Threads::default();
        let sample = sampler.read_tasks(&root, &target).unwrap();
        assert_eq!(sample[0], ["sample worker", "45", "Sleeping", "—"]);
        assert_eq!(sampler.read_tasks(&root, &target).unwrap()[0][3], "0.0%");
        write(&child, 45, 3);
        assert_eq!(sampler.read_tasks(&root, &target).unwrap()[0][3], "—");
        write(&root, 44, 4);
        assert!(sampler.read_tasks(&root, &target).is_err());
        fs::remove_dir_all(root).unwrap();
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
