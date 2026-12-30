//! What GRUB needs to start an older system: its kernel, its initramfs and a menu.
//! The menu lies next to the snapshots, not in `@`. An old grub.cfg therefore shows
//! the current list, and a new snapshot does not have to rebuild grub.cfg.
use crate::disk::Disk;
use crate::store::{Info, Snapshot};
use crate::{Result, write};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

const KERNEL_FILES: [&str; 4] = ["vmlinuz-", "initrd.img-", "config-", "System.map-"];
/// On a separate /boot. Without one, everything lies in `@snapshots`.
const FOLDER: &str = "a5os-snapshots";

/// The first normal entry for `kernel`, or for the kernel that starts by itself.
/// Returns the kernel with its arguments, exactly as grub-mkconfig wrote them.
fn entry(menu: &str, kernel: Option<&str>) -> Option<(String, String)> {
    let mut recovery = false;
    menu.lines().map(str::trim).find_map(|line| {
        if line.starts_with("menuentry ") {
            recovery = line.contains("(recovery mode)");
        }
        let (command, rest) = line.split_once([' ', '\t'])?;
        if command != "linux" || recovery {
            return None;
        }
        let (image, arguments) = rest.trim_start().split_once([' ', '\t'])?;
        let version = image.rsplit_once("/vmlinuz-")?.1;
        (kernel.is_none() || kernel == Some(version))
            .then(|| (version.to_owned(), arguments.trim().to_owned()))
    })
}

/// The kernel to go back with. The running one has proved that it starts.
pub fn kernel(boot: &Path, running: Option<&str>) -> Result<(String, String)> {
    let menu =
        fs::read_to_string(boot.join("grub/grub.cfg")).map_err(|e| format!("grub.cfg: {e}"))?;
    let complete = |found: &(String, String)| {
        ["vmlinuz-", "initrd.img-"]
            .iter()
            .all(|kind| boot.join(format!("{kind}{}", found.0)).is_file())
    };
    running
        .and_then(|version| entry(&menu, Some(version)))
        .filter(complete)
        .or_else(|| entry(&menu, None).filter(complete))
        .ok_or_else(|| "The boot menu names no complete kernel".into())
}

fn kernel_files(folder: &Path) -> Result<Vec<String>> {
    let entries = fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let mut names: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| KERNEL_FILES.iter().any(|kind| name.starts_with(kind)))
        // Leftovers of an interrupted update, such as initrd.img-7.3.11.tmp.
        .filter(|name| {
            ![".tmp", ".dpkg-new", ".dpkg-bak", ".a5os-new"]
                .iter()
                .any(|end| name.ends_with(end))
        })
        .collect();
    names.sort();
    Ok(names)
}

/// Debian copies a rebuilt kernel into the file that is there, so a second name would
/// change with it. dracut writes a new file instead, and those are the large ones.
fn duplicate(from: &Path, to: &Path) -> io::Result<()> {
    if from
        .file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"initrd.img-"))
    {
        return fs::hard_link(from, to);
    }
    fs::copy(from, to)?;
    let file = File::options().write(true).open(to)?;
    file.set_modified(fs::metadata(from)?.modified()?)?;
    file.sync_all()
}

fn same(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

impl Disk {
    /// Where the menu and, on a separate /boot, the kernels of the snapshots are.
    pub fn menu_folder(&self) -> PathBuf {
        if self.boot.is_some() {
            self.boot_path().join(FOLDER)
        } else {
            self.snapshots()
        }
    }

    /// Save the kernels that belong to a snapshot, next to those of the others.
    pub fn save_boot(&self, id: u32) -> Result<()> {
        if self.boot.is_none() {
            return Ok(());
        }
        let (boot, folder) = (self.boot_path(), self.menu_folder().join(id.to_string()));
        self.drop_boot(id)?;
        let failed = |e: io::Error| format!("Cannot save the kernels: {e}");
        fs::create_dir_all(&folder).map_err(failed)?;
        let others: Vec<_> = self
            .list()
            .iter()
            .map(|s| self.menu_folder().join(s.id.to_string()))
            .collect();
        for name in kernel_files(&boot)? {
            let same = others
                .iter()
                .map(|other| other.join(&name))
                .find(|other| same(other, &boot.join(&name)));
            match same {
                Some(other) => fs::hard_link(other, folder.join(&name)),
                None => duplicate(&boot.join(&name), &folder.join(&name)),
            }
            .map_err(failed)?;
        }
        fs::copy(boot.join("grub/grub.cfg"), folder.join("grub.cfg")).map_err(failed)?;
        Ok(())
    }

    pub fn drop_boot(&self, id: u32) -> Result<()> {
        let folder = self.menu_folder().join(id.to_string());
        if self.boot.is_some() && folder.exists() {
            fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        Ok(())
    }

    /// Give a separate /boot the kernels and the menu of a snapshot. The menu changes
    /// between adding and removing kernels, so it never names a missing one.
    pub fn restore_boot(&self, id: u32) -> Result<()> {
        if self.boot.is_none() {
            return Ok(());
        }
        let (boot, folder) = (self.boot_path(), self.menu_folder().join(id.to_string()));
        let failed = |e: io::Error| format!("Cannot restore the kernels: {e}");
        let wanted = kernel_files(&folder)?;
        for name in &wanted {
            let new = boot.join(format!("{name}.a5os-new"));
            let _ = fs::remove_file(&new);
            duplicate(&folder.join(name), &new).map_err(failed)?;
            fs::rename(&new, boot.join(name)).map_err(failed)?;
            // Renaming a file to another name of the same file does nothing.
            let _ = fs::remove_file(&new);
        }
        self.flush()?;
        write(
            &boot.join("grub/grub.cfg"),
            &fs::read(folder.join("grub.cfg")).map_err(failed)?,
        )?;
        self.flush()?;
        let wanted: HashSet<_> = wanted.into_iter().collect();
        for name in kernel_files(&boot)?
            .into_iter()
            .filter(|name| !wanted.contains(name))
        {
            fs::remove_file(boot.join(name)).map_err(failed)?;
        }
        Ok(())
    }

    fn start(&self, id: u32, info: &Info) -> String {
        let (uuid, folder) = match &self.boot {
            Some(boot) => (&boot.uuid, format!("/{FOLDER}/{id}")),
            None => (&self.uuid, format!("/@snapshots/{id}/root/boot")),
        };
        let Info {
            kernel, arguments, ..
        } = info;
        format!(
            "  insmod all_video\n  insmod gzio\n  insmod part_gpt\n  insmod btrfs\n  insmod ext2\n  \
             set gfxpayload=keep\n  search --no-floppy --fs-uuid --set=root {uuid}\n  \
             echo 'Going back ...'\n  \
             linux {folder}/vmlinuz-{kernel} {arguments} a5os.snapshot={id}:{}\n  \
             initrd {folder}/initrd.img-{kernel}\n",
            self.uuid
        )
    }

    /// Two steps, and the first choice changes nothing. Pressing Enter by mistake
    /// never replaces the system.
    pub fn write_menu(&self, snapshots: &[Snapshot]) -> Result<()> {
        let mut text = String::from("# Written by a5os-snapshot, which replaces any change.\n");
        if !snapshots.is_empty() {
            text += "submenu 'Go back to an earlier system' --id a5os-snapshots {\n";
            for Snapshot { id, info } in snapshots {
                text += &format!(
                    "submenu '{}, {}' {{\n\
                     menuentry 'Cancel' {{\n  configfile $prefix/grub.cfg\n}}\n\
                     menuentry 'Go back to {}. Your files, logs and Flatpak apps stay' {{\n{}}}\n}}\n",
                    info.date,
                    plain(&info.text),
                    info.date,
                    self.start(*id, info)
                );
            }
            text += "}\n";
        }
        fs::create_dir_all(self.menu_folder()).map_err(|e| e.to_string())?;
        write(&self.menu_folder().join("menu.cfg"), text.as_bytes())
    }

    /// Start with this snapshot next time. The same entry finishes the work after a
    /// power cut, so it stays until everything is done.
    pub fn write_pending(&self, id: u32, info: &Info) -> Result<()> {
        let text = format!(
            "# Written by a5os-snapshot, which removes it when the work is done.\n\
             menuentry 'Go back to the system from {}' --id a5os-snapshot-pending {{\n{}}}\n\
             set default=a5os-snapshot-pending\nset timeout_style=menu\nset timeout=5\n",
            info.date,
            self.start(id, info)
        );
        fs::create_dir_all(self.menu_folder()).map_err(|e| e.to_string())?;
        write(&self.pending(), text.as_bytes())
    }

    pub fn pending(&self) -> PathBuf {
        self.menu_folder().join("pending.cfg")
    }
}

/// Names can hold anything. A GRUB title cannot, and its font lacks many letters.
fn plain(text: &str) -> String {
    let safe = |c: char| c.is_ascii_alphanumeric() || " .,:;()+-_/".contains(c);
    text.chars()
        .map(|c| if safe(c) { c } else { ' ' })
        .take(60)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kernel_written_in_place_does_not_change_the_saved_one() {
        let folder = std::env::temp_dir().join(format!("a5os-snapshot-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for (name, content) in [("vmlinuz-7", "old"), ("initrd.img-7", "new")] {
            let (live, saved) = (folder.join(name), folder.join(format!("{name}.saved")));
            fs::write(&live, "old").unwrap();
            duplicate(&live, &saved).unwrap();
            assert!(same(&live, &saved));
            fs::write(&live, "new").unwrap();
            assert_eq!(fs::read_to_string(&saved).unwrap(), content);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    const MENU: &str = "
menuentry 'A5OS GNU/Linux' --class a5os {
\tsearch --no-floppy --fs-uuid --set=root 1234
\techo\t'Loading Linux 7.4-amd64 ...'
\tlinux\t/@/boot/vmlinuz-7.4-amd64 root=UUID=1234 ro rootflags=subvol=@  quiet splash
\tinitrd\t/@/boot/initrd.img-7.4-amd64
}
submenu 'Advanced options for A5OS GNU/Linux' {
\tmenuentry 'A5OS GNU/Linux, with Linux 7.4-amd64 (recovery mode)' {
\t\tlinux\t/@/boot/vmlinuz-7.4-amd64 root=UUID=1234 ro rootflags=subvol=@ nomodeset
\t}
\tmenuentry 'A5OS GNU/Linux, with Linux 7.3-amd64 (recovery mode)' {
\t\tlinux\t/@/boot/vmlinuz-7.3-amd64 root=UUID=1234 ro rootflags=subvol=@ nomodeset
\t}
\tmenuentry 'A5OS GNU/Linux, with Linux 7.3-amd64' {
\t\tlinux\t/@/boot/vmlinuz-7.3-amd64 root=UUID=1234 ro rootflags=subvol=@  quiet splash
\t}
}";

    #[test]
    fn the_running_kernel_starts_without_recovery_options() {
        let arguments = "root=UUID=1234 ro rootflags=subvol=@  quiet splash".to_owned();
        assert_eq!(
            entry(MENU, Some("7.3-amd64")),
            Some(("7.3-amd64".into(), arguments.clone()))
        );
        assert_eq!(entry(MENU, None), Some(("7.4-amd64".into(), arguments)));
        assert_eq!(entry(MENU, Some("7.2-amd64")), None);
        assert_eq!(entry("linux\t(hd0)/vmlinuz\n", None), None);
    }

    #[test]
    fn titles_cannot_leave_their_quotes() {
        assert_eq!(
            plain("Mira's } test\n$(x) `é` \"q\""),
            "Mira s   test  (x)      q"
        );
        assert_eq!(plain(&"x".repeat(200)).len(), 60);
    }
}
