//! Going back. The initramfs does this before the system starts, because nothing uses
//! the system then. It never changes the snapshot itself, and it keeps what it replaces.
//!
//! 1. Prepare a copy of the snapshot, with today's accounts. Nothing depends on it yet.
//! 2. Write a boot menu that starts this work again by itself.
//! 3. Exchange the copy and `@`. Btrfs does that completely or not at all.
//! 4. Give a separate /boot the kernels that fit. Then the menu from step 2 can go.
//! 5. Move subvolumes that were inside `@`, as far as possible.
//!
//! After a power cut before step 3 the old system is untouched, and the menu begins
//! again. After step 3 it continues with step 4. Nothing in step 5 can stop the
//! computer from starting. What does not move is named, and stays where it was.
use crate::disk::{Disk, btrfs, exchange};
use crate::store::{Info, Kind, Snapshot, set_fixed};
use crate::{Result, accounts, clock, now, write};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
use std::path::{Path, PathBuf};

/// In the restored system. It names the exchange that brought it here, tells people
/// what happened and pauses automatic updates. See updates.py.
const MARK: &str = "var/lib/a5os/went-back";
/// In the running system, for people to read: why it did not happen.
const FAILED: &str = "var/lib/a5os/snapshot-failed";
/// Also for people: the disk is short of room, and only they can delete what they keep.
pub const FULL: &str = "var/lib/a5os/snapshots-full";
/// From the initramfs to the system that it starts.
const RESULT: &str = "/run/a5os-snapshot/result";

#[derive(Clone, Debug, PartialEq)]
pub struct Journal {
    /// The snapshot to go back to.
    pub id: u32,
    /// Holds the copy before the exchange, and the replaced system after it.
    pub new: u32,
    token: String,
    /// Whether /boot fits already. It must not change again after that.
    booted: bool,
}

impl Journal {
    fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let journal = Self {
            id: words.next()?.parse().ok()?,
            new: words.next()?.parse().ok()?,
            token: words.next()?.to_owned(),
            booted: false,
        };
        match (words.next(), words.next()) {
            (None, _) => Some(journal),
            (Some("booted"), None) => Some(Self {
                booted: true,
                ..journal
            }),
            _ => None,
        }
    }

    fn save(&self, disk: &Disk) -> Result<()> {
        let booted = if self.booted { " booted" } else { "" };
        let text = format!("{} {} {}{booted}\n", self.id, self.new, self.token);
        write(&disk.snapshots().join("restoring"), text.as_bytes())
    }

    /// Whether the system below `root` is the copy that this work made.
    fn made(&self, root: &Path) -> bool {
        fs::read_to_string(root.join(MARK)).is_ok_and(|text| {
            text.lines()
                .any(|line| line == format!("token={}", self.token))
        })
    }

    fn exchanged(&self, disk: &Disk) -> bool {
        self.made(&disk.system())
    }
}

pub fn journal(disk: &Disk) -> Option<Journal> {
    Journal::parse(&fs::read_to_string(disk.snapshots().join("restoring")).ok()?)
}

/// Do all of it, or continue where the last attempt stopped. An error means that the
/// present system is still in place, or that /boot does not fit yet. Returns the number
/// of the system that was left.
pub fn apply(disk: &Disk, id: u32) -> Result<u32> {
    if let Some(journal) = journal(disk) {
        if journal.exchanged(disk) {
            finish(disk, &journal)?;
            if journal.id == id {
                return Ok(journal.new);
            }
        } else {
            discard(disk);
        }
    }
    let Some(snapshot) = disk.snapshot(id) else {
        return Err(format!("There is no snapshot {id}"));
    };
    disk.move_in(id)?;
    let journal = prepare(disk, &snapshot)?;
    disk.write_pending(id, &snapshot.info, true)?;
    disk.flush()?;
    exchange(&disk.system(), &disk.folder(journal.new).join("root"))?;
    disk.flush()?;
    finish(disk, &journal).map(|()| journal.new)
}

fn prepare(disk: &Disk, snapshot: &Snapshot) -> Result<Journal> {
    let token = fs::read_to_string("/proc/sys/kernel/random/uuid").map_err(|e| e.to_string())?;
    let journal = Journal {
        id: snapshot.id,
        new: disk.new_id()?,
        token: token.trim().to_owned(),
        booted: false,
    };
    journal.save(disk)?;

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
    copy_nested(disk, &from, &copy)?;
    let earlier = fs::read_to_string(disk.system().join(MARK)).unwrap_or_default();
    let shells: Vec<_> = earlier
        .lines()
        .filter_map(|line| line.strip_prefix("shell.")?.split_once('='))
        .map(|(name, shell)| (name.to_owned(), shell.to_owned()))
        .collect();
    let carried = accounts::carry(&disk.system(), &copy, &shells)?;
    for old in [FAILED, FULL] {
        let _ = fs::remove_file(copy.join(old));
    }

    let mark = copy.join(MARK);
    fs::create_dir_all(mark.parent().unwrap_or(&copy)).map_err(|e| e.to_string())?;
    let mut text = format!(
        "token={}\ndate={}\nundo={}\naccounts={}\n",
        journal.token,
        snapshot.info.date,
        journal.new,
        carried.unsure.join(",")
    );
    for (name, shell) in carried.shells {
        text += &format!("shell.{name}={shell}\n");
    }
    tell(&mark, &text)?;

    // Describe the system that is left. It starts with the kernel that its menu names.
    let (kernel, arguments) = disk.kernel(None).unwrap_or_else(|_| {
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
        holds: String::new(),
    };
    disk.save_boot(journal.new)?;
    info.save(disk, journal.new)?;
    disk.flush()?;
    Ok(journal)
}

/// Everything after the exchange. Each step can run again. Only /boot has to succeed,
/// because without it the computer cannot start.
fn finish(disk: &Disk, journal: &Journal) -> Result<()> {
    if !journal.booted {
        disk.restore_boot(journal.id)?;
        note(disk.write_menu(&disk.list()));
        disk.flush()?;
        let booted = Journal {
            booted: true,
            ..journal.clone()
        };
        note(booted.save(disk));
    }
    cancel(disk)?;
    // From here on the computer starts as usual, whatever happens.
    let left = disk.folder(journal.new).join("root");
    let stayed = move_nested(disk, &left);
    note(set_fixed(&left, true));
    if !stayed.is_empty() {
        if let Some(mut snapshot) = disk.snapshot(journal.new) {
            snapshot.info.holds = stayed.join("\t");
            note(snapshot.info.save(disk, journal.new));
        }
        let mark = disk.system().join(MARK);
        let text = fs::read_to_string(&mark).unwrap_or_default();
        let others = text.lines().filter(|line| !line.starts_with("stayed="));
        let text: String = others.map(|line| format!("{line}\n")).collect();
        note(tell(
            &mark,
            &format!("{text}stayed={}\n", stayed.join("\t")),
        ));
    }
    let _ = fs::remove_file(disk.snapshots().join("failed"));
    note(disk.flush());
    end(disk)
}

fn note(result: Result<()>) {
    if let Err(error) = result {
        eprintln!("{error}.");
    }
}

/// Write a file that everyone can read.
pub fn tell(path: &Path, text: &str) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap_or(path)).map_err(|e| e.to_string())?;
    write(path, text.as_bytes())?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644)).map_err(|e| e.to_string())
}

/// Drop the plan first. Whatever else fails, the next start is an ordinary one. After
/// an exchange, the same folder holds the replaced system. So only delete what is
/// certainly the copy: it has the mark, or it has no description yet, which is always
/// written before the exchange.
fn discard(disk: &Disk) {
    note(cancel(disk));
    if let Some(journal) = journal(disk) {
        let folder = disk.folder(journal.new);
        if journal.made(&folder.join("root")) || !folder.join("info").exists() {
            note(disk.drop_folder(journal.new, true));
            note(disk.drop_boot(journal.new));
        }
    }
    note(end(disk));
}

/// Start as usual next time.
pub fn cancel(disk: &Disk) -> Result<()> {
    gone(&disk.pending())?;
    disk.flush()
}

fn end(disk: &Disk) -> Result<()> {
    gone(&disk.snapshots().join("restoring"))?;
    disk.flush()
}

fn gone(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(format!("{}: {error}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Give up after an error. Returns whether the computer still has its old system.
/// After the exchange there is no way but forward, and the next start continues.
pub fn give_up(disk: &Disk, reason: &str) -> bool {
    if journal(disk).is_some_and(|journal| journal.exchanged(disk)) {
        return false;
    }
    discard(disk);
    failed(disk, reason);
    true
}

/// Keep the reason for the list and for the notification.
fn failed(disk: &Disk, reason: &str) {
    let text = format!("{}: {reason}\n", clock::words(now()));
    note(write(&disk.snapshots().join("failed"), text.as_bytes()));
    note(tell(&disk.system().join(FAILED), &text));
}

/// The reason, once.
pub fn why_not(disk: &Disk) -> Option<String> {
    let file = disk.snapshots().join("failed");
    let reason = fs::read_to_string(&file).ok()?;
    let _ = fs::remove_file(file);
    let _ = fs::remove_file(disk.system().join(FAILED));
    Some(reason)
}

/// Tell the system that starts next what the initramfs did.
pub fn report(result: &str) {
    note(write(Path::new(RESULT), result.as_bytes()));
}

/// In the running system: finish what the initramfs could not, or drop a plan that
/// someone passed over in the boot menu. `asked` is what the boot menu wanted.
pub fn settle(disk: &Disk, asked: Option<u32>) -> Result<()> {
    let result = match journal(disk) {
        Some(journal) if journal.exchanged(disk) => finish(disk, &journal),
        _ => {
            discard(disk);
            Ok(())
        }
    };
    match (asked, fs::read_to_string(RESULT)) {
        (Some(id), Err(_)) => failed(
            disk,
            &format!(
                "This kernel's startup image cannot go back to snapshot {id}. Nothing was changed. \
                 Run: sudo update-initramfs -u -k all"
            ),
        ),
        (Some(_), Ok(_)) => correct_time(disk),
        _ => {}
    }
    result
}

/// The initramfs trusts the firmware clock, which can be wrong by hours beside Windows
/// and by years with an empty battery. This system knows better. It went back when it
/// started, so take the time since then off the present time.
pub fn correct_time(disk: &Disk) {
    let left = fs::read_to_string(RESULT)
        .ok()
        .and_then(|text| text.strip_prefix("left ")?.trim().parse().ok());
    let uptime = fs::read_to_string("/proc/uptime").unwrap_or_default();
    let uptime = uptime
        .split('.')
        .next()
        .and_then(|text| text.parse::<u64>().ok());
    let (Some(mut left), Some(uptime)) = (left.and_then(|id| disk.snapshot(id)), uptime) else {
        return;
    };
    let time = now().saturating_sub(uptime);
    if left.info.time.abs_diff(time) > 120 {
        left.info.time = time;
        left.info.date = clock::words(time);
        note(
            left.info
                .save(disk, left.id)
                .and_then(|()| disk.write_menu(&disk.list())),
        );
    }
}

/// Snapshots leave out subvolumes inside `@`, such as the machines of systemd-nspawn.
/// They are data like the home folders, so they move along to the restored system.
/// Returns those that did not move.
fn move_nested(disk: &Disk, left: &Path) -> Vec<String> {
    let names = nested(disk, left).unwrap_or_else(|error| {
        eprintln!("{error}.");
        Vec::new()
    });
    let mut stayed = Vec::new();
    for name in names {
        if let Err(error) = move_one(&left.join(&name), left, &disk.system(), &name) {
            eprintln!("/{}: {error}.", name.display());
            stayed.push(format!("/{}", name.display()));
        }
    }
    stayed
}

/// The subvolumes directly inside another one, by their paths in it.
pub fn nested(disk: &Disk, root: &Path) -> Result<Vec<PathBuf>> {
    let words = ["subvolume", "list", "-o"].map(OsStr::new);
    let list = btrfs(&[words[0], words[1], words[2], root.as_os_str()])?;
    let paths = list
        .lines()
        .filter_map(|line| Some(line.split_once(" path ")?.1));
    Ok(paths
        .filter_map(|path| {
            disk.top()
                .join(path)
                .strip_prefix(root)
                .ok()
                .map(Path::to_owned)
        })
        .collect())
}

/// Only a system that someone left can have subvolumes inside, which did not move with
/// the exchange. Going back to it brings them too. The originals stay in the snapshot.
fn copy_nested(disk: &Disk, from: &Path, to: &Path) -> Result<()> {
    for name in nested(disk, from)? {
        let (source, target) = (from.join(&name), to.join(&name));
        let words = ["property", "get", "-ts", "ro"].map(OsStr::new);
        let fixed =
            btrfs(&[words[0], words[1], words[2], source.as_os_str(), words[3]])?.contains("true");
        // An empty folder is in its place.
        let _ = fs::remove_dir(&target);
        let mut words = vec![OsStr::new("subvolume"), OsStr::new("snapshot")];
        if fixed {
            words.push(OsStr::new("-r"));
        }
        words.extend([source.as_os_str(), target.as_os_str()]);
        btrfs(&words)?;
        if !fixed {
            copy_nested(disk, &source, &target)?;
        }
    }
    Ok(())
}

fn move_one(from: &Path, left: &Path, system: &Path, name: &Path) -> Result<()> {
    let to = system.join(name);
    if let Some(parent) = name.parent() {
        same_folders(left, system, parent)?;
    }
    // The snapshot has an empty folder in its place. One with files goes back as it was.
    let _ = fs::remove_dir(&to);
    if fs::symlink_metadata(&to).is_ok() {
        return Err("The snapshot has files there".into());
    }
    if fs::rename(from, &to).is_ok() {
        return Ok(());
    }
    // One that cannot be written, like a backup, cannot be moved either.
    set_fixed(from, false)?;
    let moved = fs::rename(from, &to).map_err(|e| e.to_string());
    set_fixed(if moved.is_ok() { &to } else { from }, true)?;
    moved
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
            booted: false,
        };
        assert_eq!(Journal::parse("3 9 abc\n"), Some(journal.clone()));
        let booted = Journal {
            booted: true,
            ..journal
        };
        assert_eq!(Journal::parse("3 9 abc booted\n"), Some(booted));
        for text in ["", "3", "3 9", "3 9 abc d", "x 9 abc", "3 9 abc booted d"] {
            assert_eq!(Journal::parse(text), None, "{text:?}");
        }
    }
}
