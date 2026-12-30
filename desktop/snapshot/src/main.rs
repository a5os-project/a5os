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
mod restore;
mod store;

use disk::Disk;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use store::{Kind, Snapshot};

type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "Usage: a5os-snapshot list               Show the snapshots of the system
       a5os-snapshot create [NAME]      Take one now. It stays until you delete it
       a5os-snapshot restore NUMBER     Go back to one. The computer restarts
       a5os-snapshot keep NUMBER        Never delete this one automatically
       a5os-snapshot delete NUMBER

APT takes a snapshot before it changes packages. Your files in /home, logs and
Flatpak apps are not part of it. Add --yes to skip the question.";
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
        ["apply"] => return apply(&asked()),
        ["apply", what] => return apply(what),
        ["prune"] => quietly(|disk| disk.prune(0)),
        ["settle"] => quietly(restore::settle),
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
fn quietly(action: fn(&Disk) -> Result<()>) -> Result<()> {
    if !tools() {
        return Ok(());
    }
    disk::running()?.as_ref().map_or(Ok(()), action)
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
        let kept = if info.kind == Kind::Made || info.keep {
            " (kept)"
        } else {
            ""
        };
        println!("{id:>4}  {:<26} {}{kept}", info.date, info.text);
    }
    let failed = disk.snapshots().join("failed");
    if let Ok(reason) = fs::read_to_string(&failed) {
        println!(
            "\nGoing back did not work, and nothing was changed.\n{}",
            reason.trim()
        );
        let _ = fs::remove_file(failed);
    }
    Ok(())
}

fn create(name: &str) -> Result<()> {
    if apt::busy() {
        return Err("Packages are being installed. Try again when that is finished".into());
    }
    let id = open_with_tools()?.create(Kind::Made, name, 0, &running_kernel()?)?;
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
    let snapshot = find(&open_with_tools()?, id)?;
    if !ask(
        &format!(
            "Delete snapshot {id} from {}, {}?",
            snapshot.info.date, snapshot.info.text
        ),
        yes,
    ) {
        return Ok(());
    }
    let disk = open()?;
    disk.remove(&[find(&disk, id)?.id])?;
    println!("Snapshot {id} is deleted.");
    Ok(())
}

fn go_back(id: &str, yes: bool) -> Result<()> {
    let disk = open()?;
    let snapshot = find(&disk, id)?;
    let menu = fs::read_to_string(disk.boot_path().join("grub/grub.cfg")).unwrap_or_default();
    if !menu.contains("a5os_snapshots") {
        return Err("The boot menu does not know about snapshots. Run: sudo update-grub".into());
    }
    drop(disk);
    println!(
        "Go back to the system from {}?\n\n  \
         Programs, updates, settings for the whole computer and data of services,\n  \
         such as databases, become what they were.\n  \
         Your files in /home, logs and Flatpak apps stay as they are now.\n  \
         So do accounts, passwords, saved networks and Bluetooth devices.\n  \
         The present system is kept as a snapshot, so you can return to it.\n",
        snapshot.info.date
    );
    if !ask(
        "The computer restarts for this. Save your work first. Continue?",
        yes,
    ) {
        println!("Nothing was changed.");
        return Ok(());
    }
    let disk = open()?;
    let snapshot = find(&disk, id)?;
    disk.write_pending(snapshot.id, &snapshot.info)?;
    disk.flush()?;
    drop(disk);
    run("systemctl", &["reboot".as_ref()]).map(drop)
}

/// What the boot menu put on the kernel command line, as NUMBER:UUID.
fn asked() -> String {
    let line = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let what = line
        .split_whitespace()
        .find_map(|word| word.strip_prefix("a5os.snapshot="));
    what.unwrap_or_default().to_owned()
}

/// In the initramfs, before the system is mounted.
fn apply(what: &str) -> ExitCode {
    // Tests run this on other disks. Only a starting computer waits or restarts.
    let starting = Path::new("/etc/initrd-release").exists();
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
    match result {
        Ok(()) => {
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
