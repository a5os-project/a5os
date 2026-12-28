//! Offline deployment from the verified, complete desktop filesystem.
//! The installer service runs in private mount and network namespaces.
mod efi;

use super::{Disk, GIB, IMAGE, Phase, Profile, RUNTIME, disks, output};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};
use zeroize::Zeroizing;

const GENERIC: &str = "usr/share/a5os/generic-initramfs.sha256";
const SOURCE: &str = "/run/a5os-installer/source";
pub(super) const TARGET: &str = "/run/a5os-installer/target";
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
    // mkfs.ext4 creates its own lost+found. Reject a conflicting payload
    // before partitioning instead of forcing an overwrite during extraction.
    ensure!(
        matches!(root.join("lost+found").symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        "Omit lost+found from the desktop image."
    );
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
        .context("Missing signed UEFI shim")?;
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
    ensure!(kernel, "Missing kernel or matching initramfs.");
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

// Only the image builder can attest that a pair was built with generic
// drivers and boot-tested without host-specific configuration. Read that
// manifest from the verified read-only source, then check the *installed*
// pair after all package and locale changes. Any ambiguity means rebuild.
fn generic_initramfs(source: &Path, target: &Path, user: &Profile) -> std::io::Result<bool> {
    if user.locale != "en_US.UTF-8" || user.layout != "us" {
        return Ok(false);
    }
    let marker = source.join(GENERIC);
    let meta = marker.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 1024 {
        return Ok(false);
    }
    let expected = fs::read(&marker)?;
    let mut kernel = None;
    let mut initramfs = None;
    for entry in fs::read_dir(target.join("boot"))? {
        let name = entry?.file_name();
        let name = name.to_string_lossy();
        if let Some(version) = name.strip_prefix("vmlinuz-")
            && kernel.replace(version.to_owned()).is_some()
        {
            return Ok(false);
        }
        if let Some(version) = name.strip_prefix("initrd.img-")
            && initramfs.replace(version.to_owned()).is_some()
        {
            return Ok(false);
        }
    }
    let Some(version) = kernel else {
        return Ok(false);
    };
    if initramfs.as_ref() != Some(&version)
        || !version.ends_with("-generic")
        || !version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
    {
        return Ok(false);
    }
    let modules = target
        .join(format!("usr/lib/modules/{version}/modules.dep"))
        .symlink_metadata()?;
    if !modules.is_file() || modules.len() == 0 {
        return Ok(false);
    }
    let mut actual = Vec::new();
    let mut buffer = vec![0; 1024 * 1024];
    for prefix in ["boot/vmlinuz-", "boot/initrd.img-"] {
        let name = format!("{prefix}{version}");
        let path = target.join(&name);
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() == 0 {
            return Ok(false);
        }
        let mut file = File::open(path)?;
        let mut digest = Sha256::new();
        loop {
            let count = file.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            digest.update(&buffer[..count]);
        }
        for byte in digest.finalize() {
            write!(actual, "{byte:02x}")?;
        }
        writeln!(actual, "  {name}")?;
    }
    Ok(actual == expected)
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

const SOURCE_ARGS: [&str; 5] = ["-t", "squashfs", "-o", "loop,ro,nosuid,nodev,noexec", IMAGE];

// Measure the *verified* source while the user is still in the wizard. This
// thread owns its mount namespace, so neither the main thread nor the rest
// of the system sees the loop mount. Exiting the worker releases the mount.
pub(super) fn measure_image() -> Result<u64> {
    use rustix::thread::{UnshareFlags, unshare_unsafe};
    // SAFETY: NEWNS only. The file descriptor table remains shared.
    unsafe { unshare_unsafe(UnshareFlags::NEWNS) }?;
    output("mount", &["--make-rprivate", "/"])?;
    let dir = "/usr/lib/a5os-installer/source";
    let mut args = SOURCE_ARGS.to_vec();
    args.push(dir);
    output("mount", &args)?;
    let size = output("du", &["--bytes", "--summarize", dir])?;
    size.split_whitespace()
        .next()
        .context("Missing image size")?
        .parse()
        .context("Invalid image size")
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

    fn prepare(&mut self, disk: &Disk, user: &Profile, bytes: u64) -> Result<()> {
        self.mount(&SOURCE_ARGS, SOURCE)?;
        check_source(Path::new(SOURCE), &user.login)?;
        ensure!(
            bytes > 0 && bytes < (disk.size - GIB) / 10 * 9,
            "Insufficient disk space for the desktop."
        );
        Ok(())
    }

    fn partition(&mut self, disk: &Disk, status: &mut impl FnMut(Phase)) -> Result<[File; 2]> {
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
        // Keep a descriptor from before the first write on each filesystem
        // so syncfs reports delayed writeback errors for the entire install.
        let root_fs = File::open(TARGET)?;
        status(Phase::Copy);
        // Extract the verified image in parallel to the new filesystem.
        // Never overwrite existing files or ignore a metadata error.
        self.run(
            "unsquashfs",
            &[
                "-strict-errors",
                "-no-progress",
                "-processors",
                "4",
                "-mem",
                "256M",
                "-d",
                TARGET,
                IMAGE,
            ],
            None,
        )?;
        let esp = format!("{TARGET}/boot/efi");
        self.mount(&["-o", "umask=0077", &efi], &esp)?;
        let efi_fs = File::open(esp)?;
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
        Ok([root_fs, efi_fs])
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
        self.target(&["locale-gen", "--keep-existing", &user.locale])?;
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

    fn boot(&mut self, user: &Profile) -> Result<()> {
        if !generic_initramfs(Path::new(SOURCE), Path::new(TARGET), user).unwrap_or(false) {
            self.target(&["update-initramfs", "-u", "-k", "all"])?;
        }
        self.install_efi()?;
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
    size: u64,
    mut status: impl FnMut(Phase),
) -> Result<()> {
    let mut engine = Engine {
        log: File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(format!("{RUNTIME}/install.log"))?,
        mounted: Vec::new(),
    };
    engine.prepare(disk, user, size)?;
    status(Phase::Partition);
    let filesystems = engine.partition(disk, &mut status)?;
    status(Phase::Configure);
    engine.configure(user)?;
    status(Phase::Boot);
    engine.boot(user)?;
    status(Phase::Account);
    engine.account(user, hash)?;
    status(Phase::Sync);
    for filesystem in filesystems {
        rustix::fs::syncfs(filesystem).context("Failed to sync the installed system")?;
    }
    engine.unmount()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_verified_generic_pair_with_matching_defaults_can_be_reused() {
        let temp = std::env::temp_dir().join(format!("a5os-kernel-{}", getrandom::u64().unwrap()));
        let source = temp.join("source");
        let target = temp.join("target");
        let marker = source.join(GENERIC);
        let kernel = target.join("boot/vmlinuz-7.0.0-1-generic");
        let initrd = target.join("boot/initrd.img-7.0.0-1-generic");
        let modules = target.join("usr/lib/modules/7.0.0-1-generic/modules.dep");
        for file in [&marker, &kernel, &modules] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
        }
        fs::write(&kernel, "kernel").unwrap();
        fs::write(&initrd, "initramfs").unwrap();
        fs::write(&modules, "fixture").unwrap();
        let mut user = Profile {
            locale: "en_US.UTF-8".into(),
            layout: "us".into(),
            zone: "UTC".into(),
            name: "Example".into(),
            login: "example".into(),
            host: "a5os".into(),
        };
        let reuse = |user: &Profile| generic_initramfs(&source, &target, user).unwrap_or(false);
        assert!(!reuse(&user));
        let manifest = concat!(
            "6923dd1bc0460082c5d55a831908c24a282860b7f1cd6c2b79cf1bc8857c639c  boot/vmlinuz-7.0.0-1-generic\n",
            "9752c38a9065f7646ffaac3621d1fa2f7dbe726c7e12e511eac7fdb14d4e2a24  boot/initrd.img-7.0.0-1-generic\n",
        );
        fs::write(&marker, format!("{manifest}extra\n")).unwrap();
        assert!(!reuse(&user));
        fs::write(&marker, manifest).unwrap();
        assert!(reuse(&user));
        user.layout = "dk".into();
        assert!(!reuse(&user));
        user.layout = "us".into();
        user.locale = "zh_CN.UTF-8".into();
        assert!(!reuse(&user));
        user.locale = "en_US.UTF-8".into();
        for path in [&kernel, &initrd] {
            let bytes = fs::read(path).unwrap();
            fs::write(path, "changed").unwrap();
            assert!(!reuse(&user));
            fs::write(path, bytes).unwrap();
        }
        for name in ["vmlinuz-older", "initrd.img-older"] {
            let path = target.join("boot").join(name);
            fs::write(&path, "other").unwrap();
            assert!(!reuse(&user));
            fs::remove_file(path).unwrap();
        }
        fs::remove_file(&modules).unwrap();
        assert!(!reuse(&user));
        fs::write(&modules, "fixture").unwrap();
        assert!(reuse(&user));
        fs::rename(&initrd, target.join("actual")).unwrap();
        symlink("../actual", &initrd).unwrap();
        assert!(!reuse(&user));
        fs::remove_dir_all(temp).unwrap();
    }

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
        let lost = tmp.join("lost+found");
        symlink("missing", &lost).unwrap();
        assert!(
            check_source(&tmp, "mira")
                .unwrap_err()
                .to_string()
                .contains("lost+found")
        );
        fs::remove_file(lost).unwrap();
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
