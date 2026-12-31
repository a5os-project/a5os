//! The snapshots, and how many of them to keep.
use crate::disk::{self, Disk, btrfs};
use crate::{Result, now, restore, run, write};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The last few cover a mistake noticed at once. The first one of a day shows the
/// system before that day's changes, however many followed. Together at most seven.
const RECENT: usize = 3;
const DAYS: usize = 4;
/// Going back further would undo a month of security fixes.
const AGE: u64 = 30 * 86400;
pub const GIB: u64 = 1 << 30;
const ADVICE: &str = "To see what can go: sudo a5os-snapshot list";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Taken before APT changed something.
    Update,
    /// Made by a person.
    Made,
    /// The system that was left when someone went back. It can hold the only copy of
    /// files in /srv or /root, so only a person deletes it.
    Left,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub kind: Kind,
    pub keep: bool,
    pub time: u64,
    /// Local time in words. The initramfs does not know the time zone.
    pub date: String,
    pub text: String,
    pub kernel: String,
    pub arguments: String,
    /// The UUID of a separate /boot.
    pub boot: Option<String>,
    /// Subvolumes inside it that are not part of the running system, with a tab between.
    pub holds: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub id: u32,
    pub info: Info,
}

impl Info {
    fn text(&self) -> String {
        let kind = match self.kind {
            Kind::Update => "update",
            Kind::Made => "made",
            Kind::Left => "left",
        };
        let line = |text: &str| text.replace(['\n', '\r'], " ");
        format!(
            "kind={kind}\nkeep={}\ntime={}\ndate={}\ntext={}\nkernel={}\narguments={}\nboot={}\nholds={}\n",
            self.keep,
            self.time,
            self.date,
            line(&self.text),
            self.kernel,
            self.arguments,
            self.boot.as_deref().unwrap_or_default(),
            line(&self.holds)
        )
    }

    fn parse(text: &str) -> Option<Self> {
        let fields: HashMap<_, _> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let get = |name| fields.get(name).map(|value| (*value).to_owned());
        Some(Self {
            kind: match *fields.get("kind")? {
                "update" => Kind::Update,
                "made" => Kind::Made,
                "left" => Kind::Left,
                _ => return None,
            },
            keep: *fields.get("keep")? == "true",
            time: fields.get("time")?.parse().ok()?,
            date: get("date")?,
            text: get("text")?,
            kernel: get("kernel")?,
            arguments: get("arguments")?,
            boot: get("boot").filter(|uuid| !uuid.is_empty()),
            holds: get("holds").unwrap_or_default(),
        })
    }

    pub fn save(&self, disk: &Disk, id: u32) -> Result<()> {
        write(&disk.folder(id).join("info"), self.text().as_bytes())
    }

    pub fn automatic(&self) -> bool {
        self.kind == Kind::Update && !self.keep
    }
}

/// Those that may go without asking, from a list with the newest first. The newest one
/// always stays, and so do those that a person made, kept or left.
fn expendable(snapshots: &[Snapshot]) -> Vec<&Snapshot> {
    snapshots
        .iter()
        .filter(|s| s.info.automatic())
        .skip(1)
        .collect()
}

/// The snapshots that number and age no longer allow. A computer's clock can be wrong by
/// years, so age takes at most one of them at a time, the oldest. The daily check asks
/// for age only when the clock is known to be right. Otherwise `now` is 0.
fn expired(snapshots: &[Snapshot], now: u64) -> Vec<u32> {
    let mut first_of_day: Vec<(&str, u32)> = Vec::new();
    for Snapshot { id, info } in snapshots.iter().filter(|s| s.info.automatic()) {
        let day = info.date.split(',').next().unwrap_or_default();
        match first_of_day.last_mut() {
            Some(last) if last.0 == day => last.1 = *id,
            _ => first_of_day.push((day, *id)),
        }
    }
    let recent = snapshots
        .iter()
        .filter(|s| s.info.automatic())
        .take(RECENT)
        .map(|s| s.id);
    let wanted: HashSet<u32> = recent
        .chain(first_of_day.iter().take(DAYS).map(|day| day.1))
        .collect();
    let mut gone: Vec<u32> = expendable(snapshots)
        .into_iter()
        .map(|s| s.id)
        .filter(|id| !wanted.contains(id))
        .collect();
    let old = |s: &&Snapshot| now.saturating_sub(s.info.time) > AGE && !gone.contains(&s.id);
    if let Some(oldest) = expendable(snapshots).into_iter().rfind(old) {
        gone.push(oldest.id);
    }
    gone
}

/// Btrfs gets slow and can stop working when it is nearly full. Leave a tenth of the
/// disk, and between 3 and 20 GiB, before old snapshots have to go.
fn reserve(total: u64) -> u64 {
    (total / 10).clamp(3 * GIB, 20 * GIB)
}

impl Disk {
    pub fn folder(&self, id: u32) -> PathBuf {
        self.snapshots().join(id.to_string())
    }

    fn ids(&self) -> Vec<u32> {
        let entries = fs::read_dir(self.snapshots())
            .into_iter()
            .flatten()
            .flatten();
        let mut ids: Vec<u32> = entries
            .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
            .collect();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids
    }

    /// A number is never used twice. What someone wrote down or still sees in a terminal
    /// must not lead to another snapshot.
    pub fn new_id(&self) -> Result<u32> {
        let file = self.snapshots().join("last");
        let last = fs::read_to_string(&file)
            .ok()
            .and_then(|text| text.trim().parse().ok());
        let id = self.ids().first().copied().max(last).unwrap_or(0) + 1;
        write(&file, format!("{id}\n").as_bytes())?;
        Ok(id)
    }

    pub fn snapshot(&self, id: u32) -> Option<Snapshot> {
        let folder = self.folder(id);
        let info = Info::parse(&fs::read_to_string(folder.join("info")).ok()?)?;
        folder
            .join("root")
            .is_dir()
            .then_some(Snapshot { id, info })
    }

    /// Complete snapshots, the newest first.
    pub fn list(&self) -> Vec<Snapshot> {
        self.ids()
            .into_iter()
            .filter_map(|id| self.snapshot(id))
            .collect()
    }

    /// `needed` is what the coming update writes. Without the snapshot, the files
    /// that it replaces would make room for that. With it, they stay.
    pub fn create(&self, kind: Kind, text: &str, needed: u64, running: &str) -> Result<u32> {
        let (_, free) = disk::space(self.top())?;
        if free < needed + 2 * GIB {
            return Err(format!(
                "Only {} GB of the disk are free. This needs {} GB. {ADVICE}",
                free / GIB,
                (needed + 3 * GIB) / GIB
            ));
        }
        self.check_boot_space()?;
        let id = self.new_id()?;
        if let Err(error) = self.fill(id, kind, text, running) {
            self.sweep();
            return Err(error);
        }
        // Their number is known without a clock. Age waits for the daily check.
        let _ = self.remove(&expired(&self.list(), 0));
        Ok(id)
    }

    fn fill(&self, id: u32, kind: Kind, text: &str, running: &str) -> Result<()> {
        let (kernel, arguments) = self.kernel(Some(running))?;
        let folder = self.folder(id);
        fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let root = folder.join("root");
        let words = ["subvolume", "snapshot"].map(OsStr::new);
        btrfs(&[
            words[0],
            words[1],
            self.system().as_os_str(),
            root.as_os_str(),
        ])?;
        // The packages about to be installed can take gigabytes. APT fetches them again.
        for entry in fs::read_dir(root.join("var/cache/apt/archives"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.path().extension().is_some_and(|end| end == "deb") {
                let _ = fs::remove_file(entry.path());
            }
        }
        set_fixed(&root, true)?;
        self.save_boot(id)?;
        let time = now();
        let info = Info {
            kind,
            keep: false,
            time,
            date: crate::clock::words(time),
            text: text.to_owned(),
            kernel,
            arguments,
            boot: self.boot.as_ref().map(|boot| boot.uuid.clone()),
            holds: String::new(),
        };
        // Only a snapshot with this file counts, so it comes last.
        self.flush()?;
        info.save(self, id)?;
        self.write_menu(&self.list())?;
        self.flush()
    }

    /// The daily check, which has time. It also continues what the hook of APT left.
    pub fn prune(&self, now: u64) -> Result<()> {
        self.sweep();
        let result = self.remove(&expired(&self.list(), now));
        self.make_room(0, Duration::from_secs(600));
        result
    }

    /// How much more of the disk should be free.
    pub fn missing(&self, needed: u64) -> u64 {
        disk::space(self.top()).map_or(0, |(total, free)| {
            (reserve(total) + needed).saturating_sub(free)
        })
    }

    /// Remove the oldest ones until there is room, each at most once. Btrfs frees the
    /// space in the background, so wait a moment before the next one goes. Whatever goes
    /// wrong here, a new one can still be taken.
    pub fn make_room(&self, needed: u64, patience: Duration) {
        let end = Instant::now() + patience;
        let mut tried = HashSet::new();
        while (self.missing(needed) > 0 || self.check_boot_space().is_err()) && Instant::now() < end
        {
            let list = self.list();
            let Some(oldest) = expendable(&list)
                .into_iter()
                .rfind(|s| !tried.contains(&s.id))
            else {
                break;
            };
            tried.insert(oldest.id);
            if let Err(error) = self.remove(&[oldest.id]) {
                eprintln!("{error}.");
                continue;
            }
            let _ = self.flush();
            // This ends as soon as Btrfs has cleaned up.
            let limit = (patience / 5).as_secs().min(60).to_string();
            let words = [&limit, "btrfs", "subvolume", "sync"].map(OsStr::new);
            let _ = self.unlocked(|| {
                run(
                    "timeout",
                    &[
                        words[0],
                        words[1],
                        words[2],
                        words[3],
                        self.top().as_os_str(),
                    ],
                )
            });
        }
        self.move_kernels(&|| self.check_boot_space().is_ok(), None, patience);
    }

    /// A separate /boot has 2 GB. Leave room for the next kernel and its initramfs,
    /// and for rebuilding another one. A failure there would stop the update.
    pub fn check_boot_space(&self) -> Result<()> {
        if self.boot.is_none() {
            return Ok(());
        }
        let boot = self.boot_path();
        let entries = fs::read_dir(&boot).map_err(|e| e.to_string())?;
        let sizes = entries.flatten().filter_map(|entry| entry.metadata().ok());
        let largest = sizes
            .filter(fs::Metadata::is_file)
            .map(|data| data.len())
            .max();
        let (_, free) = disk::space(&boot)?;
        if free < largest.unwrap_or_default() * 5 / 2 {
            return Err(format!(
                "There is no room for older kernels in /boot. {ADVICE}"
            ));
        }
        Ok(())
    }

    /// Remove snapshots, but not what is inside them and nowhere else. A failure concerns
    /// that one only, which then stays in the list.
    pub fn remove(&self, ids: &[u32]) -> Result<()> {
        self.remove_with(ids, false)
    }

    /// `everything` includes subvolumes inside. Only a person can decide that.
    pub fn remove_with(&self, ids: &[u32], everything: bool) -> Result<()> {
        let journal = restore::journal(self);
        let mut problems = Vec::new();
        let mut leaving = Vec::new();
        for id in ids {
            if journal
                .as_ref()
                .is_some_and(|journal| [journal.id, journal.new].contains(id))
            {
                problems.push(format!(
                    "Snapshot {id} is needed to finish going back. Restart the computer first"
                ));
                continue;
            }
            // A plan without its snapshot would leave the computer in the boot menu.
            if self.planned() == Some(*id)
                && let Err(error) = restore::cancel(self)
            {
                problems.push(error);
                continue;
            }
            // Out of the menu first, so that it does not offer one that is partly there.
            let (info, going) = self.names(*id, everything);
            match fs::rename(&info, &going) {
                Ok(()) => leaving.push(*id),
                Err(error) if info.exists() => {
                    problems.push(format!("{}: {error}", info.display()))
                }
                Err(_) => {}
            }
        }
        // A full disk has no room for a new menu until the snapshots are gone.
        let menu = || self.write_menu(&self.list()).and_then(|()| self.flush());
        let mut written = leaving.is_empty() || menu().is_ok();
        for id in leaving {
            if let Err(error) = self.drop_folder(id, everything) {
                problems.push(format!("Snapshot {id} is still there. {error}"));
                let (info, going) = self.names(id, everything);
                // Its kernels are untouched, so it is as good as before.
                written &= fs::rename(going, info).is_err();
            } else if let Err(error) = self.drop_boot(id) {
                problems.push(error);
            }
        }
        if !written {
            menu()?;
        }
        problems.into_iter().next().map_or(Ok(()), Err)
    }

    /// The description, and its name while the snapshot is being deleted.
    fn names(&self, id: u32, everything: bool) -> (PathBuf, PathBuf) {
        let folder = self.folder(id);
        (
            folder.join("info"),
            folder.join(if everything {
                "deleting-all"
            } else {
                "deleting"
            }),
        )
    }

    /// Remove what an interrupted run left behind.
    fn sweep(&self) {
        let journal = restore::journal(self);
        for id in self.ids() {
            let busy = journal
                .as_ref()
                .is_some_and(|journal| [journal.id, journal.new].contains(&id));
            if busy {
                continue;
            }
            if self.folder(id).join("info").exists() {
                if let Err(error) = self.finish_move(id) {
                    eprintln!("{error}.");
                }
                continue;
            }
            let everything = self.folder(id).join("deleting-all").exists();
            if let Err(error) = self.drop_folder(id, everything) {
                eprintln!("{error}.");
            }
        }
        // Kernels on a separate /boot go last, so they can be all that is left.
        let entries = fs::read_dir(self.menu_folder())
            .into_iter()
            .flatten()
            .flatten();
        let ids = entries.filter_map(|entry| entry.file_name().to_str()?.parse().ok());
        for id in ids.filter(|id| !self.folder(*id).exists()) {
            let _ = self.drop_boot(id);
        }
    }

    pub fn drop_folder(&self, id: u32, everything: bool) -> Result<()> {
        let folder = self.folder(id);
        let root = folder.join("root");
        if root.exists() {
            if everything {
                self.drop_nested(&root)?;
            }
            btrfs(&[
                OsStr::new("subvolume"),
                OsStr::new("delete"),
                root.as_os_str(),
            ])?;
        }
        if folder.exists() {
            fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        Ok(())
    }

    /// Nothing can be removed from a subvolume that is read-only, as snapshots are.
    fn drop_nested(&self, root: &Path) -> Result<()> {
        let inside = restore::nested(self, root)?;
        if !inside.is_empty() {
            set_fixed(root, false)?;
        }
        for name in inside {
            let path = root.join(name);
            self.drop_nested(&path)?;
            btrfs(&[
                OsStr::new("subvolume"),
                OsStr::new("delete"),
                path.as_os_str(),
            ])?;
        }
        Ok(())
    }

    /// How much space only this snapshot takes. Reading that can take long.
    pub fn size(&self, id: u32) -> Option<u64> {
        let folder = self.folder(id);
        let words = ["15", "btrfs", "filesystem", "du", "--summarize", "--raw"].map(OsStr::new);
        let mut words = words.to_vec();
        words.push(folder.as_os_str());
        // Total, exclusive and shared bytes under a line of headings.
        run("timeout", &words)
            .ok()?
            .lines()
            .last()?
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
    }
}

/// Make a subvolume unchangeable, also for root, or changeable again.
pub fn set_fixed(root: &Path, fixed: bool) -> Result<()> {
    let words = [
        "property",
        "set",
        "-ts",
        "ro",
        if fixed { "true" } else { "false" },
    ]
    .map(OsStr::new);
    btrfs(&[
        words[0],
        words[1],
        words[2],
        root.as_os_str(),
        words[3],
        words[4],
    ])
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86400;

    fn snapshot(id: u32, kind: Kind, day: u64) -> Snapshot {
        let info = Info {
            kind,
            keep: false,
            time: day * DAY + u64::from(id),
            date: format!("Day {day}, 10:00"),
            text: "before changing 3 packages".into(),
            kernel: "7.3-amd64".into(),
            arguments: "root=UUID=1 ro rootflags=subvol=@ x=y".into(),
            boot: None,
            holds: String::new(),
        };
        Snapshot { id, info }
    }

    #[test]
    fn info_survives_its_file() {
        let mut info = snapshot(1, Kind::Left, 3).info;
        assert_eq!(Info::parse(&info.text()), Some(info.clone()));
        info.boot = Some("abc".into());
        info.text = "two\nkeep=true".into();
        let read = Info::parse(&info.text()).unwrap();
        assert_eq!(
            (read.keep, read.text.as_str(), read.boot.as_deref()),
            (false, "two keep=true", Some("abc"))
        );
        assert_eq!(Info::parse(&info.text()[..60]), None);
    }

    #[test]
    fn a_busy_day_keeps_its_first_snapshot() {
        // Twelve today, the first of them before the update that broke something.
        let mut list: Vec<_> = (10..22)
            .rev()
            .map(|id| snapshot(id, Kind::Update, 50))
            .collect();
        list.extend(
            [(9, 49), (8, 49), (7, 48), (6, 45), (5, 44), (4, 44)]
                .map(|(id, day)| snapshot(id, Kind::Update, day)),
        );
        let gone = expired(&list, 50 * DAY + 999);
        let left: Vec<_> = list
            .iter()
            .map(|s| s.id)
            .filter(|id| !gone.contains(id))
            .collect();
        assert_eq!(left, [21, 20, 19, 10, 8, 7, 6]);
    }

    #[test]
    fn age_never_takes_the_newest_or_a_persons_own() {
        let mut list = vec![
            snapshot(6, Kind::Update, 10),
            snapshot(5, Kind::Left, 9),
            snapshot(4, Kind::Update, 9),
            snapshot(3, Kind::Made, 8),
            snapshot(2, Kind::Update, 7),
            snapshot(1, Kind::Update, 6),
        ];
        list[4].info.keep = true;
        assert_eq!(expired(&list, 11 * DAY), Vec::<u32>::new());
        // One at a time, the oldest first.
        assert_eq!(expired(&list, 100 * DAY), [1]);
        list.pop();
        assert_eq!(expired(&list, 100 * DAY), [4]);
        list.remove(2);
        assert_eq!(expired(&list, 100 * DAY), Vec::<u32>::new());
        // The newest one that APT made stays, also behind a system that someone left.
        list.remove(0);
        list.insert(1, snapshot(4, Kind::Update, 9));
        assert_eq!(expired(&list, 100 * DAY), Vec::<u32>::new());
        // Without a clock that is right, age says nothing.
        assert_eq!(expired(&list, 0), Vec::<u32>::new());
        assert_eq!(expired(&[], 0), Vec::<u32>::new());
    }

    #[test]
    fn the_reserve_follows_the_disk() {
        assert_eq!(reserve(31 * GIB), 31 * GIB / 10);
        assert_eq!(reserve(16 * GIB), 3 * GIB);
        assert_eq!(reserve(2000 * GIB), 20 * GIB);
    }
}

#[cfg(test)]
mod keeping {
    use super::*;

    fn snapshot(id: u32, kind: Kind, day: u64) -> Snapshot {
        let info = Info::parse(&format!(
            "kind=update\nkeep=false\ntime={}\ndate=Day {day}, 10:00\ntext=x\nkernel=7\narguments=ro\nboot=\n",
            day * 86400
        ))
        .unwrap();
        Snapshot {
            id,
            info: Info { kind, ..info },
        }
    }

    #[test]
    fn the_replaced_system_is_never_expired() {
        let mut list: Vec<_> = (3..30)
            .rev()
            .map(|id| snapshot(id, Kind::Update, 50))
            .collect();
        list.push(snapshot(2, Kind::Left, 50));
        list.push(snapshot(1, Kind::Update, 50));
        assert!(!expired(&list, 50 * 86400).contains(&2));
        assert!(!expired(&list, 500 * 86400).contains(&2));
    }

    #[test]
    fn one_wrong_clock_expires_at_most_one() {
        let list: Vec<_> = (1..8)
            .rev()
            .map(|id| snapshot(id, Kind::Update, u64::from(id)))
            .collect();
        let normal = expired(&list, 8 * 86400);
        let far = expired(&list, 40_000 * 86400);
        assert!(far.len() <= normal.len() + 1, "{normal:?} {far:?}");
    }
}
