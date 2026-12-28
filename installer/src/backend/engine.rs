//! Offline deployment from the verified, complete desktop filesystem.
//! The installer service runs in private mount and network namespaces.
use super::{Disk, GIB, IMAGE, Profile, RUNTIME, disks, output};
use anyhow::{Context, Result, ensure};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};
use zeroize::Zeroizing;

const SOURCE: &str = "/run/a5os-installer/source";
const TARGET: &str = "/run/a5os-installer/target";
const LAYOUT: &str = "label: gpt\nsize=1GiB, type=U\ntype=L\n";
const INPUT: [&str; 4] = [
    "ibus-libpinyin",
    "ibus-table-cangjie-big",
    "ibus-table-cangjie3",
    "ibus-table-cangjie5",
];

pub(super) fn snap_free(root: &Path) -> bool {
    include_str!("../../snap-paths").lines().all(|p| {
        matches!(root.join(p).symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    })
}

fn check_source(root: &Path, login: &str) -> Result<()> {
    ensure!(snap_free(root), "Desktop image contains Snap.");
    for path in [
        "usr/bin/apt-get",
        "usr/bin/bash",
        "usr/bin/harbor",
        "usr/bin/flatpak",
        "usr/bin/gnome-software",
        "usr/bin/gnome-firmware",
        "usr/bin/python3",
        "usr/bin/systemctl",
        "usr/lib/a5os-greeter/select",
        "usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed",
        "usr/share/a5os/cleanup.py",
        "usr/share/a5os/browser.py",
        "usr/share/a5os/snap_migration.py",
        "usr/sbin/grub-install",
        "usr/sbin/update-initramfs",
        "usr/sbin/update-grub",
        "usr/sbin/useradd",
        "usr/sbin/chpasswd",
        "usr/sbin/locale-gen",
        "usr/sbin/update-locale",
        "var/lib/flatpak/exports/share/applications/org.chromium.Chromium.desktop",
        "etc/shadow",
        "etc/group",
        "etc/passwd",
    ] {
        ensure!(
            root.join(path).is_file(),
            "Desktop image is missing {path}."
        );
    }
    // Ubuntu's signed shim can be an absolute link via /etc/alternatives.
    // Resolving that link here would check the live system instead.
    root.join("usr/lib/shim/shimx64.efi.signed")
        .symlink_metadata()
        .context("Missing signed Ubuntu shim")?;
    let boot = root.join("boot");
    let mut kernel = false;
    for file in fs::read_dir(&boot)? {
        let file = file?;
        if let Some(version) = file.file_name().to_string_lossy().strip_prefix("vmlinuz-")
            && file.file_type()?.is_file()
            && file.metadata()?.len() > 0
            && boot
                .join(format!("initrd.img-{version}"))
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() > 0)
        {
            kernel = true;
            break;
        }
    }
    ensure!(kernel, "Missing Ubuntu kernel or matching initramfs.");
    for database in ["etc/passwd", "etc/group"] {
        ensure!(
            !fs::read_to_string(root.join(database))?
                .lines()
                .any(|line| line.split(':').next() == Some(login)),
            "Account or group already exists."
        );
    }
    Ok(())
}

fn partitions(device: &str) -> (String, String) {
    let sep = if device.ends_with(|c: char| c.is_ascii_digit()) {
        "p"
    } else {
        ""
    };
    (format!("{device}{sep}1"), format!("{device}{sep}2"))
}

fn uuid(device: &str) -> Result<String> {
    let id = output("blkid", &["-p", "-s", "UUID", "-o", "value", device])?;
    ensure!(
        !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'),
        "Invalid filesystem UUID."
    );
    Ok(id)
}

struct Engine {
    log: File,
    mounted: Vec<String>,
}

impl Engine {
    // Capture diagnostics on the live tmpfs, never on the installed system.
    fn run(&self, tool: &str, args: &[&str], input: Option<&str>) -> Result<()> {
        let mut child = Command::new(tool)
            .args(args)
            .env("DEBIAN_FRONTEND", "noninteractive")
            .env("GRUB_DISABLE_OS_PROBER", "true")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(self.log.try_clone()?)
            .stderr(self.log.try_clone()?)
            .spawn()
            .with_context(|| format!("Cannot start {tool}"))?;
        let write = if let Some(data) = input {
            child.stdin.take().unwrap().write_all(data.as_bytes())
        } else {
            Ok(())
        };
        let status = child.wait()?;
        write?;
        ensure!(
            status.success(),
            "{tool} failed. See {RUNTIME}/install.log."
        );
        Ok(())
    }

    fn target(&self, args: &[&str]) -> Result<()> {
        let mut command = vec![TARGET];
        command.extend_from_slice(args);
        self.run("chroot", &command, None)
            .with_context(|| format!("Target {} failed", args[0]))
    }

    fn mount(&mut self, args: &[&str], dest: &str) -> Result<()> {
        fs::create_dir_all(dest)?;
        let mut command = args.to_vec();
        command.push(dest);
        self.run("mount", &command, None)?;
        self.mounted.push(dest.into());
        Ok(())
    }

    fn unmount(&mut self) -> Result<()> {
        while let Some(dest) = self.mounted.last() {
            self.run("umount", &[dest], None)?;
            self.mounted.pop();
        }
        Ok(())
    }

    fn prepare(&mut self, disk: &Disk, user: &Profile) -> Result<()> {
        let digest = fs::read_to_string(format!("{IMAGE}.sha256"))?;
        let actual = output("sha256sum", &[IMAGE])?;
        ensure!(
            digest.trim().len() == 64 && actual.split_whitespace().next() == Some(digest.trim()),
            "Desktop image checksum does not match."
        );
        self.mount(
            &["-t", "squashfs", "-o", "loop,ro,nosuid,nodev,noexec", IMAGE],
            SOURCE,
        )?;
        check_source(Path::new(SOURCE), &user.login)?;
        let size = output("du", &["--bytes", "--summarize", SOURCE])?;
        let bytes = size
            .split_whitespace()
            .next()
            .context("Missing image size")?
            .parse::<u64>()?;
        ensure!(
            bytes < (disk.size - GIB) / 10 * 9,
            "Insufficient disk space for the desktop."
        );
        Ok(())
    }

    fn partition(&mut self, disk: &Disk) -> Result<()> {
        let (efi, root) = partitions(&disk.path);
        // Reading the source can take minutes. Repeat the full identity and
        // in-use checks immediately before writing, including kernel DISKSEQ.
        ensure!(
            disks()?.contains(disk),
            "Selected disk changed. Nothing was written."
        );
        self.run(
            "sfdisk",
            &[
                "--lock",
                "--wipe",
                "always",
                "--wipe-partitions",
                "always",
                &disk.path,
            ],
            Some(LAYOUT),
        )?;
        self.run("udevadm", &["settle", "--timeout=30"], None)?;
        ensure!(disks()?.contains(disk), "Disk changed after partitioning.");
        for part in [&efi, &root] {
            ensure!(
                output("lsblk", &["-ndpo", "PKNAME", part])? == disk.path,
                "Unexpected partition parent."
            );
        }
        self.run("mkfs.fat", &["-F", "32", &efi], None)?;
        self.run("mkfs.ext4", &["-q", &root], None)?;
        self.mount(&[&root], TARGET)?;
        self.run(
            "rsync",
            &["-aHAXx", "--numeric-ids", &format!("{SOURCE}/"), TARGET],
            None,
        )?;
        self.mount(&["-o", "umask=0077", &efi], &format!("{TARGET}/boot/efi"))?;
        fs::write(
            format!("{TARGET}/etc/fstab"),
            format!(
                "UUID={} / ext4 defaults 0 1\nUUID={} /boot/efi vfat umask=0077 0 2\n",
                uuid(&root)?,
                uuid(&efi)?
            ),
        )?;
        // Never expose the live D-Bus, efivarfs or nested media mounts to the chroot.
        for path in ["/dev", "/proc", "/sys"] {
            self.mount(&["--bind", path], &format!("{TARGET}{path}"))?;
        }
        self.mount(&["-t", "tmpfs", "tmpfs"], &format!("{TARGET}/run"))?;
        Ok(())
    }

    fn configure(&self, user: &Profile) -> Result<()> {
        let etc = Path::new(TARGET).join("etc");
        fs::write(etc.join("hostname"), format!("{}\n", user.host))?;
        fs::write(
            etc.join("hosts"),
            format!(
                "127.0.0.1 localhost\n127.0.1.1 {}\n::1 localhost ip6-localhost ip6-loopback\n",
                user.host
            ),
        )?;
        fs::write(
            etc.join("default/keyboard"),
            format!(
                "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"{}\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"\n",
                user.layout
            ),
        )?;
        let zone = format!("/usr/share/zoneinfo/{}", user.zone);
        ensure!(
            Path::new(TARGET).join(&zone[1..]).is_file(),
            "Missing target time zone."
        );
        symlink(zone, etc.join("localtime.new"))?;
        fs::rename(etc.join("localtime.new"), etc.join("localtime"))?;
        fs::write(etc.join("timezone"), format!("{}\n", user.zone))?;
        self.target(&["locale-gen", &user.locale])?;
        self.target(&["update-locale", &format!("LANG={}", user.locale)])?;
        if user.locale.starts_with("zh_") {
            let mut install = vec!["apt-get", "--no-download", "--no-remove", "-y", "install"];
            install.extend(INPUT);
            self.target(&install)?;
        }
        self.target(&[
            "/usr/bin/python3",
            "-I",
            "/usr/share/a5os/cleanup.py",
            "image",
            &user.locale,
        ])?;
        self.target(&[
            "/usr/bin/python3",
            "-I",
            "/usr/share/a5os/browser.py",
            "verify",
        ])?;
        self.target(&[
            "/usr/bin/python3",
            "-I",
            "/usr/share/a5os/snap_migration.py",
            "verify",
        ])?;
        self.target(&["/usr/lib/a5os-greeter/select", "--apply"])?;
        self.target(&["systemctl", "enable", "a5os-boot-label.service"])?;
        self.target(&["apt-get", "check"])?;
        Ok(())
    }

    fn boot(&self) -> Result<()> {
        self.target(&["update-initramfs", "-u", "-k", "all"])?;
        self.target(&[
            "grub-install",
            "--target=x86_64-efi",
            "--efi-directory=/boot/efi",
            "--bootloader-id=ubuntu",
            "--uefi-secure-boot",
            "--no-nvram",
        ])?;
        self.target(&["update-grub"])?;
        for path in [
            "grub/grub.cfg",
            "efi/EFI/ubuntu/grub.cfg",
            "efi/EFI/ubuntu/shimx64.efi",
            "efi/EFI/ubuntu/grubx64.efi",
            "efi/EFI/BOOT/BOOTX64.EFI",
        ] {
            ensure!(
                Path::new(TARGET).join("boot").join(path).is_file(),
                "Missing boot file {path}."
            );
        }
        Ok(())
    }

    fn account(&self, user: &Profile, hash: &str) -> Result<()> {
        // useradd leaves the account locked until all other setup has succeeded.
        self.target(&[
            "useradd",
            "-m",
            "-U",
            "-G",
            "sudo,adm",
            "-s",
            "/bin/bash",
            "-c",
            &user.name,
            "--",
            &user.login,
        ])?;
        let credentials = Zeroizing::new(format!("{}:{hash}\n", user.login));
        self.run(
            "chroot",
            &[TARGET, "/usr/sbin/chpasswd", "--encrypted"],
            Some(&credentials),
        )
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = self.unmount();
    }
}

pub(super) fn deploy(
    disk: &Disk,
    user: &Profile,
    hash: &str,
    mut status: impl FnMut(&str),
) -> Result<()> {
    let mut engine = Engine {
        log: File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(format!("{RUNTIME}/install.log"))?,
        mounted: Vec::new(),
    };
    status("Verifying the desktop image");
    engine.prepare(disk, user)?;
    status("Partitioning the selected disk and copying A5OS");
    engine.partition(disk)?;
    status("Configuring the desktop and language");
    engine.configure(user)?;
    status("Installing Ubuntu's signed UEFI bootloader");
    engine.boot()?;
    status("Creating your account");
    engine.account(user, hash)?;
    engine.run("sync", &[], None)?;
    engine.unmount()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_partition_paths_and_layout() {
        for (disk, prefix) in [
            ("sda", "sda"),
            ("vdb", "vdb"),
            ("nvme0n1", "nvme0n1p"),
            ("mmcblk1", "mmcblk1p"),
        ] {
            assert_eq!(
                partitions(&format!("/dev/{disk}")),
                (format!("/dev/{prefix}1"), format!("/dev/{prefix}2"))
            );
        }
        assert_eq!(LAYOUT.lines().count(), 3);
        assert!(LAYOUT.contains("type=U"));
    }
    #[test]
    fn snap_payloads_and_broken_launchers_are_rejected() {
        let tmp = std::env::temp_dir().join(format!("a5os-media-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        assert!(snap_free(&tmp));
        assert!(check_source(&tmp, "mira").is_err());
        for path in [
            "usr/bin/snap",
            "usr/lib/systemd/system/snapd.socket",
            "var/lib/snapd/snaps",
        ] {
            let file = tmp.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            symlink("missing", &file).unwrap();
            assert!(!snap_free(&tmp));
            fs::remove_file(file).unwrap();
        }
        fs::remove_dir_all(&tmp).unwrap();
    }
}
