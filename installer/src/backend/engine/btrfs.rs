//! The Btrfs layout of every installation. Snapshots and their restoration
//! depend on these names, and installed computers cannot change them later.
//! All five subvolumes sit directly under the top level, which stays the
//! default subvolume. A restore replaces @ by renaming, so nothing may refer
//! to a subvolume by its number.
use super::{Engine, RUNTIME, TARGET, output};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::os::unix::fs::PermissionsExt;

const SUBVOLUMES: [(&str, &str); 5] = [
    ("@", "/"),
    ("@home", "/home"),
    ("@log", "/var/log"),
    ("@flatpak", "/var/lib/flatpak"),
    (SNAPSHOTS, "/.snapshots"),
];
const SNAPSHOTS: &str = "@snapshots";
// The kernel turns on asynchronous discard by itself where the disk has it.
const OPTIONS: &str = "noatime,compress=zstd:1";
const ROOT_FLAG: &str = "rootflags=subvol=@";

/// Btrfs checks itself while it runs. There is nothing for fsck to do.
pub(super) fn fstab(id: &str) -> String {
    SUBVOLUMES
        .iter()
        .map(|(name, place)| format!("UUID={id} {place} btrfs {OPTIONS},subvol=/{name} 0 0\n"))
        .collect()
}

/// Every Linux entry has to find @, also the one for recovery mode. Without
/// a separate /boot the entries have to name this filesystem as well.
pub(super) fn starts_from(menu: &str, id: Option<&str>) -> bool {
    let root = id.map(|id| format!("root=UUID={id}"));
    let mut entries = menu
        .lines()
        .map(|line| line.split_ascii_whitespace().collect::<Vec<_>>())
        .filter(|words| words.first() == Some(&"linux"))
        .peekable();
    entries.peek().is_some()
        && entries.all(|words| {
            words.contains(&ROOT_FLAG) && root.as_deref().is_none_or(|root| words.contains(&root))
        })
}

// A subvolume inside @ would be empty in every snapshot of the system. The
// packages that setup installs may have left a snapshot in its own place.
fn exact(list: &str) -> bool {
    let snapshot = format!(" path {SNAPSHOTS}/");
    let mut found: Vec<_> = list
        .lines()
        .filter(|line| !line.contains(&snapshot))
        .map(|line| line.split_once(" top level 5 path ").map(|(_, path)| path))
        .collect();
    let mut wanted: Vec<_> = SUBVOLUMES.iter().map(|(name, _)| Some(*name)).collect();
    found.sort_unstable();
    wanted.sort_unstable();
    found == wanted
}

impl Engine {
    /// Create an empty filesystem for a desktop that is unpacked file by file.
    pub(super) fn format(&mut self, device: &str) -> Result<()> {
        self.run("mkfs.btrfs", &["--quiet", "--force", device], None)?;
        let top = format!("{RUNTIME}/top");
        self.mount(&["-t", "btrfs", device], &top)?;
        for (name, _) in SUBVOLUMES {
            let path = format!("{top}/{name}");
            self.run("btrfs", &["subvolume", "create", &path], None)?;
        }
        fs::set_permissions(
            format!("{top}/{SNAPSHOTS}"),
            fs::Permissions::from_mode(0o700),
        )?;
        self.run("umount", &[&top], None)?;
        self.mounted.pop();
        Ok(())
    }

    /// Give a restored image an identity of its own. This rewrites only the
    /// superblocks. The original stays inside as the metadata UUID.
    pub(super) fn identify(&self, device: &str) -> Result<()> {
        self.run("btrfstune", &["-m", device], None)
    }

    /// Mount the system like its own fstab does. New files are compressed from
    /// the start.
    pub(super) fn mount_system(&mut self, device: &str) -> Result<()> {
        for (name, place) in SUBVOLUMES {
            let options = format!("{OPTIONS},subvol=/{name}");
            let place = format!("{TARGET}{}", place.trim_end_matches('/'));
            self.mount(&["-t", "btrfs", "-o", &options, device], &place)?;
        }
        Ok(())
    }

    /// Grow a restored image to its partition. The next commit also writes the
    /// spare superblocks that now fit, over any from an earlier filesystem.
    pub(super) fn grow(&self) -> Result<()> {
        self.run("btrfs", &["filesystem", "resize", "max", TARGET], None)
    }

    /// The layout as it is on the disk, after everything has been installed.
    pub(super) fn check_layout(&self) -> Result<()> {
        ensure!(
            exact(&output("btrfs", &["subvolume", "list", TARGET])?),
            "Unexpected subvolumes on the installed system."
        );
        ensure!(
            output("btrfs", &["subvolume", "get-default", TARGET])?.starts_with("ID 5 "),
            "Unexpected default subvolume."
        );
        let mode = fs::metadata(format!("{TARGET}/.snapshots"))
            .context("Missing place for snapshots.")?
            .permissions()
            .mode();
        ensure!(mode & 0o7777 == 0o700, "Snapshots must stay private.");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    #[test]
    fn mounts_every_subvolume_by_name() {
        assert_eq!(
            fstab(ID),
            "\
UUID=11111111-2222-3333-4444-555555555555 / btrfs noatime,compress=zstd:1,subvol=/@ 0 0
UUID=11111111-2222-3333-4444-555555555555 /home btrfs noatime,compress=zstd:1,subvol=/@home 0 0
UUID=11111111-2222-3333-4444-555555555555 /var/log btrfs noatime,compress=zstd:1,subvol=/@log 0 0
UUID=11111111-2222-3333-4444-555555555555 /var/lib/flatpak btrfs noatime,compress=zstd:1,subvol=/@flatpak 0 0
UUID=11111111-2222-3333-4444-555555555555 /.snapshots btrfs noatime,compress=zstd:1,subvol=/@snapshots 0 0
"
        );
    }

    #[test]
    fn every_boot_entry_has_to_find_the_system() {
        let plain = format!(
            "menuentry 'A5OS' {{\n\tinsmod btrfs\n\tlinux\t/@/boot/vmlinuz-7 root=UUID={ID} ro rootflags=subvol=@ quiet splash\n}}\n"
        );
        let recovery = plain.replace("quiet splash", "nomodeset dis_ucode_ldr");
        let menu = format!("{plain}{recovery}");
        assert!(starts_from(&menu, Some(ID)));
        assert!(starts_from(&menu, None));
        assert!(!starts_from("menuentry 'Firmware' {\n\tfwsetup\n}\n", None));
        for (from, to) in [
            (" rootflags=subvol=@ nomodeset", " nomodeset"),
            ("subvol=@ nomodeset", "subvol=@home nomodeset"),
            ("subvol=@ nomodeset", "subvolid=256 nomodeset"),
        ] {
            let bad = menu.replace(from, to);
            assert_ne!(bad, menu);
            assert!(!starts_from(&bad, Some(ID)) && !starts_from(&bad, None));
        }
        let device = menu.replacen(&format!("UUID={ID}"), "/dev/vda2", 1);
        assert!(!starts_from(&device, Some(ID)));
        // The kernel command line of an encrypted disk names the container.
        assert!(starts_from(&device, None));
    }

    #[test]
    fn nested_missing_and_extra_subvolumes_are_noticed() {
        let list = "\
ID 256 gen 12 top level 5 path @
ID 257 gen 9 top level 5 path @home
ID 258 gen 11 top level 5 path @log
ID 259 gen 9 top level 5 path @flatpak
ID 260 gen 9 top level 5 path @snapshots";
        assert!(exact(list));
        assert!(!exact(""));
        assert!(exact(&format!(
            "{list}\nID 261 gen 12 top level 260 path @snapshots/1"
        )));
        for bad in [
            list.replace("\nID 260 gen 9 top level 5 path @snapshots", ""),
            list.replace("@flatpak", "@other"),
            format!("{list}\nID 261 gen 12 top level 256 path @/var/lib/machines"),
            format!("{list}\nID 261 gen 12 top level 5 path @old"),
            format!("{list}\nID 261 gen 12 top level 5 path @snapshots-old"),
        ] {
            assert!(!exact(&bad), "{bad}");
        }
    }
}
