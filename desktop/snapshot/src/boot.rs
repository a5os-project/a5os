//! What GRUB needs to start an older system: its kernel, its initramfs and a menu.
//! The menu lies next to the snapshots, not in `@`. An old grub.cfg therefore shows
//! the current list, and a new snapshot does not have to rebuild grub.cfg.
use crate::disk::Disk;
use crate::store::{GIB, Info, Snapshot};
use crate::{Result, disk, restore, run, write};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

const KERNEL_FILES: [&str; 4] = ["vmlinuz-", "initrd.img-", "config-", "System.map-"];
/// On a separate /boot. Without one, everything lies in `@snapshots`.
const FOLDER: &str = "a5os-snapshots";
/// Outside the home folders. People keep files there too.
pub const FOLDERS: &str = "/srv, /opt, /root and /var";

/// The part of the initramfs that goes back. See 71a5os-snapshot.
const MODULE: &str = "a5os-snapshot-restore.service";

/// The normal entries of a boot menu, in their order. Each is a kernel with its
/// arguments, exactly as grub-mkconfig wrote them.
fn entries(menu: &str) -> Vec<(String, String)> {
    let mut recovery = false;
    let mut found: Vec<(String, String)> = Vec::new();
    for line in menu.lines().map(str::trim) {
        if line.starts_with("menuentry ") {
            recovery = line.contains("(recovery mode)");
        }
        let entry = (|| {
            let (command, rest) = line.split_once([' ', '\t'])?;
            let (image, arguments) = rest.trim_start().split_once([' ', '\t'])?;
            let version = image.rsplit_once("/vmlinuz-")?.1;
            (command == "linux" && !recovery)
                .then(|| (version.to_owned(), arguments.trim().to_owned()))
        })();
        if let Some(entry) = entry.filter(|new| found.iter().all(|old| old.0 != new.0)) {
            found.push(entry);
        }
    }
    found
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
    let image = from
        .file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"initrd.img-"));
    // On another disk there is no second name.
    if image && fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    let file = File::options().write(true).open(to)?;
    file.set_modified(fs::metadata(from)?.modified()?)?;
    file.sync_all()
}

fn size(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let sizes = entries.filter_map(|entry| entry.metadata().ok());
    sizes.map(|data| data.len()).sum()
}

fn same(a: &Path, b: &Path) -> bool {
    let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) else {
        return false;
    };
    a.len() == b.len() && a.modified().ok() == b.modified().ok()
}

/// Fill a new folder with kernels and their menu. If one of the other folders has the same
/// file, that one gets a second name, because saved kernels never change.
fn save_kernels(from: &Path, menu: &Path, to: &Path, others: &[PathBuf]) -> Result<()> {
    let copy = || -> io::Result<()> {
        fs::create_dir_all(to)?;
        for name in kernel_files(from).map_err(io::Error::other)? {
            let (source, target) = (from.join(&name), to.join(&name));
            let mut same = others.iter().map(|other| other.join(&name));
            match same.find(|other| self::same(other, &source)) {
                Some(other) => fs::hard_link(other, target)?,
                None => duplicate(&source, &target)?,
            }
        }
        fs::copy(menu, to.join("grub.cfg")).map(drop)
    };
    copy().map_err(|error| {
        let _ = fs::remove_dir_all(to);
        format!("Cannot save the kernels: {error}")
    })
}

impl Disk {
    /// The kernel to go back with. The running one has proved that it starts. Its
    /// startup image must be able to do the work, or choosing the entry does nothing.
    pub fn kernel(&self, running: Option<&str>) -> Result<(String, String)> {
        let boot = self.boot_path();
        let menu =
            fs::read_to_string(boot.join("grub/grub.cfg")).map_err(|e| format!("grub.cfg: {e}"))?;
        let mut found = entries(&menu);
        // Stable, so all others keep the order of the menu.
        found.sort_by_key(|entry| Some(entry.0.as_str()) != running);
        found.retain(|(version, _)| {
            ["vmlinuz-", "initrd.img-"]
                .iter()
                .all(|kind| boot.join(format!("{kind}{version}")).is_file())
        });
        if found.is_empty() {
            return Err("The boot menu names no complete kernel".into());
        }
        found.into_iter().find(|(version, _)| self.capable(version) != Some(false)).ok_or_else(|| {
            "No startup image can go back to a snapshot yet. Run: sudo update-initramfs -u -k all".into()
        })
    }

    /// Whether the startup image of a kernel can go back. Reading it takes a second or
    /// more, so remember the answer. None if nothing here can read one.
    pub fn capable(&self, version: &str) -> Option<bool> {
        let image = self.boot_path().join(format!("initrd.img-{version}"));
        let data = fs::metadata(&image).ok()?;
        let changed = data.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        let key = format!("{version} {} {}", data.len(), changed.as_nanos());
        let file = self.snapshots().join("images");
        let known = fs::read_to_string(&file).unwrap_or_default();
        if let Some(answer) = known.lines().find_map(|line| line.strip_prefix(&key)) {
            return Some(answer == " yes");
        }
        let answer = run("lsinitrd", &[image.as_os_str()]).ok()?.contains(MODULE);
        let others = known
            .lines()
            .filter(|line| line.split(' ').next() != Some(version));
        let text: String = others.map(|line| format!("{line}\n")).collect();
        let _ = write(
            &file,
            format!("{text}{key} {}\n", if answer { "yes" } else { "no" }).as_bytes(),
        );
        Some(answer)
    }

    /// Kernels whose startup image was built before this program existed, or not at all.
    pub fn old_images(&self) -> Result<Vec<String>> {
        let names = kernel_files(&self.boot_path())?;
        let kernels = names
            .iter()
            .filter_map(|name| name.strip_prefix("vmlinuz-"));
        Ok(kernels
            .filter(|kernel| self.system().join("usr/lib/modules").join(kernel).is_dir())
            .filter(|kernel| {
                !names.contains(&format!("initrd.img-{kernel}"))
                    || self.capable(kernel) == Some(false)
            })
            .map(str::to_owned)
            .collect())
    }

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
        let (boot, folder) = (self.boot_path(), self.saved(id));
        self.drop_boot(id)?;
        save_kernels(
            &boot,
            &boot.join("grub/grub.cfg"),
            &folder,
            &self.each(|id| self.saved(id)),
        )
    }

    fn each(&self, folder: impl Fn(u32) -> PathBuf) -> Vec<PathBuf> {
        self.list().iter().map(|s| folder(s.id)).collect()
    }

    /// The kernels of a snapshot on a separate /boot.
    fn saved(&self, id: u32) -> PathBuf {
        self.menu_folder().join(id.to_string())
    }

    /// Where they are instead if /boot had no room. This folder is only there when it is
    /// complete, and then it counts, whatever /boot has.
    fn moved(&self, id: u32) -> PathBuf {
        self.folder(id).join("boot")
    }

    /// Whether the boot menu can start a snapshot.
    pub fn startable(&self, id: u32) -> bool {
        !self.moved(id).exists()
    }

    /// Whether /boot has startup images that only snapshots use. Those are the large files.
    pub fn takes_room(&self, id: u32) -> bool {
        let (boot, saved) = (self.boot_path(), self.saved(id));
        let names = kernel_files(&saved).unwrap_or_default();
        names.iter().any(|name| {
            name.starts_with("initrd.img-") && !same(&saved.join(name), &boot.join(name))
        })
    }

    /// Only a person deletes a system that was left, made or kept, but its kernels must
    /// not stop an update. They can wait on the large disk. The oldest go first, and
    /// those that the present system uses too go last, because that frees little.
    pub fn move_kernels(&self, enough: &dyn Fn() -> bool, except: Option<u32>, patience: Duration) {
        let end = Instant::now() + patience;
        let journal = restore::journal(self);
        let needed = [
            except,
            self.planned(),
            journal.as_ref().map(|journal| journal.id),
            journal.as_ref().map(|journal| journal.new),
        ];
        let mut kept = self.list();
        kept.retain(|s| {
            !s.info.automatic() && !needed.contains(&Some(s.id)) && self.saved(s.id).exists()
        });
        kept.sort_by_key(|s| (!self.takes_room(s.id), s.id));
        for Snapshot { id, .. } in kept {
            if enough() || Instant::now() > end {
                return;
            }
            if let Err(error) = self.move_out(id) {
                eprintln!("{error}.");
            }
        }
    }

    /// Copy, make sure of it, and only then remove. The new name decides.
    fn move_out(&self, id: u32) -> Result<()> {
        let (saved, moved) = (self.saved(id), self.moved(id));
        if !moved.exists() {
            if disk::space(self.top())?.1 < size(&saved) + GIB {
                return Err(format!(
                    "The disk has no room for the kernels of snapshot {id}"
                ));
            }
            let new = moved.with_extension("new");
            let _ = fs::remove_dir_all(&new);
            save_kernels(
                &saved,
                &saved.join("grub.cfg"),
                &new,
                &self.each(|id| self.moved(id)),
            )?;
            self.flush()?;
            fs::rename(&new, &moved).map_err(|e| e.to_string())?;
        }
        // Out of the menu first. A full /boot has no room for a new menu until later.
        let written = self.write_menu(&self.list());
        self.flush()?;
        self.drop_boot(id)?;
        if written.is_err() {
            self.write_menu(&self.list())?;
        }
        self.flush()
    }

    /// Bring the kernels of a snapshot back to /boot, so that the computer can start it.
    pub fn move_in(&self, id: u32) -> Result<()> {
        let (saved, moved) = (self.saved(id), self.moved(id));
        if self.startable(id) {
            return Ok(());
        }
        self.finish_move(id)?;
        // Going back saves the present kernels too, which takes a little more.
        let needed = size(&moved) + (100 << 20);
        let enough = || disk::space(&self.boot_path()).is_ok_and(|(_, free)| free >= needed);
        self.move_kernels(&enough, Some(id), Duration::from_secs(60));
        if !enough() {
            let other = self.list().into_iter().rfind(|s| self.takes_room(s.id));
            let advice = other.map_or_else(
                || "Remove old kernels first: sudo apt autoremove".into(),
                |s| {
                    format!(
                        "Delete another one first: sudo a5os-snapshot delete {}",
                        s.id
                    )
                },
            );
            return Err(format!(
                "There is no room in /boot for the kernels of snapshot {id}. {advice}"
            ));
        }
        save_kernels(
            &moved,
            &moved.join("grub.cfg"),
            &saved,
            &self.each(|id| self.saved(id)),
        )?;
        self.flush()?;
        let old = moved.with_extension("new");
        let _ = fs::remove_dir_all(&old);
        fs::rename(&moved, &old).map_err(|e| e.to_string())?;
        self.flush()?;
        let _ = fs::remove_dir_all(old);
        Ok(())
    }

    /// Finish or drop what an interrupted move left. The menu can still name its kernels.
    pub fn finish_move(&self, id: u32) -> Result<()> {
        let _ = fs::remove_dir_all(self.moved(id).with_extension("new"));
        if self.startable(id) || !self.saved(id).exists() {
            return Ok(());
        }
        self.move_out(id)
    }

    pub fn drop_boot(&self, id: u32) -> Result<()> {
        let folder = self.saved(id);
        if self.boot.is_some() && folder.exists() {
            fs::remove_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        Ok(())
    }

    /// Give a separate /boot the kernels and the menu of a snapshot. Until it is done,
    /// the computer starts from the saved copies, so the order does not matter.
    pub fn restore_boot(&self, id: u32) -> Result<()> {
        if self.boot.is_none() {
            return Ok(());
        }
        let (boot, folder) = (self.boot_path(), self.saved(id));
        let failed = |e: io::Error| format!("Cannot restore the kernels: {e}");
        let wanted = kernel_files(&folder)?;
        for name in kernel_files(&boot)?
            .into_iter()
            .filter(|name| !wanted.contains(name))
        {
            fs::remove_file(boot.join(name)).map_err(failed)?;
        }
        for name in wanted
            .iter()
            .filter(|name| !same(&folder.join(name), &boot.join(name)))
        {
            let new = boot.join(format!("{name}.a5os-new"));
            let _ = fs::remove_file(&new);
            duplicate(&folder.join(name), &new)
                .or_else(|_| {
                    // A full /boot has no room for a copy, but always for another name.
                    let _ = fs::remove_file(&new);
                    fs::hard_link(folder.join(name), &new)
                })
                .map_err(failed)?;
            fs::rename(&new, boot.join(name)).map_err(failed)?;
            // Renaming a file to another name of the same file does nothing.
            let _ = fs::remove_file(&new);
        }
        write(
            &boot.join("grub/grub.cfg"),
            &fs::read(folder.join("grub.cfg")).map_err(failed)?,
        )?;
        self.flush()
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
            "  load_video\n  insmod gzio\n  insmod part_gpt\n  insmod btrfs\n  insmod ext2\n  \
             set gfxpayload=keep\n  search --no-floppy --fs-uuid --set=root {uuid}\n  \
             echo 'Going back ...'\n  \
             linux {folder}/vmlinuz-{kernel} {arguments} a5os.snapshot={id}:{}\n  \
             initrd {folder}/initrd.img-{kernel}\n",
            self.uuid
        )
    }

    /// Two steps, and the first choice changes nothing. Pressing Enter by mistake
    /// never replaces the system. The last line only informs, and returns like the first.
    pub fn write_menu(&self, snapshots: &[Snapshot]) -> Result<()> {
        let mut text = String::from("# Written by a5os-snapshot, which replaces any change.\n");
        let offered: Vec<_> = snapshots.iter().filter(|s| self.startable(s.id)).collect();
        if !offered.is_empty() {
            text += "submenu 'Go back to an earlier system' --id a5os-snapshots {\n";
            for Snapshot { id, info } in offered {
                text += &format!(
                    "submenu '{date}, {}' {{\n\
                     menuentry 'Cancel' {{\n  configfile $prefix/grub.cfg\n}}\n\
                     menuentry 'Go back to {date}. Home folders stay as they are' {{\n{}}}\n\
                     menuentry 'Files in {FOLDERS} go back too. The present ones are kept' \
                     {{\n  configfile $prefix/grub.cfg\n}}\n}}\n",
                    plain(&info.text),
                    self.start(*id, info),
                    date = info.date,
                );
            }
            text += "}\n";
        }
        fs::create_dir_all(self.menu_folder()).map_err(|e| e.to_string())?;
        write(&self.menu_folder().join("menu.cfg"), text.as_bytes())
    }

    /// Start with this snapshot next time. grub-snapshots shows this menu instead of the
    /// usual one. The same entry finishes the work after a power cut. From then on, the
    /// other entries may not fit the system that is in place, so they are set apart.
    pub fn write_pending(&self, id: u32, info: &Info, started: bool) -> Result<()> {
        let (go, other) = if started {
            (
                "Finish going back to",
                "Other entries. They may not start before this is finished",
            )
        } else {
            ("Go back to", "Cancel, and start the present system")
        };
        let text = format!(
            "# Written by a5os-snapshot, which removes it when the work is done.\n\
             set default=0\nset timeout_style=menu\nset timeout=5\n\
             set menu_color_normal=white/black\nset menu_color_highlight=black/light-gray\n\
             menuentry '{go} {}' {{\n{}}}\n\
             menuentry '{other}' {{\n  set a5os_all=1\n  export a5os_all\n  configfile $prefix/grub.cfg\n}}\n",
            info.date,
            self.start(id, info)
        );
        fs::create_dir_all(self.menu_folder()).map_err(|e| e.to_string())?;
        write(&self.pending(), text.as_bytes())
    }

    /// The snapshot that the next start goes back to.
    pub fn planned(&self) -> Option<u32> {
        let text = fs::read_to_string(self.pending()).ok()?;
        let (_, rest) = text.split_once(" a5os.snapshot=")?;
        rest.split_once(':')?.0.parse().ok()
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
    fn each_kernel_counts_once_and_without_recovery_options() {
        let arguments = "root=UUID=1234 ro rootflags=subvol=@  quiet splash".to_owned();
        let expected =
            ["7.4-amd64", "7.3-amd64"].map(|version| (version.to_owned(), arguments.clone()));
        assert_eq!(entries(MENU), expected);
        assert_eq!(entries("linux\t(hd0)/vmlinuz\n"), []);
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
