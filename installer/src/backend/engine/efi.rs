//! Debian's grub-install fsyncs each of the hundreds of individual modules.
//! Stage just those flat directories on the installer's private tmpfs. GRUB
//! still probes the actual /boot/grub and writes the signed ESP files itself.
use super::super::space::UNFINISHED;
use super::{Engine, RUNTIME, TARGET};
use anyhow::{Context, Result, ensure};
use std::fs::{self, File};
use std::io;
use std::path::Path;

impl Engine {
    /// A disk of its own also gets the fallback loader. A shared EFI
    /// partition may already hold another system's.
    pub(super) fn install_efi(&mut self, fallback: bool) -> Result<()> {
        // From here until the very end this folder says that setup is not done.
        let folder = format!("{TARGET}/boot/efi/EFI/debian");
        fs::create_dir_all(&folder)?;
        fs::write(
            format!("{folder}/{UNFINISHED}"),
            "A5OS setup did not finish.\n",
        )?;
        rustix::fs::syncfs(File::open(&folder)?)?;
        let grub = format!("{TARGET}/boot/grub");
        ensure!(
            fs::symlink_metadata(format!("{TARGET}/boot"))?.is_dir(),
            "Unexpected boot directory."
        );
        fs::create_dir_all(&grub)?;
        ensure!(
            fs::symlink_metadata(&grub)?.is_dir(),
            "Unexpected GRUB directory."
        );
        let mut staged = Vec::new();
        for name in ["x86_64-efi", "locale"] {
            let dest = format!("{grub}/{name}");
            fs::create_dir_all(&dest)?;
            ensure!(
                fs::symlink_metadata(&dest)?.is_dir(),
                "Unexpected GRUB subdirectory."
            );
            // Keep the normal GRUB upgrade/cleanup logic for preseeded files.
            if fs::read_dir(&dest)?.next().transpose()?.is_some() {
                continue;
            }
            let scratch = format!("{RUNTIME}/grub-{name}");
            fs::create_dir(&scratch)?;
            self.mount(&["--bind", &scratch], &dest)?;
            staged.push((scratch, dest));
        }
        let mut install = vec![
            "grub-install",
            "--target=x86_64-efi",
            "--efi-directory=/boot/efi",
            // The signed GRUB image looks for its menu in EFI/debian.
            "--bootloader-id=debian",
            "--uefi-secure-boot",
            "--no-nvram",
        ];
        if fallback {
            // Start without firmware variables, and after a firmware reset.
            install.push("--force-extra-removable");
        }
        self.target(&install)?;
        if fallback {
            // Debian adds these two only while it updates the firmware too.
            // fbx64 then restores the named entry on the first start.
            for loader in ["fbx64", "mmx64"] {
                fs::copy(
                    format!("{TARGET}/usr/lib/shim/{loader}.efi.signed"),
                    format!("{TARGET}/boot/efi/EFI/BOOT/{loader}.efi"),
                )
                .context("Cannot install the fallback loader")?;
            }
            name_entry(Path::new(&format!(
                "{TARGET}/boot/efi/EFI/debian/BOOTX64.CSV"
            )))?;
        }
        for (scratch, dest) in staged.into_iter().rev() {
            ensure!(
                self.mounted.last() == Some(&dest),
                "Unexpected GRUB mount order."
            );
            self.run("umount", &[&dest], None)?;
            self.mounted.pop();
            copy_files(Path::new(&scratch), Path::new(&dest))
                .context("Cannot install GRUB files")?;
            fs::remove_dir_all(scratch)?;
        }
        Ok(())
    }

    /// The last write of an installation, after everything else is on the disk.
    pub(super) fn finished(&self) -> Result<()> {
        let folder = format!("{TARGET}/boot/efi/EFI/debian");
        fs::remove_file(format!("{folder}/{UNFINISHED}"))
            .context("Cannot mark the installation as finished")?;
        rustix::fs::syncfs(File::open(folder)?).context("Failed to sync the startup files")
    }
}

// fbx64 names the entry after this file. The label service cannot do it later,
// because the first start does not come from that entry.
fn name_entry(path: &Path) -> Result<()> {
    ensure!(path.is_file(), "Missing the name of the startup entry.");
    let line = "shimx64.efi,A5OS,,This is the boot entry for A5OS\n";
    let data: Vec<u8> = line.encode_utf16().flat_map(u16::to_le_bytes).collect();
    fs::write(path, data).context("Cannot name the startup entry")
}

// The engine checks syncfs on the installed root before reporting success.
fn copy_files(scratch: &Path, dest: &Path) -> Result<()> {
    for entry in fs::read_dir(scratch)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        ensure!(meta.is_file(), "Unexpected GRUB file type.");
        let mut src = File::open(entry.path())?;
        let mut out = File::create_new(dest.join(entry.file_name()))?;
        ensure!(
            io::copy(&mut src, &mut out)? == meta.len(),
            "Incomplete GRUB file."
        );
        out.set_permissions(meta.permissions())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn the_startup_entry_is_called_a5os() {
        let path = std::env::temp_dir().join(format!("a5os-csv-{}", getrandom::u64().unwrap()));
        assert!(name_entry(&path).is_err());
        fs::write(&path, b"stock").unwrap();
        name_entry(&path).unwrap();
        // The same layout as Debian's file: UTF-16LE without a mark.
        let data = fs::read(&path).unwrap();
        assert!(data.starts_with(b"s\0h\0i\0m\0x\x006\x004\0.\0e\0f\0i\0,\0A\x005\0O\0S\0,\0,\0"));
        assert!(data.ends_with(b"\n\0"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn copy_preserves_content_and_mode_and_rejects_collisions_and_links() {
        let root = std::env::temp_dir().join(format!("a5os-grub-{}", getrandom::u64().unwrap()));
        let staged = root.join("staged");
        let target = root.join("target");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&staged).unwrap();
        fs::create_dir(&target).unwrap();
        let module = staged.join("normal.mod");
        let copy = target.join("normal.mod");
        fs::write(&module, b"module").unwrap();
        fs::set_permissions(&module, fs::Permissions::from_mode(0o640)).unwrap();
        copy_files(&staged, &target).unwrap();
        assert_eq!(fs::read(&copy).unwrap(), b"module");
        assert_eq!(copy.metadata().unwrap().permissions().mode() & 0o777, 0o640);
        fs::write(&module, b"replacement").unwrap();
        assert!(copy_files(&staged, &target).is_err());
        assert_eq!(fs::read(&copy).unwrap(), b"module");
        fs::remove_file(&module).unwrap();
        symlink(&copy, staged.join("unexpected")).unwrap();
        assert!(copy_files(&staged, &target).is_err());
        assert!(!target.join("unexpected").exists());
        fs::remove_dir_all(root).unwrap();
    }
}
