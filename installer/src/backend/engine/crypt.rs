//! LUKS2 for everything except the kernel, initramfs and boot menu.
//! Both keys only ever travel over cryptsetup's standard input.
use super::{Engine, RUNTIME, TARGET};
use crate::keys::{Keys, RECOVERY_LEN};
use anyhow::{Context, Result, ensure};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use zeroize::Zeroizing;

const NAME: &str = "a5os-root";
// Tells systemd which slot is which. The startup prompt then asks for either
// one, and systemd-cryptenroll can replace the recovery key.
const TOKEN: &str = r#"{"type":"systemd-recovery","keyslots":["1"]}"#;

// Kept on the kernel command line so that a prebuilt or rescue initramfs
// without this machine's crypttab can still find and unlock the disk.
pub(super) fn unlock_argument(uuid: &str) -> String {
    format!("rd.luks.name={uuid}={NAME}")
}

// Hard disks and some USB bridges cannot discard. Any other failure, such as
// an I/O error or a busy device, must stop the installation.
fn unsupported(message: &str) -> bool {
    // It also names an old signature first. That is what should go.
    let mut lines = message
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.contains(" contains existing "));
    lines
        .next()
        .is_some_and(|line| line.ends_with(": Operation not supported"))
        && lines.next().is_none()
}

pub(super) fn configure(target: &Path, uuid: &str) -> Result<()> {
    fs::write(
        target.join("etc/crypttab"),
        format!("{NAME} UUID={uuid} none luks,discard\n"),
    )?;
    let defaults = target.join("etc/default/grub.d");
    fs::create_dir_all(&defaults)?;
    fs::write(
        defaults.join("10-a5os-encryption.cfg"),
        format!(
            "# Unlock the encrypted root filesystem at startup. The splash asks for the\n\
             # passphrase on the chosen keyboard. Recovery mode turns the splash off and\n\
             # asks on the text console, where the initramfs loads the same keys.\n\
             GRUB_CMDLINE_LINUX=\"$GRUB_CMDLINE_LINUX {} splash\"\n",
            unlock_argument(uuid)
        ),
    )?;
    Ok(())
}

impl Engine {
    /// Format and open the container. Returns the plain block device, since
    /// the image writer refuses to follow the /dev/mapper link.
    pub(super) fn encrypt(&mut self, partition: &str, keys: &Keys) -> Result<String> {
        self.recheck()?;
        // Start with the recovery key. Nobody can guess 128 random bits, so
        // its slot needs no slow derivation, and adding the passphrase with it
        // costs no time. That also proves that the recovery key works.
        self.run(
            "cryptsetup",
            &[
                "luksFormat",
                "--batch-mode",
                "--type=luks2",
                "--cipher=aes-xts-plain64",
                "--key-size=512",
                "--key-slot=1",
                "--pbkdf=pbkdf2",
                "--pbkdf-force-iterations=1000",
                "--key-file=-",
                partition,
            ],
            Some(&keys.recovery),
        )?;
        // Both on one pipe. The size tells cryptsetup where the first one ends.
        let mut both = Zeroizing::new(String::with_capacity(RECOVERY_LEN + keys.passphrase.len()));
        both.push_str(&keys.recovery);
        both.push_str(&keys.passphrase);
        self.run(
            "cryptsetup",
            &[
                "luksAddKey",
                "--batch-mode",
                "--new-key-slot=0",
                "--pbkdf=argon2id",
                "--key-file=-",
                &format!("--keyfile-size={RECOVERY_LEN}"),
                partition,
                "-",
            ],
            Some(&both),
        )
        .context("The disk did not accept both the passphrase and the recovery key.")?;
        self.run(
            "cryptsetup",
            &["token", "import", "--json-file=-", partition],
            Some(TOKEN),
        )
        .context("The recovery key could not be marked on the disk.")?;
        // Open it with the passphrase, which proves that this one works too.
        // SSDs need discards to stay fast. This reveals which blocks are
        // unused, never their contents. Store the choice in the header.
        self.run(
            "cryptsetup",
            &[
                "open",
                "--type=luks2",
                "--allow-discards",
                "--persistent",
                "--key-file=-",
                partition,
                NAME,
            ],
            Some(&keys.passphrase),
        )?;
        self.unlocked = true;
        let device = fs::canonicalize(format!("/dev/mapper/{NAME}"))?;
        let device = device.to_str().context("Invalid encrypted device")?;
        ensure!(
            device
                .strip_prefix("/dev/dm-")
                .is_some_and(|n| { !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) }),
            "Unexpected encrypted device."
        );
        Ok(device.to_owned())
    }

    /// Drop the old contents before anything is written. Files from an earlier
    /// unencrypted system would otherwise stay readable in every block the new
    /// one never writes, including the EFI partition and /boot.
    pub(super) fn discard(&mut self, device: &str) -> Result<()> {
        let result = Command::new("blkdiscard")
            .arg(device)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .context("Cannot start blkdiscard")?;
        let message = String::from_utf8_lossy(&result.stderr);
        ensure!(
            result.status.success() || unsupported(&message),
            "Could not discard the old contents of the disk: {}",
            message.trim()
        );
        if result.status.success() {
            writeln!(&self.log, "Discarded {device} before encryption.")?;
        } else {
            self.old_data = true;
            writeln!(&self.log, "{device} cannot discard. Old data stays.")?;
        }
        Ok(())
    }

    pub(super) fn lock_disk(&mut self) -> Result<()> {
        if self.unlocked {
            self.run("cryptsetup", &["close", NAME], None)?;
            self.unlocked = false;
        }
        Ok(())
    }

    /// Move the desktop image's kernel files to their own filesystem.
    pub(super) fn separate_boot(&mut self, partition: &str) -> Result<File> {
        let boot = format!("{TARGET}/boot");
        ensure!(
            fs::symlink_metadata(&boot)?.is_dir(),
            "Unexpected boot directory."
        );
        self.recheck()?;
        self.run("mkfs.ext4", &["-q", partition], None)?;
        let staging = format!("{RUNTIME}/boot");
        self.mount(&["-t", "ext4", partition], &staging)?;
        self.run("cp", &["-a", &format!("{boot}/."), &staging], None)?;
        self.run("umount", &[&staging], None)?;
        self.mounted.pop();
        // Leave an empty mount point instead of an unused, hidden copy.
        for entry in fs::read_dir(&boot)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                fs::remove_dir_all(entry.path())?;
            } else {
                fs::remove_file(entry.path())?;
            }
        }
        self.mount(&["-t", "ext4", partition], &boot)?;
        Ok(File::open(&boot)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_missing_discard_support_is_ignored() {
        assert!(unsupported(
            "blkdiscard: /dev/sda3: BLKDISCARD ioctl failed: Operation not supported\n"
        ));
        assert!(unsupported(
            "blkdiscard: /dev/vda contains existing file system (ext4).\n\
             blkdiscard: BLKDISCARD: /dev/vda ioctl failed: Operation not supported\n"
        ));
        for message in [
            "blkdiscard: /dev/sda contains existing partition (gpt).\n",
            "",
            "blkdiscard: /dev/sda3: BLKDISCARD ioctl failed: Input/output error\n",
            "blkdiscard: cannot open /dev/sda3: Device or resource busy\n",
            "blkdiscard: /dev/sda3: Operation not supported\nblkdiscard: Input/output error\n",
        ] {
            assert!(!unsupported(message), "{message}");
        }
    }

    #[test]
    fn target_unlocks_by_container_uuid_with_and_without_crypttab() {
        let root = std::env::temp_dir().join(format!("a5os-crypt-{}", getrandom::u64().unwrap()));
        fs::create_dir_all(root.join("etc")).unwrap();
        let id = "11111111-2222-3333-4444-555555555555";
        configure(&root, id).unwrap();
        assert_eq!(
            fs::read_to_string(root.join("etc/crypttab")).unwrap(),
            format!("a5os-root UUID={id} none luks,discard\n")
        );
        let grub = root.join("etc/default/grub.d/10-a5os-encryption.cfg");
        let grub = fs::read_to_string(grub).unwrap();
        assert!(grub.contains(&format!(
            "GRUB_CMDLINE_LINUX=\"$GRUB_CMDLINE_LINUX {} splash\"",
            unlock_argument(id)
        )));
        fs::remove_dir_all(root).unwrap();
    }
}
