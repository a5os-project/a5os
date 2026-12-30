//! Offline deployment from the verified, complete desktop filesystem.
//! The installer service runs in private mount and network namespaces.
mod beside;
mod btrfs;
mod crypt;
pub(super) mod drivers;
mod efi;
pub(super) mod firmware;

use super::{
    Contents, Disk, GIB, IMAGE, Outcome, PREFLIGHT, Phase, Place, Profile, RUNTIME, disks, inspect,
    output,
};
use crate::{image::Image, keys::Keys, verify::Payload};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use zeroize::Zeroizing;

const GENERIC: &str = "usr/share/a5os/generic-initramfs.sha256";
const SOURCE: &str = "/run/a5os-installer/source";
pub(super) const TARGET: &str = "/run/a5os-installer/target";
const LAYOUT: &str = "label: gpt\nsize=1GiB, type=U\ntype=L\n";
// GRUB reads the kernel from a separate /boot. Everything else is encrypted.
const ENCRYPTED: &str = "label: gpt\nsize=1GiB, type=U\nsize=2GiB, type=L\ntype=L\n";
const BOOT_SIZE: u64 = 2 * GIB;
const INPUT: [&str; 4] = [
    "ibus-libpinyin",
    "ibus-table-cangjie-big",
    "ibus-table-cangjie3",
    "ibus-table-cangjie5",
];

pub(super) fn ubuntu_free(root: &Path) -> bool {
    include_str!("../../foreign-paths").lines().all(|p| {
        matches!(root.join(p).symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    })
}

fn check_source(root: &Path, login: &str, packed: bool) -> Result<()> {
    ensure!(
        ubuntu_free(root),
        "Desktop image contains Ubuntu or Snap files."
    );
    ensure!(
        matches!(root.join("etc/brlapi.key").symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        "Desktop image contains a machine-specific Braille API key."
    );
    // Setup creates the place for snapshots itself, for a packed image right
    // before this check. Reject a conflicting payload before partitioning.
    ensure!(
        packed
            || matches!(root.join(".snapshots").symlink_metadata(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound),
        "Omit .snapshots from the desktop image."
    );

    for path in [
        "usr/bin/apt-get",
        "usr/bin/bash",
        "usr/bin/harbor",
        "usr/bin/flatpak",
        "usr/bin/a5os-software",
        "usr/bin/gnome-firmware",
        "usr/bin/python3",
        "usr/bin/systemctl",
        "usr/lib/a5os-greeter/select",
        "usr/lib/grub/x86_64-efi-signed/grubx64.efi.signed",
        "usr/share/a5os/browser.py",
        "usr/share/a5os/updates.py",
        // initramfs-tools ignores the argument that unlocks an encrypted disk.
        "usr/bin/dracut",
        "usr/bin/systemd-cryptsetup",
        "usr/sbin/grub-install",
        "usr/sbin/update-initramfs",
        "usr/sbin/update-grub",
        "usr/sbin/useradd",
        "usr/sbin/chpasswd",
        "usr/sbin/locale-gen",
        "usr/sbin/update-locale",
        // Answers links until someone installs a browser from Flathub.
        "usr/share/applications/org.chromium.Chromium.desktop",
        "var/lib/flatpak/repo/config",
        "etc/shadow",
        "etc/group",
        "etc/passwd",
    ] {
        ensure!(
            root.join(path).is_file(),
            "Desktop image is missing {path}."
        );
    }
    ensure!(
        fs::read(root.join("etc/apt/sources.list.d/a5os.sources"))?
            == fs::read(root.join("usr/share/a5os/stable.sources"))?,
        "Desktop image must start on A5OS Stable."
    );
    let sources = fs::read_to_string(root.join("etc/apt/sources.list.d/debian.sources"))?;
    ensure!(
        ["forky ", "forky-updates", "forky-security"]
            .iter()
            .all(|suite| sources.contains(suite))
            && !sources.contains("snapshot."),
        "Desktop image must receive Debian updates and security fixes."
    );
    // Do not follow links here. They would resolve in the live system.
    for loader in ["shimx64", "fbx64", "mmx64"] {
        ensure!(
            root.join(format!("usr/lib/shim/{loader}.efi.signed"))
                .symlink_metadata()
                .is_ok_and(|file| file.is_file() && file.len() > 0),
            "Desktop image is missing the signed {loader} loader."
        );
    }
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
    check_login(root, login)
}

fn check_login(root: &Path, login: &str) -> Result<()> {
    ensure!(
        !login_taken(root, login)?,
        "Account or group already exists."
    );
    Ok(())
}

pub(super) fn login_taken(root: &Path, login: &str) -> std::io::Result<bool> {
    for database in ["etc/passwd", "etc/group"] {
        if fs::read_to_string(root.join(database))?
            .lines()
            .any(|line| line.split(':').next() == Some(login))
        {
            return Ok(true);
        }
    }
    Ok(false)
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
        || !version.ends_with("-amd64")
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

struct Partitions {
    efi: String,
    boot: Option<String>,
    // The LUKS container on an encrypted disk, otherwise the filesystem.
    root: String,
}

impl Partitions {
    fn all(&self) -> impl Iterator<Item = &String> {
        [&self.efi]
            .into_iter()
            .chain(&self.boot)
            .chain([&self.root])
    }
}

fn partitions(device: &str, encrypt: bool) -> Partitions {
    let sep = if device.ends_with(|c: char| c.is_ascii_digit()) {
        "p"
    } else {
        ""
    };
    let part = |number: u8| format!("{device}{sep}{number}");
    Partitions {
        efi: part(1),
        boot: encrypt.then(|| part(2)),
        root: part(if encrypt { 3 } else { 2 }),
    }
}

// Leave a tenth of the root filesystem free after installation.
fn capacity(disk: &Disk, place: &Place, encrypt: bool) -> u64 {
    let (size, startup) = match place {
        Place::WholeDisk { .. } => (disk.size, GIB),
        Place::Beside { space, .. } => (space.bytes(), 0),
    };
    let reserved = startup + if encrypt { BOOT_SIZE } else { 0 };
    size.saturating_sub(reserved) / 10 * 9
}

// The unlock prompt, sign-in and the desktop all start on the first layout.
// Match Debian's setup for keyboards without Latin letters.
fn keyboard(layout: &str, us_keys: bool) -> String {
    let (layout, variant, options) = if us_keys {
        (format!("us,{layout}"), ",", "grp:alt_shift_toggle")
    } else {
        (layout.to_owned(), "", "")
    };
    format!(
        "XKBMODEL=\"pc105\"\nXKBLAYOUT=\"{layout}\"\nXKBVARIANT=\"{variant}\"\nXKBOPTIONS=\"{options}\"\n"
    )
}

// Only seed a new Simplified Chinese account. Keep the keyboard used for
// the password first, just as on the text console and at sign-in.
fn input_sources(locale: &str, layout: &str, us_keys: bool) -> Option<String> {
    if !matches!(locale, "zh_CN.UTF-8" | "zh_SG.UTF-8") {
        return None;
    }
    let us = if us_keys { "('xkb', 'us'), " } else { "" };
    Some(format!("[{us}('xkb', '{layout}'), ('ibus', 'libpinyin')]"))
}

/// Look every 100 ms, for up to 30 seconds. `udevadm wait` cannot do this here.
/// Udev announces its work over the network namespace it runs in, and setup has
/// one of its own. The command would never hear of anything that comes later.
fn wait_until(what: &str, mut ready: impl FnMut(u32) -> Result<bool>) -> Result<()> {
    for tenth in 0..300 {
        if ready(tenth)? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    bail!("{what} did not appear within 30 seconds.")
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

struct Engine {
    log: File,
    mounted: Vec<String>,
    unlocked: bool,
    // Set only while installing beside another system.
    joined: Option<beside::Joined>,
    // NVIDIA's driver is part of this installation.
    driver: bool,
    // The disk refused to drop what it held before encryption.
    old_data: bool,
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

    // Always name the type of a disk filesystem. A guess can only try drivers
    // that happen to be loaded already.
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
        self.lock_disk()
    }

    fn prepare(&mut self, limit: u64, user: &Profile, estimate: Option<u64>) -> Result<()> {
        self.mount(&SOURCE_ARGS, SOURCE)?;
        check_source(Path::new(SOURCE), &user.login, false)?;
        // A listing counts hard links multiple times. If it is unavailable
        // or does not fit, check the exact tree before rejecting a disk.
        let bytes = match estimate {
            Some(bytes) if bytes > 0 && bytes < limit => bytes,
            _ => output("du", &["--bytes", "--summarize", SOURCE])?
                .split_whitespace()
                .next()
                .context("Missing image size")?
                .parse()
                .context("Invalid image size")?,
        };
        ensure!(
            bytes > 0 && bytes < limit,
            "Insufficient disk space for the desktop."
        );
        Ok(())
    }

    // Replace every partition. Only the whole-disk choice leads here.
    fn erase(
        &mut self,
        disk: &Disk,
        empty: bool,
        encrypt: bool,
        packed: bool,
    ) -> Result<Partitions> {
        let parts = partitions(&disk.path, encrypt);
        // Reading the source can take minutes. Repeat the full identity and
        // in-use checks immediately before writing, including kernel DISKSEQ.
        ensure!(
            disks()?.contains(disk),
            "Selected disk changed. Nothing was written."
        );
        ensure!(
            !empty || inspect(disk) == Contents::Empty,
            "The disk is not empty any more. Nothing was written."
        );
        if encrypt {
            // The whole disk, since the new EFI partition and /boot would keep
            // most of what lay there. This can take a while. Look again after.
            self.discard(&disk.path)?;
            ensure!(disks()?.contains(disk), "Selected disk changed.");
        }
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
            Some(if encrypt { ENCRYPTED } else { LAYOUT }),
        )?;
        // sfdisk has synchronously reread the kernel partition table. Wait
        // for its own devtmpfs nodes, not unrelated system-wide udev jobs.
        // Recheck identity, mount state and parentage before formatting.
        if packed {
            wait_until("The new partitions", |_| {
                Ok(parts.all().all(|part| Path::new(part).exists()))
            })?;
        } else {
            self.run("udevadm", &["settle", "--timeout=30"], None)?;
        }
        ensure!(disks()?.contains(disk), "Disk changed after partitioning.");
        for part in parts.all() {
            ensure!(
                output("lsblk", &["-ndpo", "PKNAME", part])? == disk.path,
                "Unexpected partition parent."
            );
        }
        self.run("mkfs.fat", &["-F", "32", &parts.efi], None)?;
        Ok(parts)
    }

    fn partition(
        &mut self,
        disk: &Disk,
        place: &Place,
        user: &Profile,
        image: Option<&Image>,
        keys: Option<Keys>,
        status: &mut impl FnMut(Phase),
    ) -> Result<(Partitions, Vec<File>)> {
        let encrypt = keys.is_some();
        let parts = match place {
            Place::WholeDisk { empty } => self.erase(disk, *empty, encrypt, image.is_some())?,
            Place::Beside { space, .. } => self.join(disk, space, encrypt)?,
        };
        let root = match keys {
            Some(keys) => self.encrypt(&parts.root, &keys)?,
            None => parts.root.clone(),
        };
        let root_fs = if let Some(image) = image {
            let bytes: u64 = output("blockdev", &["--getsize64", &root])?.parse()?;
            ensure!(bytes >= image.size(), "Root partition is too small.");
            self.recheck()?;
            let flags = rustix::fs::OFlags::EXCL
                | rustix::fs::OFlags::DIRECT
                | rustix::fs::OFlags::NOFOLLOW;
            let out = File::options()
                .write(true)
                .custom_flags(flags.bits() as i32)
                .open(&root)?;
            status(Phase::Copy);
            let workers = std::thread::available_parallelism()?.get();
            image.restore(&out, workers)?;
            drop(out);
            self.identify(&root)?;
            self.mount_system(&root)?;
            // Before the first write, as below.
            let root_fs = File::open(TARGET)?;
            self.grow()?;
            check_source(Path::new(TARGET), &user.login, true)?;
            root_fs
        } else {
            self.recheck()?;
            self.format(&root)?;
            self.mount_system(&root)?;
            // Keep a descriptor from before the first write on each filesystem
            // so syncfs reports delayed writeback errors for the entire install.
            // All subvolumes belong to the same one.
            let root_fs = File::open(TARGET)?;
            status(Phase::Copy);
            // Extract the verified image in parallel to the new filesystem. It
            // holds nothing but the places where the subvolumes are mounted,
            // which take on the image's modes and owners. Never ignore a
            // metadata error.
            self.run(
                "unsquashfs",
                &[
                    "-force",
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
            root_fs
        };
        let mut filesystems = vec![root_fs];
        let mut fstab = btrfs::fstab(&uuid(&root)?);
        if let Some(boot) = &parts.boot {
            filesystems.push(self.separate_boot(boot)?);
            fstab += &format!("UUID={} /boot ext4 defaults 0 2\n", uuid(boot)?);
            crypt::configure(Path::new(TARGET), &uuid(&parts.root)?)?;
        }
        if matches!(place, Place::WholeDisk { .. }) {
            let esp = format!("{TARGET}/boot/efi");
            self.mount(&["-t", "vfat", "-o", "umask=0077", &parts.efi], &esp)?;
            filesystems.push(File::open(esp)?);
        }
        fstab += &format!("UUID={} /boot/efi vfat umask=0077 0 2\n", uuid(&parts.efi)?);
        fs::write(format!("{TARGET}/etc/fstab"), fstab)?;
        // Never expose the live D-Bus, efivarfs or nested media mounts to the chroot.
        for path in ["/dev", "/proc", "/sys"] {
            self.mount(&["--bind", path], &format!("{TARGET}{path}"))?;
        }
        self.mount(&["-t", "tmpfs", "tmpfs"], &format!("{TARGET}/run"))?;
        Ok((parts, filesystems))
    }

    fn configure(&self, user: &Profile, prepared: bool) -> Result<()> {
        let etc = Path::new(TARGET).join("etc");
        // Match the brltty package's mcookie format without cloning a key
        // from the build machine or running its maintainer scripts again.
        if etc.join("brltty.conf").is_file() {
            let mut key = [0; 16];
            getrandom::fill(&mut key).map_err(|_| anyhow::anyhow!("Random source unavailable."))?;
            let mut file = File::options()
                .create_new(true)
                .write(true)
                .mode(0o640)
                .open(etc.join("brlapi.key"))?;
            writeln!(file, "{:032x}", u128::from_le_bytes(key))?;
        }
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
            keyboard(&user.layout, user.us_keys),
        )?;
        let zone = format!("/usr/share/zoneinfo/{}", user.zone);
        ensure!(
            Path::new(TARGET).join(&zone[1..]).is_file(),
            "Missing target time zone."
        );
        symlink(zone, etc.join("localtime.new"))?;
        fs::rename(etc.join("localtime.new"), etc.join("localtime"))?;
        self.language(&user.locale)?;
        if user.layout != "us" {
            // Text consoles load this cached map at startup.
            self.target(&["setupcon", "--save-only"])?;
        }
        if !user.updates {
            self.target(&[
                "/usr/bin/python3",
                "-I",
                "/usr/share/a5os/updates.py",
                "set",
                "stable",
                "off",
            ])?;
        }
        if prepared && user.locale == "en_US.UTF-8" && user.layout == "us" {
            // The console pins a full, offline-checked desktop. No package
            // transaction has run since the image was assembled.
            self.target(&["/usr/lib/a5os-greeter/select", "--verify"])?;
            return self.target(&["systemctl", "enable", "a5os-boot-label.service"]);
        }
        if user.locale.starts_with("zh_") {
            let mut install = vec!["apt-get", "--no-download", "--no-remove", "-y", "install"];
            install.extend(INPUT);
            self.target(&install)?;
        }
        self.target(&[
            "/usr/bin/python3",
            "-I",
            "/usr/share/a5os/browser.py",
            "verify",
        ])?;
        self.target(&["/usr/lib/a5os-greeter/select", "--verify"])?;
        self.target(&["systemctl", "enable", "a5os-boot-label.service"])?;
        self.target(&["apt-get", "check"])?;
        Ok(())
    }

    // Debian's locale-gen reads its list from a file and reports success even
    // when a locale could not be built.
    fn language(&self, locale: &str) -> Result<()> {
        let list = Path::new(TARGET).join("etc/locale.gen");
        let mut wanted = String::from("en_US.UTF-8 UTF-8\n");
        if locale != "en_US.UTF-8" {
            wanted += &format!("{locale} UTF-8\n");
        }
        fs::write(list, wanted)?;
        self.target(&["locale-gen", "--keep-existing"])?;
        ensure!(
            output("chroot", &[TARGET, "localedef", "--list-archive"])?
                .lines()
                .any(|name| name == locale.replace(".UTF-8", ".utf8")),
            "Could not prepare the language {locale}."
        );
        self.target(&["update-locale", &format!("LANG={locale}")])
    }

    // Debian's dracut tailors its image to the running system. From here that
    // is the installer's console, which hides the encrypted root and carries
    // no display drivers. Build the same generic image that the desktop
    // ships. Later kernel updates run on the installed system itself.
    fn initramfs(&self) -> Result<()> {
        let mut built = 0;
        for entry in fs::read_dir(format!("{TARGET}/boot"))? {
            let name = entry?.file_name();
            let Some(version) = name.to_str().and_then(|n| n.strip_prefix("vmlinuz-")) else {
                continue;
            };
            let image = format!("/boot/initrd.img-{version}");
            let mut command = vec!["dracut", "--no-hostonly", "--no-hostonly-cmdline"];
            if self.driver {
                // The splash and the passphrase need it before the disk opens.
                command.extend(["--force-drivers", "nvidia_drm"]);
            }
            command.extend(["--force", &image, version]);
            self.target(&command)?;
            built += 1;
        }
        ensure!(built > 0, "Missing kernel for the initramfs.");
        Ok(())
    }

    fn boot(
        &mut self,
        user: &Profile,
        source: &Path,
        place: &Place,
        parts: &Partitions,
    ) -> Result<()> {
        let encrypted = parts.boot.is_some();
        let generic =
            !self.driver && generic_initramfs(source, Path::new(TARGET), user).unwrap_or(false);
        if !generic {
            self.initramfs()?;
        }
        match place {
            Place::WholeDisk { .. } => self.install_efi(true)?,
            Place::Beside { space, .. } => self.share_loader(space)?,
        }
        // The template describes a disk without a separate /boot or LUKS.
        let template = source.join("grub.cfg.in");
        let id = uuid(&parts.root)?;
        if generic && !encrypted && source == Path::new(PREFLIGHT) && template.is_file() {
            let menu = fs::read_to_string(template)?;
            ensure!(
                btrfs::starts_from(&menu, Some("@A5OS_ROOT_UUID@")),
                "Invalid GRUB template."
            );
            File::options()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(format!("{TARGET}/boot/grub/grub.cfg"))?
                .write_all(menu.replace("@A5OS_ROOT_UUID@", &id).as_bytes())?;
            self.target(&["grub-script-check", "/boot/grub/grub.cfg"])?;
        } else {
            if !encrypted {
                // GRUB names the filesystem by its UUID only once udev knows it.
                // The kernel can number the disks differently on the next start.
                // Udev misses the new UUID if it was still reading the partition
                // when that was written, so ask it to look again.
                let link = format!("/dev/disk/by-uuid/{id}");
                let root = fs::canonicalize(&parts.root)?;
                wait_until("The new filesystem", |tenth| {
                    if fs::canonicalize(&link).is_ok_and(|found| found == root) {
                        return Ok(true);
                    }
                    if tenth % 20 == 0 {
                        let change = ["trigger", "--action=change", &parts.root];
                        self.run("udevadm", &change, None)?;
                    }
                    Ok(false)
                })?;
            }
            self.target(&["update-grub"])?;
        }
        let menu = fs::read_to_string(format!("{TARGET}/boot/grub/grub.cfg"))?;
        ensure!(
            btrfs::starts_from(&menu, (!encrypted).then_some(&id)),
            "The boot menu cannot start this system."
        );
        if encrypted {
            ensure!(
                menu.contains(&format!("{} splash", crypt::unlock_argument(&id))),
                "The boot menu cannot unlock this disk."
            );
        }
        let fallback = ["efi/EFI/BOOT/BOOTX64.EFI", "efi/EFI/BOOT/fbx64.efi"];
        for path in [
            "grub/grub.cfg",
            "efi/EFI/debian/grub.cfg",
            "efi/EFI/debian/shimx64.efi",
            "efi/EFI/debian/grubx64.efi",
        ]
        .into_iter()
        .chain(
            fallback
                .into_iter()
                .filter(|_| matches!(place, Place::WholeDisk { .. })),
        ) {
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
        if let Some(sources) = input_sources(&user.locale, &user.layout, user.us_keys) {
            // Run the settings service as the new user on a private session
            // bus. The live console has no desktop session.
            self.target(&[
                "runuser",
                "-u",
                &user.login,
                "--",
                "env",
                "GIO_USE_VFS=local",
                "dbus-run-session",
                "--",
                "gsettings",
                "set",
                "org.gnome.desktop.input-sources",
                "sources",
                &sources,
            ])?;
        }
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

// Beside another system a failure first takes back what setup added, so the
// free space is there again for the next attempt.
#[allow(clippy::too_many_arguments)]
pub(super) fn deploy(
    disk: &Disk,
    place: &Place,
    user: &Profile,
    hash: &str,
    keys: Option<Keys>,
    payload: Payload,
    status: impl FnMut(Phase),
) -> Result<Outcome> {
    let mut engine = Engine {
        log: File::options()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(format!("{RUNTIME}/install.log"))?,
        mounted: Vec::new(),
        unlocked: false,
        joined: None,
        driver: false,
        old_data: false,
    };
    let result = engine.deploy(disk, place, user, hash, keys, payload, status);
    if result.is_err() && engine.joined.is_some() {
        let undone = engine.unmount().and_then(|()| engine.withdraw());
        return result.context(if undone.is_ok() {
            "The other system is unchanged and the free space is free again."
        } else {
            "The other system is unchanged. Remove the partitions named A5OS before you try again."
        });
    }
    result
}

impl Engine {
    #[allow(clippy::too_many_arguments)]
    fn deploy(
        &mut self,
        disk: &Disk,
        place: &Place,
        user: &Profile,
        hash: &str,
        keys: Option<Keys>,
        payload: Payload,
        mut status: impl FnMut(Phase),
    ) -> Result<Outcome> {
        let limit = capacity(disk, place, keys.is_some());
        let (source, packed) = match &payload {
            Payload::Packed(image) => {
                ensure!(
                    image.size() < limit,
                    "Insufficient disk space for the desktop."
                );
                // The console pairs the checked image digest with its account
                // databases. Reject name collisions before touching the disk.
                check_login(Path::new(PREFLIGHT), &user.login)?;
                (Path::new(PREFLIGHT), Some(image))
            }
            Payload::Squashfs(size) => {
                self.prepare(limit, user, *size)?;
                (Path::new(SOURCE), None)
            }
        };
        status(Phase::Partition);
        let (parts, filesystems) = self.partition(disk, place, user, packed, keys, &mut status)?;
        status(Phase::Configure);
        self.configure(user, packed.is_some())?;
        let code = self.graphics()?;
        status(Phase::Boot);
        self.boot(user, source, place, &parts)?;
        status(Phase::Account);
        self.account(user, hash)?;
        self.check_layout()?;
        status(Phase::Sync);
        for filesystem in filesystems {
            rustix::fs::syncfs(filesystem).context("Failed to sync the installed system")?;
        }
        // Everything is on the disk now. Add the firmware's entry before the mark of an
        // unfinished installation goes. After a power cut in between, setup offers to
        // clean up. The other way round it would send people to a startup menu that
        // does not list the new system.
        let mut entry = None;
        if let Place::Beside { first, .. } = place {
            // From here nothing may take the new system back.
            self.joined = None;
            match self.add_entry(&disk.path, &parts.efi, *first) {
                Ok(name) => entry = Some(name),
                Err(error) => writeln!(&self.log, "Firmware entry: {error:#}")?,
            }
        }
        self.finished()?;
        self.unmount()?;
        Ok(Outcome {
            entry,
            code,
            old_data: self.old_data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waiting_ends_with_the_device_or_the_first_error() {
        let mut looks = Vec::new();
        wait_until("It", |tenth| {
            looks.push(tenth);
            Ok(tenth == 2)
        })
        .unwrap();
        assert_eq!(looks, [0, 1, 2]);
        let problem = wait_until("It", |_| bail!("no udev")).unwrap_err();
        assert_eq!(problem.to_string(), "no udev");
    }

    #[test]
    fn only_a_verified_generic_pair_with_matching_defaults_can_be_reused() {
        let temp = std::env::temp_dir().join(format!("a5os-kernel-{}", getrandom::u64().unwrap()));
        let source = temp.join("source");
        let target = temp.join("target");
        let marker = source.join(GENERIC);
        let kernel = target.join("boot/vmlinuz-7.3.11+deb14-amd64");
        let initrd = target.join("boot/initrd.img-7.3.11+deb14-amd64");
        let modules = target.join("usr/lib/modules/7.3.11+deb14-amd64/modules.dep");
        for file in [&marker, &kernel, &modules] {
            fs::create_dir_all(file.parent().unwrap()).unwrap();
        }
        fs::write(&kernel, "kernel").unwrap();
        fs::write(&initrd, "initramfs").unwrap();
        fs::write(&modules, "fixture").unwrap();
        let mut user = Profile {
            locale: "en_US.UTF-8".into(),
            layout: "us".into(),
            us_keys: false,
            zone: "UTC".into(),
            name: "Example".into(),
            login: "example".into(),
            host: "a5os".into(),
            updates: true,
        };
        let reuse = |user: &Profile| generic_initramfs(&source, &target, user).unwrap_or(false);
        assert!(!reuse(&user));
        let manifest = concat!(
            "6923dd1bc0460082c5d55a831908c24a282860b7f1cd6c2b79cf1bc8857c639c  boot/vmlinuz-7.3.11+deb14-amd64\n",
            "9752c38a9065f7646ffaac3621d1fa2f7dbe726c7e12e511eac7fdb14d4e2a24  boot/initrd.img-7.3.11+deb14-amd64\n",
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
            for (encrypt, layout, count) in [(false, LAYOUT, 2), (true, ENCRYPTED, 3)] {
                let parts = partitions(&format!("/dev/{disk}"), encrypt);
                let names: Vec<_> = parts.all().cloned().collect();
                let expected: Vec<_> = (1..=count).map(|n| format!("/dev/{prefix}{n}")).collect();
                assert_eq!(names, expected);
                assert_eq!(layout.lines().count(), count + 1);
                assert!(layout.lines().nth(1).unwrap().ends_with("type=U"));
            }
        }
        let disk = Disk::demo();
        let whole = Place::WholeDisk { empty: true };
        let reserved = capacity(&disk, &whole, false) - capacity(&disk, &whole, true);
        assert!(reserved.abs_diff(2 * GIB / 10 * 9) < 10);
    }

    #[test]
    fn pinyin_keeps_the_chosen_layout_and_password_keys() {
        assert_eq!(
            input_sources("zh_CN.UTF-8", "dk", false).as_deref(),
            Some("[('xkb', 'dk'), ('ibus', 'libpinyin')]")
        );
        assert_eq!(
            input_sources("zh_SG.UTF-8", "ru", true).as_deref(),
            Some("[('xkb', 'us'), ('xkb', 'ru'), ('ibus', 'libpinyin')]")
        );
        for locale in ["en_US.UTF-8", "zh_TW.UTF-8", "zh_HK.UTF-8"] {
            assert_eq!(input_sources(locale, "us", false), None);
        }
    }

    #[test]
    fn layouts_without_latin_letters_start_on_us_keys() {
        assert!(
            keyboard("dk", false).contains("XKBLAYOUT=\"dk\"\nXKBVARIANT=\"\"\nXKBOPTIONS=\"\"")
        );
        let greek = keyboard("gr", true);
        assert!(greek.contains("XKBLAYOUT=\"us,gr\"\nXKBVARIANT=\",\""));
        assert!(greek.contains("grp:alt_shift_toggle"));
    }
    #[test]
    fn ubuntu_and_snap_payloads_are_rejected() {
        let tmp = std::env::temp_dir().join(format!("a5os-media-{}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        assert!(ubuntu_free(&tmp));
        assert!(check_source(&tmp, "mira", false).is_err());
        let place = tmp.join(".snapshots");
        symlink("missing", &place).unwrap();
        assert!(
            check_source(&tmp, "mira", false)
                .unwrap_err()
                .to_string()
                .contains(".snapshots")
        );
        fs::remove_file(place).unwrap();
        for path in [
            "usr/bin/snap",
            "usr/lib/systemd/system/snapd.socket",
            "var/lib/snapd/snaps",
            "usr/share/ubuntu",
            "usr/share/icons/Yaru",
            "etc/apt/sources.list.d/ubuntu.sources",
        ] {
            let file = tmp.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            symlink("missing", &file).unwrap();
            assert!(!ubuntu_free(&tmp));
            fs::remove_file(file).unwrap();
        }
        fs::create_dir_all(tmp.join("etc")).unwrap();
        fs::write(tmp.join("etc/brlapi.key"), b"fixture").unwrap();
        assert!(
            check_source(&tmp, "mira", true)
                .unwrap_err()
                .to_string()
                .contains("Braille")
        );
        fs::write(tmp.join("etc/passwd"), "test:x:0:0::/:/bin/bash\n").unwrap();
        fs::write(tmp.join("etc/group"), "existing:x:42:\n").unwrap();
        assert!(check_login(&tmp, "test").is_err());
        assert!(check_login(&tmp, "existing").is_err());
        assert!(check_login(&tmp, "mira").is_ok());
        fs::remove_dir_all(&tmp).unwrap();
    }
}
