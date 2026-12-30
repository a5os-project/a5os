//! Going back. The initramfs does this before the system starts, because nothing uses
//! the system then. It never changes the snapshot itself, and it keeps what it replaces.
//!
//! 1. Prepare a copy of the snapshot, with today's accounts. Nothing depends on it yet.
//! 2. Let the boot menu start this work again by itself.
//! 3. Exchange the copy and `@`. Btrfs does that completely or not at all.
//! 4. Move the rest: the kernels on a separate /boot, and subvolumes inside `@`.
//! 5. Remove the menu entry from step 2.
//!
//! After a power cut before step 3 the old system is untouched, and the entry begins
//! again. After step 3 it finishes step 4, with the kernel that fits the restored system.
use crate::disk::{Disk, btrfs, exchange};
use crate::store::{Info, Kind, Snapshot, lock};
use crate::{Result, accounts, clock, now, write};
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
use std::path::Path;

/// In the restored system. It names the exchange that brought it here, tells people
/// what happened and pauses automatic updates. See updates.py.
const MARK: &str = "var/lib/a5os/went-back";

#[derive(Clone, Debug, PartialEq)]
pub struct Journal {
    /// The snapshot to go back to.
    pub id: u32,
    /// Holds the copy before the exchange, and the replaced system after it.
    pub new: u32,
    token: String,
}

impl Journal {
    fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let journal = Self {
            id: words.next()?.parse().ok()?,
            new: words.next()?.parse().ok()?,
            token: words.next()?.to_owned(),
        };
        words.next().is_none().then_some(journal)
    }

    fn exchanged(&self, disk: &Disk) -> bool {
        fs::read_to_string(disk.system().join(MARK)).is_ok_and(|text| {
            text.lines()
                .any(|line| line == format!("token={}", self.token))
        })
    }
}

pub fn journal(disk: &Disk) -> Option<Journal> {
    Journal::parse(&fs::read_to_string(disk.snapshots().join("restoring")).ok()?)
}

/// Do all of it, or continue where the last attempt stopped.
pub fn apply(disk: &Disk, id: u32) -> Result<()> {
    if let Some(journal) = journal(disk) {
        if journal.exchanged(disk) {
            finish(disk, &journal)?;
            if journal.id == id {
                return Ok(());
            }
        } else {
            discard(disk)?;
        }
    }
    let Some(snapshot) = disk.snapshot(id) else {
        return Err(format!("There is no snapshot {id}"));
    };
    let journal = prepare(disk, &snapshot)?;
    disk.write_pending(id, &snapshot.info)?;
    disk.flush()?;
    exchange(&disk.system(), &disk.folder(journal.new).join("root"))?;
    disk.flush()?;
    finish(disk, &journal)
}

fn prepare(disk: &Disk, snapshot: &Snapshot) -> Result<Journal> {
    let token = fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(|e| e.to_string())?;
    let journal = Journal {
        id: snapshot.id,
        new: disk.next_id(),
        token: token.trim().to_owned(),
    };
    let text = format!("{} {} {}\n", journal.id, journal.new, journal.token);
    write(&disk.snapshots().join("restoring"), text.as_bytes())?;

    let folder = disk.folder(journal.new);
    let copy = folder.join("root");
    fs::create_dir(&folder).map_err(|e| e.to_string())?;
    let from = disk.folder(snapshot.id).join("root");
    btrfs(&[
        "subvolume".as_ref(),
        "snapshot".as_ref(),
        from.as_os_str(),
        copy.as_os_str(),
    ])?;
    let current = accounts::carry(&disk.system(), &copy)?;

    let mark = copy.join(MARK);
    fs::create_dir_all(mark.parent().unwrap_or(&copy)).map_err(|e| e.to_string())?;
    let text = format!(
        "token={}\ndate={}\nundo={}\naccounts={}\n",
        journal.token,
        snapshot.info.date,
        journal.new,
        if current { "current" } else { "old" }
    );
    write(&mark, text.as_bytes())?;
    fs::set_permissions(&mark, fs::Permissions::from_mode(0o644)).map_err(|e| e.to_string())?;

    // Describe the system that is left. It starts with the kernel that its menu names.
    let (kernel, arguments) = crate::boot::kernel(&disk.boot_path(), None).unwrap_or_else(|_| {
        (
            snapshot.info.kernel.clone(),
            snapshot.info.arguments.clone(),
        )
    });
    let time = now();
    let info = Info {
        kind: Kind::Left,
        keep: false,
        time,
        date: clock::words(time),
        text: format!("left for the system from {}", snapshot.info.date),
        kernel,
        arguments,
        boot: snapshot.info.boot.clone(),
    };
    disk.save_boot(journal.new)?;
    info.save(disk, journal.new)?;
    disk.flush()?;
    Ok(journal)
}

/// Everything after the exchange. Each step can run again.
fn finish(disk: &Disk, journal: &Journal) -> Result<()> {
    let left = disk.folder(journal.new).join("root");
    move_nested(disk, &left)?;
    lock(&left)?;
    disk.restore_boot(journal.id)?;
    disk.write_menu(&disk.list())?;
    disk.flush()?;
    end(disk)
}

/// Forget an attempt that has not exchanged anything.
fn discard(disk: &Disk) -> Result<()> {
    if let Some(journal) = journal(disk) {
        disk.drop_boot(journal.new)?;
        disk.drop_folder(journal.new)?;
    }
    end(disk)
}

fn end(disk: &Disk) -> Result<()> {
    for path in [disk.pending(), disk.snapshots().join("restoring")] {
        match fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(format!("{}: {error}", path.display()));
            }
            _ => disk.flush()?,
        }
    }
    Ok(())
}

/// Give up after an error. Returns whether the computer still has its old system.
/// After the exchange there is no way but forward, and the next start continues.
pub fn give_up(disk: &Disk, reason: &str) -> bool {
    if journal(disk).is_some_and(|journal| journal.exchanged(disk)) {
        return false;
    }
    let text = format!("{}: {reason}\n", clock::words(now()));
    let _ = write(&disk.snapshots().join("failed"), text.as_bytes());
    let _ = discard(disk);
    true
}

/// In the running system: finish what the initramfs could not, or drop a plan that
/// someone passed over in the boot menu.
pub fn settle(disk: &Disk) -> Result<()> {
    match journal(disk) {
        Some(journal) if journal.exchanged(disk) => finish(disk, &journal),
        _ => discard(disk),
    }
}

/// Snapshots leave out subvolumes inside `@`, such as the machines of systemd-nspawn.
/// They are data like /home, so they move along to the restored system.
fn move_nested(disk: &Disk, left: &Path) -> Result<()> {
    let list = btrfs(&[
        "subvolume".as_ref(),
        "list".as_ref(),
        "-o".as_ref(),
        left.as_os_str(),
    ])?;
    for path in list
        .lines()
        .filter_map(|line| Some(line.split_once(" path ")?.1))
    {
        let from = disk.top().join(path);
        let Ok(name) = from.strip_prefix(left) else {
            continue;
        };
        let to = disk.system().join(name);
        if let Some(parent) = name.parent() {
            same_folders(left, &disk.system(), parent)?;
        }
        // The snapshot has an empty folder in its place. Anything else stays.
        let _ = fs::remove_dir(&to);
        if fs::symlink_metadata(&to).is_err() {
            fs::rename(&from, &to).map_err(|e| format!("/{}: {e}", name.display()))?;
        }
    }
    Ok(())
}

/// Create missing folders with the owner and the rights that they had.
fn same_folders(from: &Path, to: &Path, name: &Path) -> Result<()> {
    let (mut source, mut target) = (from.to_owned(), to.to_owned());
    for part in name {
        source.push(part);
        target.push(part);
        if !target.exists() {
            let copy = || {
                let like = fs::metadata(&source)?;
                fs::create_dir(&target)?;
                fs::set_permissions(&target, fs::Permissions::from_mode(like.mode() & 0o7777))?;
                chown(&target, Some(like.uid()), Some(like.gid()))
            };
            copy().map_err(|e: io::Error| format!("{}: {e}", target.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_torn_journal_does_not_count() {
        let journal = Journal {
            id: 3,
            new: 9,
            token: "abc".into(),
        };
        assert_eq!(Journal::parse("3 9 abc\n"), Some(journal));
        for text in ["", "3", "3 9", "3 9 abc d", "x 9 abc"] {
            assert_eq!(Journal::parse(text), None, "{text:?}");
        }
    }
}
