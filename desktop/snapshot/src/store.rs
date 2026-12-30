//! The snapshots, and how many of them to keep.
use crate::disk::{self, Disk, btrfs};
use crate::{Result, now, write};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// The last few cover a mistake noticed at once. The first one of a day shows the
/// system before that day's changes, however many followed. Together at most seven.
const RECENT: usize = 3;
const DAYS: usize = 4;
/// Going back further would undo a month of security fixes.
const AGE: u64 = 30 * 86400;
const GIB: u64 = 1 << 30;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// Taken before APT changed something.
    Update,
    /// Made by a person.
    Made,
    /// The system that was left when someone went back.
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
            "kind={kind}\nkeep={}\ntime={}\ndate={}\ntext={}\nkernel={}\narguments={}\nboot={}\n",
            self.keep,
            self.time,
            self.date,
            line(&self.text),
            self.kernel,
            self.arguments,
            self.boot.as_deref().unwrap_or_default()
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
        })
    }

    pub fn save(&self, disk: &Disk, id: u32) -> Result<()> {
        write(&disk.folder(id).join("info"), self.text().as_bytes())
    }

    fn automatic(&self) -> bool {
        self.kind != Kind::Made && !self.keep
    }
}

/// The snapshots that age and number no longer allow, from a list with the newest
/// first. The newest one and those that a person made or kept always stay.
fn expired(snapshots: &[Snapshot], now: u64) -> Vec<u32> {
    let automatic: Vec<_> = snapshots.iter().filter(|s| s.info.automatic()).collect();
    let mut first_of_day: Vec<(&str, u32)> = Vec::new();
    for Snapshot { id, info } in &automatic {
        let day = info.date.split(',').next().unwrap_or_default();
        match first_of_day.last_mut() {
            Some(last) if last.0 == day => last.1 = *id,
            _ => first_of_day.push((day, *id)),
        }
    }
    let mut wanted: HashSet<u32> = automatic.iter().take(RECENT).map(|s| s.id).collect();
    wanted.extend(first_of_day.iter().take(DAYS).map(|day| day.1));
    let newest = snapshots.first().map(|s| s.id);
    automatic
        .into_iter()
        .filter(|s| Some(s.id) != newest)
        .filter(|s| !wanted.contains(&s.id) || now.saturating_sub(s.info.time) > AGE)
        .map(|s| s.id)
        .collect()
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
        self.prune(needed)?;
        let (_, free) = disk::space(self.top())?;
        if free < needed + 2 * GIB {
            return Err(format!(
                "Only {} GB of the disk are free. This needs {} GB",
                free / GIB,
                (needed + 3 * GIB) / GIB
            ));
        }
        self.check_boot_space()?;
        let id = self.new_id()?;
        if let Err(error) = self.fill(id, kind, text, running) {
            let _ = self.remove(&[id]);
            return Err(error);
        }
        self.remove(&expired(&self.list(), now()))?;
        Ok(id)
    }

    fn fill(&self, id: u32, kind: Kind, text: &str, running: &str) -> Result<()> {
        let (kernel, arguments) = crate::boot::kernel(&self.boot_path(), Some(running))?;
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
        lock(&root)?;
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
        };
        // Only a snapshot with this file counts, so it comes last.
        self.flush()?;
        info.save(self, id)?;
        self.write_menu(&self.list())?;
        self.flush()
    }

    /// Remove what age, number and free space no longer allow.
    pub fn prune(&self, needed: u64) -> Result<()> {
        self.remove(&expired(&self.list(), now()))?;
        loop {
            let (total, free) = disk::space(self.top())?;
            if free >= reserve(total) + needed && self.check_boot_space().is_ok() {
                return Ok(());
            }
            let list = self.list();
            let Some(oldest) = list.iter().skip(1).rfind(|s| s.info.automatic()) else {
                return Ok(());
            };
            self.remove(&[oldest.id])?;
            // Btrfs frees the space in the background. Do not remove more than needed.
            let words = ["60", "btrfs", "subvolume", "sync"].map(OsStr::new);
            let _ = crate::run(
                "timeout",
                &[
                    words[0],
                    words[1],
                    words[2],
                    words[3],
                    self.top().as_os_str(),
                ],
            );
        }
    }

    /// A separate /boot has 2 GB. Leave room for the next kernel and its initramfs,
    /// and for rebuilding another one. A failure there would stop the update.
    fn check_boot_space(&self) -> Result<()> {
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
            return Err("There is no room for older kernels in /boot".into());
        }
        Ok(())
    }

    /// Remove snapshots, and whatever an interrupted run left behind. They leave the
    /// menu first, so that it does not offer one that is only partly there.
    pub fn remove(&self, ids: &[u32]) -> Result<()> {
        let mut changed = false;
        for id in ids {
            changed |= fs::remove_file(self.folder(*id).join("info")).is_ok();
        }
        // A full disk has no room for a new menu until the snapshots are gone.
        let menu = || self.write_menu(&self.list()).and_then(|()| self.flush());
        let written = !changed || menu().is_ok();
        let kept: HashSet<u32> = self.list().iter().map(|s| s.id).collect();
        let busy = crate::restore::journal(self).map(|journal| journal.new);
        for id in self
            .ids()
            .into_iter()
            .filter(|id| !kept.contains(id) && Some(*id) != busy)
        {
            self.drop_boot(id)?;
            self.drop_folder(id)?;
        }
        if written { Ok(()) } else { menu() }
    }

    pub fn drop_folder(&self, id: u32) -> Result<()> {
        let folder = self.folder(id);
        let root = folder.join("root");
        if root.exists() {
            btrfs(&["subvolume".as_ref(), "delete".as_ref(), root.as_os_str()])?;
        }
        if folder.exists() {
            fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        Ok(())
    }
}

/// Make a snapshot unchangeable, also for root.
pub fn lock(root: &Path) -> Result<()> {
    let words = ["property", "set", "-ts", "ro", "true"].map(OsStr::new);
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
            snapshot(5, Kind::Update, 10),
            snapshot(4, Kind::Left, 9),
            snapshot(3, Kind::Made, 8),
            snapshot(2, Kind::Update, 7),
            snapshot(1, Kind::Update, 6),
        ];
        list[3].info.keep = true;
        assert_eq!(expired(&list, 11 * DAY), Vec::<u32>::new());
        assert_eq!(expired(&list, 100 * DAY), [4, 1]);
        // A clock that was set back deletes nothing.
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
