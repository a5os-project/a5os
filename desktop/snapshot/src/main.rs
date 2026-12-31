//! Snapshots of the system before updates, and the way back to them.
//!
//! APT starts this before it changes packages, people start it in a terminal, and the
//! initramfs starts it to go back. It does nothing on a disk without the A5OS Btrfs
//! layout. See docs/snapshots.md.
mod accounts;
mod apt;
mod boot;
mod clock;
mod disk;
mod paths;
mod restore;
mod store;

use disk::Disk;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::{GIB, Kind, Snapshot};

type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "Usage: a5os-snapshot list               Show the snapshots of the system
       a5os-snapshot create [NAME]      Take one now. It stays until you delete it
       a5os-snapshot restore NUMBER     Go back to one. The computer restarts
       a5os-snapshot keep NUMBER        Never delete this one automatically
       a5os-snapshot delete NUMBER

APT takes a snapshot before it changes packages. Home folders, logs and Flatpak
apps are not part of it. Add --yes to skip the question.";
const NOWHERE: &str = "This computer has no snapshots. They need an A5OS installation on Btrfs.";

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mut words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let yes = words.contains(&"--yes");
    words.retain(|word| *word != "--yes");
    // SAFETY: a system call without arguments.
    let root = unsafe { libc::geteuid() } == 0;
    let result = match words[..] {
        ["help" | "-h" | "--help"] => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        ["list" | "create" | "restore" | "keep" | "delete", ..] if !root => Err(format!(
            "Administrator rights are needed. Run: sudo a5os-snapshot {}",
            words.join(" ")
        )),
        ["apt"] => {
            apt::before();
            Ok(())
        }
        // APT starts the first one, which starts the second and limits its time.
        ["take", name, needed] => {
            apt::take(name, needed);
            Ok(())
        }
        ["apply"] => return apply(&asked()),
        ["apply", what] => return apply(what),
        ["prune"] => prune(),
        ["settle"] => settle(),
        ["images"] => images(),
        ["list"] => list(),
        ["create"] => create("made by hand"),
        ["create", name] => create(name),
        ["restore", id] => go_back(id, yes),
        ["keep", id] => keep(id),
        ["delete", id] => delete(id, yes),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}.");
            ExitCode::FAILURE
        }
    }
}

/// a5os-desktop only suggests btrfs-progs. Whatever runs by itself then does nothing.
fn tools() -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|folder| folder.join("btrfs").is_file())
}

/// For a person, who has to know what is missing.
fn open_with_tools() -> Result<Disk> {
    let disk = open()?;
    if tools() {
        Ok(disk)
    } else {
        Err("Snapshots need the package btrfs-progs. Run: sudo apt install btrfs-progs".into())
    }
}

fn open() -> Result<Disk> {
    disk::running()?.ok_or_else(|| NOWHERE.trim_end_matches('.').to_owned())
}

/// For services, which also run on computers without snapshots.
fn quietly() -> Result<Option<Disk>> {
    if tools() { disk::running() } else { Ok(None) }
}

/// Once a day, before the check for updates.
fn prune() -> Result<()> {
    let Some(disk) = quietly()? else {
        return Ok(());
    };
    // systemd-timesyncd creates this file. Without it nobody vouches for the clock.
    let right = Path::new("/run/systemd/timesync/synchronized").exists();
    if right {
        restore::correct_time(&disk);
    }
    let result = disk.prune(if right { now() } else { 0 });
    let large = large(&disk);
    if let Some((text, _)) = &large {
        println!("{text}");
    }
    let file = disk.system().join(restore::FULL);
    match large {
        Some((text, true)) => restore::tell(&file, &text)?,
        _ => drop(fs::remove_file(file)),
    }
    result
}

/// After a start that went back or was meant to.
fn settle() -> Result<()> {
    let Some(disk) = disk::running()? else {
        return Ok(());
    };
    let result = restore::settle(&disk, wanted());
    if tools() {
        disk.make_room(0, apt::PATIENCE);
    }
    result
}

/// Startup images that a5os-desktop has to build again when it is updated.
fn images() -> Result<()> {
    let Some(disk) = quietly()? else {
        return Ok(());
    };
    for kernel in disk.old_images()? {
        println!("{kernel}");
    }
    Ok(())
}

/// What only a person can delete, if there is too little room, and whether that may help.
fn large(disk: &Disk) -> Option<(String, bool)> {
    let missing = disk.missing(0);
    let boot = disk.check_boot_space().is_err();
    if missing == 0 && !boot {
        return None;
    }
    let mut kept = disk.list();
    // Those whose kernels were moved take nothing from /boot.
    kept.retain(|s| !s.info.automatic() && (missing > 0 || disk.takes_room(s.id)));
    let sizes: Vec<_> = kept.iter().map(|s| disk.size(s.id)).collect();
    let helps = reason(&sizes, missing) || boot && kept.iter().any(|s| disk.takes_room(s.id));
    let full = if missing > 0 { "The disk" } else { "/boot" };
    let mut text = format!("{full} is nearly full.");
    for (Snapshot { id, .. }, size) in kept.iter().zip(sizes) {
        let size = size.map_or_else(String::new, |size| {
            format!(", which takes {}", megabytes(size))
        });
        text +=
            &format!("\nOnly you can delete snapshot {id}{size}: sudo a5os-snapshot delete {id}");
    }
    (!kept.is_empty()).then_some((text, helps))
}

/// Whether deleting may help. What several share counts for none of them, so only a
/// single one can be ruled out.
fn reason(sizes: &[Option<u64>], missing: u64) -> bool {
    missing > 0
        && match sizes {
            [] => false,
            [Some(size)] => *size >= missing.min(GIB),
            _ => true,
        }
}

fn megabytes(size: u64) -> String {
    let size = size >> 20;
    if size < 1024 {
        format!("{size} MB")
    } else {
        format!("{}.{} GB", size / 1024, size % 1024 * 10 / 1024)
    }
}

fn find(disk: &Disk, id: &str) -> Result<Snapshot> {
    id.parse()
        .ok()
        .and_then(|id| disk.snapshot(id))
        .ok_or_else(|| format!("There is no snapshot {id}. Run: sudo a5os-snapshot list"))
}

fn ask(question: &str, yes: bool) -> bool {
    if yes {
        return true;
    }
    print!("{question} [y/N] ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    let _ = io::stdin().lock().read_line(&mut answer);
    matches!(answer.trim(), "y" | "Y" | "yes")
}

fn list() -> Result<()> {
    let disk = open()?;
    let snapshots = disk.list();
    if !tools() {
        println!("New snapshots need the package btrfs-progs. Run: sudo apt install btrfs-progs");
    } else if snapshots.is_empty() {
        println!("There are no snapshots yet. APT takes one before it changes packages.");
    }
    for Snapshot { id, info } in snapshots {
        let kept = if info.automatic() { "" } else { " (kept)" };
        println!("{id:>4}  {:<26} {}{kept}", info.date, info.text);
        if !info.holds.is_empty() {
            println!(
                "      Newer files are only in this one: {}",
                folders(id, &info.holds)
            );
        }
        if !disk.startable(id) {
            println!(
                "      Not in the boot menu, because /boot is small. To start it: sudo a5os-snapshot restore {id}"
            );
        }
    }
    if let Some((text, _)) = tools().then(|| large(&disk)).flatten() {
        println!("\n{text}");
    }
    if let Some(reason) = restore::why_not(&disk) {
        println!("\nGoing back did not happen.\n{}", reason.trim());
    }
    Ok(())
}

/// Where root finds the subvolumes inside a snapshot.
fn folders(id: u32, holds: &str) -> String {
    let paths: Vec<_> = holds
        .split('\t')
        .map(|path| format!("/.snapshots/{id}/root{path}"))
        .collect();
    paths.join(", ")
}

fn create(name: &str) -> Result<()> {
    if apt::busy() {
        return Err("Packages are being installed. Try again when that is finished".into());
    }
    let disk = open_with_tools()?;
    disk.make_room(0, apt::PATIENCE);
    let id = disk.create(Kind::Made, name, 0, &running_kernel()?)?;
    println!("Snapshot {id} is ready. It stays until you delete it.");
    Ok(())
}

fn keep(id: &str) -> Result<()> {
    let disk = open()?;
    let mut snapshot = find(&disk, id)?;
    snapshot.info.keep = true;
    snapshot.info.save(&disk, snapshot.id)?;
    println!("Snapshot {id} stays until you delete it.");
    Ok(())
}

fn delete(id: &str, yes: bool) -> Result<()> {
    // Never hold the lock while waiting for an answer. APT needs it too.
    let Snapshot { info, .. } = find(&open_with_tools()?, id)?;
    if info.kind == Kind::Left {
        println!(
            "This is the system that you left, with its files in {}.",
            boot::FOLDERS
        );
    }
    if !info.holds.is_empty() {
        println!(
            "It has the only copy of {}.",
            info.holds.replace('\t', ", ")
        );
    }
    if !ask(
        &format!("Delete snapshot {id} from {}, {}?", info.date, info.text),
        yes,
    ) {
        return Ok(());
    }
    let disk = open()?;
    disk.remove_with(&[find(&disk, id)?.id], true)?;
    println!("Snapshot {id} is deleted.");
    Ok(())
}

fn go_back(id: &str, yes: bool) -> Result<()> {
    let working = || {
        if apt::busy() {
            Err("Packages are being installed. Try again when that is finished".to_owned())
        } else {
            Ok(())
        }
    };
    let disk = open()?;
    let snapshot = find(&disk, id)?;
    let menu = fs::read_to_string(disk.boot_path().join("grub/grub.cfg")).unwrap_or_default();
    if !menu.contains("a5os_snapshots") {
        let advice = if apt::desktop() {
            "Run: sudo update-grub"
        } else {
            "Install a5os-desktop first"
        };
        return Err(format!(
            "The boot menu does not know about snapshots. {advice}"
        ));
    }
    drop(disk);
    working()?;
    println!(
        "Go back to the system from {}?\n\n  \
         These become what they were: programs, updates, settings for the whole\n  \
         computer including sudo rules, and all files in {folders}.\n  \
         Databases and virtual machines are usually there.\n\n  \
         These stay as they are now: home folders, logs, Flatpak apps, accounts and\n  \
         their passwords and groups, saved networks and Bluetooth devices.\n\n  \
         The present system stays as a snapshot until you delete it. You can return to\n  \
         it, and find newer files from {folders} in it.\n",
        snapshot.info.date,
        folders = boot::FOLDERS,
    );
    if !ask(
        "The computer restarts for this. Save your work first. Continue?",
        yes,
    ) {
        println!("Nothing was changed.");
        return Ok(());
    }
    // Keep the lock until the restart is accepted, so that nothing else starts here.
    let disk = open()?;
    working()?;
    let snapshot = find(&disk, id)?;
    disk.move_in(snapshot.id)?;
    let restart = disk
        .write_pending(snapshot.id, &snapshot.info, false)
        .and_then(|()| disk.flush())
        .and_then(|()| run("systemctl", &["reboot".as_ref()]));
    if let Err(error) = restart {
        restore::cancel(&disk)?;
        return Err(format!(
            "The computer could not restart, so nothing was changed. {error}"
        ));
    }
    Ok(())
}

/// What the boot menu put on the kernel command line, as NUMBER:UUID.
fn asked() -> String {
    let line = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let what = line
        .split_whitespace()
        .find_map(|word| word.strip_prefix("a5os.snapshot="));
    what.unwrap_or_default().to_owned()
}

fn wanted() -> Option<u32> {
    if kexec() {
        return None;
    }
    asked().split_once(':')?.0.parse().ok()
}

/// A restart without the firmware can repeat the command line of the one before. The
/// boot menu was not there, so nobody asked for anything.
fn kexec() -> bool {
    let kind = fs::read_to_string("/proc/sys/kernel/bootloader_type").unwrap_or_default();
    // The upper half names the loader, and 13 is the kernel itself.
    kind.trim().parse::<u32>().is_ok_and(|kind| kind >> 4 == 13)
}

/// In the initramfs, before the system is mounted.
fn apply(what: &str) -> ExitCode {
    // Tests run this on other disks. Only a starting computer waits or restarts.
    let starting = Path::new("/etc/initrd-release").exists();
    if starting && kexec() {
        return ExitCode::SUCCESS;
    }
    let wait = |seconds| {
        if starting {
            std::thread::sleep(Duration::from_secs(seconds));
        }
    };
    let result = (|| {
        let (id, uuid) = what.split_once(':').ok_or("Unknown snapshot")?;
        let id = id.parse().map_err(|_| "Unknown snapshot")?;
        let mut disk = Disk::open(&disk::by_uuid(uuid)?, uuid.to_owned(), None)?;
        clock::use_zone_of(&disk.system());
        if let Some(snapshot) = disk.snapshot(id) {
            show(&format!(
                "Going back to the system from {} ...",
                snapshot.info.date
            ));
            if let Some(boot) = snapshot.info.boot {
                disk.mount_boot(boot)?;
            }
        }
        restore::apply(&disk, id).inspect_err(|error| {
            // Without its modules, the old system only half works with this kernel.
            let old = restore::give_up(&disk, error);
            let modules = disk
                .system()
                .join("usr/lib/modules")
                .join(running_kernel().unwrap_or_default());
            if starting && old && !modules.is_dir() {
                show(&format!("Nothing was changed. {error}. Restarting ..."));
                wait(10);
                let _ = run("systemctl", &["--force".as_ref(), "reboot".as_ref()]);
            }
        })
    })();
    if starting {
        restore::report(
            &result
                .as_ref()
                .map_or_else(|_| "failed".into(), |left| format!("left {left}")),
        );
    }
    match result {
        Ok(_) => {
            show("");
            ExitCode::SUCCESS
        }
        Err(error) => {
            show(&format!("Going back did not work: {error}"));
            wait(5);
            ExitCode::FAILURE
        }
    }
}

/// The splash hides the console.
fn show(message: &str) {
    if !message.is_empty() {
        println!("{message}");
    }
    let _ = Command::new("plymouth")
        .arg("display-message")
        .arg(format!("--text={message}"))
        .stderr(Stdio::null())
        .status();
}

fn running_kernel() -> Result<String> {
    let text = fs::read_to_string("/proc/sys/kernel/osrelease").map_err(|e| e.to_string())?;
    Ok(text.trim().to_owned())
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn run(program: &str, arguments: &[&OsStr]) -> Result<String> {
    let output = Command::new(program)
        .args(arguments)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let message = String::from_utf8_lossy(&output.stderr);
    let reason = message
        .lines()
        .rfind(|line| !line.trim().is_empty())
        .unwrap_or("failed");
    Err(format!("{program}: {}", reason.trim_end_matches('.')))
}

/// Replace a file in one step. Only root can read it.
fn write(path: &Path, data: &[u8]) -> Result<()> {
    let result = (|| {
        let new = path.with_extension("new");
        let _ = fs::remove_file(&new);
        let mut options = File::options();
        std::os::unix::fs::OpenOptionsExt::mode(options.write(true).create_new(true), 0o600);
        let mut file = options.open(&new)?;
        file.write_all(data)?;
        file.sync_all()?;
        fs::rename(&new, path)
    })();
    result.map_err(|error: io::Error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_small_snapshot_is_no_reason() {
        let (small, large) = (Some(50 << 20), Some(3 * GIB));
        assert!(reason(&[large], 2 * GIB) && reason(&[None], 1) && reason(&[small], 1 << 20));
        assert!(reason(&[small, small], 2 * GIB));
        assert!(!reason(&[small], 2 * GIB) && !reason(&[], 1) && !reason(&[large, large], 0));
    }
}
