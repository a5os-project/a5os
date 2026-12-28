//! Ubuntu's grub-install fsyncs each of the hundreds of individual modules.
//! Stage just those flat directories on the installer's private tmpfs. GRUB
//! still probes the actual /boot/grub and writes the signed ESP files itself.
use super::{Engine, RUNTIME, TARGET};
use anyhow::{Context, Result, ensure};
use std::fs::{self, File};
use std::io;
use std::path::Path;

impl Engine {
    pub(super) fn install_efi(&mut self) -> Result<()> {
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
        self.target(&[
            "grub-install",
            "--target=x86_64-efi",
            "--efi-directory=/boot/efi",
            "--bootloader-id=ubuntu",
            "--uefi-secure-boot",
            "--no-nvram",
        ])?;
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
