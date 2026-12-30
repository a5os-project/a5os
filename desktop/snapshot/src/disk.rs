//! The Btrfs layout that A5OS installs, reached through its top level. There, `@`
//! is the running system and `@snapshots` holds the older ones, so that going back
//! is an exchange of two names.
use crate::{Result, run};
use std::ffi::CString;
use std::fs::{self, File};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::ptr::null;
use std::time::{Duration, Instant};

pub const WORK: &str = "/run/a5os-snapshot";
// From linux/ext4.h.
const EXT4_IOC_CHECKPOINT: libc::c_ulong = 0x4004_662B;

pub struct Disk {
    top: PathBuf,
    /// The Btrfs filesystem, as GRUB and the initramfs find it.
    pub uuid: String,
    /// A separate /boot, which an encrypted computer has.
    pub boot: Option<Boot>,
    lock: File,
}

#[derive(Clone)]
pub struct Boot {
    pub uuid: String,
    path: PathBuf,
}

/// The running system's own disk, or None wherever snapshots make no sense: other
/// filesystems, other layouts, containers, chroots and image builds.
pub fn running() -> Result<Option<Disk>> {
    let Some((device, boot)) = devices()? else {
        return Ok(None);
    };
    let uuid = uuid(&device)?;
    let boot = match boot {
        None => None,
        Some(device) => Some(Boot {
            uuid: self::uuid(&device)?,
            path: "/boot".into(),
        }),
    };
    Disk::open(Path::new(&device), uuid, boot).map(Some)
}

/// The same question without waiting for the disk.
pub fn present() -> bool {
    matches!(devices(), Ok(Some(_)))
}

fn devices() -> Result<Option<(String, Option<String>)>> {
    let same = |a: &str, b: &str| {
        let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) else {
            return false;
        };
        (a.dev(), a.ino()) == (b.dev(), b.ino())
    };
    if !Path::new("/run/systemd/system").is_dir()
        || Path::new("/run/systemd/container").exists()
        || !same("/", "/proc/1/root")
    {
        return Ok(None);
    }
    let mounts = fs::read_to_string("/proc/self/mountinfo").map_err(|e| e.to_string())?;
    Ok(layout(&mounts))
}

/// The devices of `/` and of a separate /boot, if `/` and /.snapshots are as A5OS
/// installs them.
fn layout(mounts: &str) -> Option<(String, Option<String>)> {
    let find = |target: &str| {
        // A later line covers an earlier one at the same place.
        mounts.lines().rev().find_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let mut left = left.split(' ').skip(3);
            let (root, at) = (left.next()?, left.next()?);
            let mut right = right.split(' ');
            let (kind, device) = (right.next()?, right.next()?);
            (at == target).then(|| (kind.to_owned(), root.to_owned(), device.to_owned()))
        })
    };
    let (kind, root, device) = find("/")?;
    let (_, snapshots, other) = find("/.snapshots")?;
    if (kind.as_str(), root.as_str(), snapshots.as_str()) != ("btrfs", "/@", "/@snapshots")
        || device != other
    {
        return None;
    }
    Some((device, find("/boot").map(|(_, _, device)| device)))
}

fn uuid(device: &str) -> Result<String> {
    let real = fs::canonicalize(device).map_err(|e| format!("{device}: {e}"))?;
    let links = fs::read_dir("/dev/disk/by-uuid").map_err(|e| e.to_string())?;
    links
        .flatten()
        .find(|link| fs::canonicalize(link.path()).is_ok_and(|path| path == real))
        .and_then(|link| link.file_name().into_string().ok())
        .ok_or_else(|| format!("{device} has no UUID"))
}

/// Wait for a device that the kernel may still be finding.
pub fn by_uuid(uuid: &str) -> Result<PathBuf> {
    let link = Path::new("/dev/disk/by-uuid").join(uuid);
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Ok(path) = fs::canonicalize(&link) {
            return Ok(path);
        }
        if Instant::now() > end {
            return Err(format!("The disk {uuid} is missing"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn mount(device: &Path, target: &Path, kind: &str, options: &str) -> Result<()> {
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    let text = |value: &std::ffi::OsStr| CString::new(value.as_bytes()).map_err(|e| e.to_string());
    let (source, path) = (text(device.as_os_str())?, text(target.as_os_str())?);
    let (kind, data) = (text(kind.as_ref())?, text(options.as_ref())?);
    // SAFETY: all pointers are valid, terminated strings for the length of the call.
    let failed = unsafe {
        libc::mount(
            source.as_ptr(),
            path.as_ptr(),
            kind.as_ptr(),
            0,
            data.as_ptr().cast(),
        )
    } != 0;
    if failed {
        return Err(format!(
            "Cannot mount {}: {}",
            device.display(),
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

impl Drop for Disk {
    /// The mounts would end with the process. A command that asks a question opens the
    /// disk twice, and must not hold it while it waits.
    fn drop(&mut self) {
        for name in [c"/run/a5os-snapshot/boot", c"/run/a5os-snapshot/top"] {
            // SAFETY: the name is a terminated literal. Nothing may be mounted there.
            unsafe { libc::umount2(name.as_ptr(), libc::MNT_DETACH) };
        }
    }
}

impl Disk {
    /// Mount the top level where only this process sees it.
    pub fn open(device: &Path, uuid: String, boot: Option<Boot>) -> Result<Self> {
        let work = Path::new(WORK);
        fs::create_dir_all(work).map_err(|e| e.to_string())?;
        fs::set_permissions(work, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
        let lock = File::create(work.join("lock")).map_err(|e| e.to_string())?;
        lock.lock().map_err(|e| e.to_string())?;
        // SAFETY: plain system calls without memory arguments, or with literals.
        let private = unsafe {
            libc::unshare(libc::CLONE_NEWNS) == 0
                && libc::mount(
                    null(),
                    c"/".as_ptr(),
                    null(),
                    libc::MS_REC | libc::MS_PRIVATE,
                    null(),
                ) == 0
        };
        if !private {
            return Err(io::Error::last_os_error().to_string());
        }
        let top = work.join("top");
        mount(device, &top, "btrfs", "subvolid=5")?;
        let disk = Self {
            top,
            uuid,
            boot,
            lock,
        };
        if !disk.system().is_dir() || !disk.snapshots().is_dir() {
            return Err("The disk does not have the A5OS layout".into());
        }
        // Old systems hold old password hashes and old programs with their faults.
        fs::set_permissions(disk.snapshots(), fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
        Ok(disk)
    }

    /// Let others use the disk while this waits for something slow.
    pub fn unlocked<T>(&self, wait: impl FnOnce() -> T) -> Result<T> {
        self.lock.unlock().map_err(|e| e.to_string())?;
        let result = wait();
        self.lock.lock().map_err(|e| e.to_string())?;
        Ok(result)
    }

    /// For the initramfs, which has nothing but the top level mounted.
    pub fn mount_boot(&mut self, uuid: String) -> Result<()> {
        let path = Path::new(WORK).join("boot");
        mount(&by_uuid(&uuid)?, &path, "ext4", "")?;
        self.boot = Some(Boot { uuid, path });
        Ok(())
    }

    pub fn system(&self) -> PathBuf {
        self.top.join("@")
    }

    pub fn snapshots(&self) -> PathBuf {
        self.top.join("@snapshots")
    }

    pub fn top(&self) -> &Path {
        &self.top
    }

    /// The kernels and the boot menu of the system that starts now.
    pub fn boot_path(&self) -> PathBuf {
        self.boot
            .as_ref()
            .map_or_else(|| self.system().join("boot"), |boot| boot.path.clone())
    }

    /// Make everything so far survive a power cut, also for GRUB. It reads ext4 without
    /// its journal, so a plain sync is not enough there. Freezing the filesystem would
    /// do as well, but it stays frozen if this program ends in between.
    pub fn flush(&self) -> Result<()> {
        sync(&self.top)?;
        if let Some(boot) = &self.boot {
            sync(&boot.path)?;
            let file = File::open(&boot.path).map_err(|e| e.to_string())?;
            let flags: u32 = 0;
            // SAFETY: the file is open, and the flags are valid for the call.
            if unsafe { libc::ioctl(file.as_raw_fd(), EXT4_IOC_CHECKPOINT, &raw const flags) } != 0
            {
                return Err(format!("/boot: {}", io::Error::last_os_error()));
            }
        }
        Ok(())
    }
}

/// Exchange two subvolumes. Btrfs does this in one transaction, so there is always
/// exactly one `@`, the old or the new one.
pub fn exchange(a: &Path, b: &Path) -> Result<()> {
    let text = |path: &Path| CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string());
    let (from, to) = (text(a)?, text(b)?);
    let here = libc::AT_FDCWD;
    // SAFETY: both pointers are valid, terminated strings for the length of the call.
    if unsafe {
        libc::renameat2(
            here,
            from.as_ptr(),
            here,
            to.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    } != 0
    {
        return Err(format!(
            "Cannot exchange the systems: {}",
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

fn sync(path: &Path) -> Result<()> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    // SAFETY: the file is open.
    if unsafe { libc::syncfs(file.as_raw_fd()) } != 0 {
        return Err(format!(
            "{}: {}",
            path.display(),
            io::Error::last_os_error()
        ));
    }
    Ok(())
}

/// Total and available bytes. Btrfs reports nothing available once its own
/// bookkeeping has no room left, which is the state to stay away from.
pub fn space(path: &Path) -> Result<(u64, u64)> {
    let name = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: statvfs fills the zeroed structure. The name is valid and terminated.
    let data = unsafe {
        let mut data: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(name.as_ptr(), &raw mut data) != 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        data
    };
    Ok((data.f_blocks * data.f_frsize, data.f_bavail * data.f_frsize))
}

pub fn btrfs(arguments: &[&std::ffi::OsStr]) -> Result<String> {
    run("btrfs", arguments)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: &str =
        "28 1 0:26 /@ / rw,relatime shared:1 - btrfs /dev/vda2 rw,subvolid=256,subvol=/@
40 28 0:26 /@snapshots /.snapshots rw shared:2 - btrfs /dev/vda2 rw,subvol=/@snapshots
41 28 0:26 /@home /home rw shared:3 - btrfs /dev/vda2 rw
42 28 254:1 / /boot/efi rw shared:4 - vfat /dev/vda1 rw
";

    #[test]
    fn only_the_installed_layout_counts() {
        assert_eq!(layout(PLAIN), Some(("/dev/vda2".into(), None)));
        let boot = "43 28 254:2 / /boot rw shared:5 - ext4 /dev/vda2 rw\n";
        let encrypted = PLAIN.replace("/dev/vda2", "/dev/mapper/a5os-root") + boot;
        let expected = ("/dev/mapper/a5os-root".into(), Some("/dev/vda2".into()));
        assert_eq!(layout(&encrypted), Some(expected));
        for (from, to) in [
            (
                "- btrfs /dev/vda2 rw,subvolid=256",
                "- ext4 /dev/vda2 rw,subvolid=256",
            ),
            ("/@ / ", "/ / "),
            ("/@snapshots /.snapshots", "/@snapshots /mnt"),
            ("/@snapshots /.snapshots", "/ /.snapshots"),
            ("/@ / ", "/@snapshots/3/root / "),
            (
                "- btrfs /dev/vda2 rw,subvol=/@snapshots",
                "- btrfs /dev/vdb rw",
            ),
        ] {
            let changed = PLAIN.replace(from, to);
            assert_ne!(changed, PLAIN);
            assert_eq!(layout(&changed), None, "{to}");
        }
    }
}
