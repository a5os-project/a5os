//! Install into unallocated space and leave every other system as it is.
use super::super::space::{self, Contents, Entry, Space, Table};
use super::{BOOT_SIZE, Engine, Partitions, TARGET, disks};
use crate::backend::Disk;
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

const LINUX: &str = "0FC63DAF-8483-4772-8E79-3D69D8477DE4";

/// What this run added, so that a failure can take exactly that away again.
pub(super) struct Joined {
    disk: String,
    before: Table,
    created: Vec<Entry>,
    loader: bool,
}

fn random_uuid() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| anyhow::anyhow!("Random source unavailable."))?;
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let hex: String = b.iter().map(|b| format!("{b:02X}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

fn plan(space: &Space, encrypt: bool) -> Result<Vec<Entry>> {
    let end = space.start + space.size;
    let mut parts = Vec::new();
    let mut start = space.start;
    let mut add = |name: &str, start: u64, size: u64| -> Result<()> {
        parts.push(Entry {
            node: String::new(),
            start,
            size,
            kind: LINUX.into(),
            uuid: random_uuid()?,
            name: name.into(),
            attrs: String::new(),
        });
        Ok(())
    };
    if encrypt {
        let size = BOOT_SIZE / space.table.sectorsize;
        add(space::NAMES[1], start, size)?;
        start += size;
    }
    ensure!(start < end, "Insufficient free space.");
    add(space::NAMES[0], start, end - start)?;
    Ok(parts)
}

// Compare the whole table, not only the part that was meant to change.
fn added(before: &Table, after: &Table, wanted: &[Entry]) -> Result<Vec<Entry>> {
    let same = |t: &Table| {
        (
            t.label.clone(),
            t.id.clone(),
            t.firstlba,
            t.lastlba,
            t.sectorsize,
        )
    };
    ensure!(
        same(before) == same(after)
            && before
                .partitions
                .iter()
                .all(|e| after.partitions.contains(e))
            && after.partitions.len() == before.partitions.len() + wanted.len(),
        "Another partition changed. Installation stopped."
    );
    wanted
        .iter()
        .map(|want| {
            let found = after.partitions.iter().find(|e| e.uuid == want.uuid);
            let found = found.context("A new partition is missing.")?;
            ensure!(
                (found.start, found.size, &found.kind, &found.name)
                    == (want.start, want.size, &want.kind, &want.name),
                "A new partition is in the wrong place."
            );
            Ok(found.clone())
        })
        .collect()
}

// The kernel's own view decides what a write would hit. sysfs always counts
// in units of 512 bytes.
fn confirm(disk: &str, entry: &Entry, sector: u64) -> Result<()> {
    let name = entry
        .node
        .strip_prefix("/dev/")
        .context("Unexpected device")?;
    let place = fs::canonicalize(format!("/sys/class/block/{name}"))?;
    let read = |file: &str| -> Result<String> {
        Ok(fs::read_to_string(place.join(file))?.trim().to_owned())
    };
    let node = fs::symlink_metadata(&entry.node)?;
    let number = node.rdev();
    let device = format!(
        "{}:{}",
        rustix::fs::major(number),
        rustix::fs::minor(number)
    );
    ensure!(
        node.file_type().is_block_device()
            && place.parent().and_then(Path::file_name) == Path::new(disk).file_name()
            && read("dev")? == device
            && read("start")?.parse::<u64>()? == entry.start * (sector / 512)
            && read("size")?.parse::<u64>()? == entry.size * (sector / 512),
        "{} is not the partition that setup created.",
        entry.node
    );
    Ok(())
}

type Tree = BTreeMap<PathBuf, Option<Vec<u8>>>;

/// Everything on the EFI partition except EFI/debian, with file digests.
fn others(root: &Path) -> Result<Tree> {
    let mut tree = Tree::new();
    let mut folders = vec![PathBuf::new()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(root.join(&folder))? {
            let entry = entry?;
            let path = folder.join(entry.file_name());
            if path.to_string_lossy().eq_ignore_ascii_case("EFI/debian") {
                continue;
            }
            if entry.file_type()?.is_dir() {
                folders.push(path.clone());
                tree.insert(path, None);
            } else {
                let data = fs::read(root.join(&path))?;
                tree.insert(path, Some(Sha256::digest(&data).to_vec()));
            }
        }
    }
    Ok(tree)
}

fn has_loader(root: &Path) -> Result<bool> {
    for entry in fs::read_dir(root.join("EFI"))? {
        if entry?.file_name().eq_ignore_ascii_case("debian") {
            return Ok(true);
        }
    }
    Ok(false)
}

impl Engine {
    pub(super) fn join(&mut self, disk: &Disk, space: &Space, encrypt: bool) -> Result<Partitions> {
        ensure!(
            disks()?.contains(disk)
                && matches!(space::find(disk), Contents::Room(now) if *now == *space),
            "The disk or its free space changed. Nothing was written."
        );
        let wanted = plan(space, encrypt)?;
        let script: String = wanted
            .iter()
            .map(|e| {
                format!(
                    "start={}, size={}, type={}, uuid={}, name=\"{}\"\n",
                    e.start, e.size, e.kind, e.uuid, e.name
                )
            })
            .collect();
        self.joined = Some(Joined {
            disk: disk.path.clone(),
            before: space.table.clone(),
            created: wanted.clone(),
            loader: false,
        });
        // Only append. Signatures outside the new partitions stay untouched.
        self.run(
            "sfdisk",
            &[
                "--lock",
                "--append",
                "--wipe",
                "never",
                "--wipe-partitions",
                "always",
                &disk.path,
            ],
            Some(&script),
        )?;
        self.run("udevadm", &["settle", "--timeout=30"], None)?;
        ensure!(disks()?.contains(disk), "Disk changed after partitioning.");
        let after = space::table(&disk.path).context("Cannot read the partition table back.")?;
        let created = added(&space.table, &after, &wanted)?;
        let nodes: Vec<_> = created.iter().map(|e| e.node.clone()).collect();
        self.joined.as_mut().unwrap().created = created;
        self.recheck()?;
        if encrypt {
            // Only what setup created, each confirmed again right before.
            for node in &nodes {
                self.recheck()?;
                self.discard(node)?;
            }
        }
        let (root, boot) = nodes.split_last().context("No new partitions")?;
        Ok(Partitions {
            efi: space.esp.node.clone(),
            boot: boot.first().cloned(),
            root: root.clone(),
        })
    }

    /// Call right before anything destructive. Does nothing on a whole disk,
    /// where every partition is new.
    pub(super) fn recheck(&self) -> Result<()> {
        let Some(joined) = &self.joined else {
            return Ok(());
        };
        for entry in &joined.created {
            confirm(&joined.disk, entry, joined.before.sectorsize)?;
        }
        Ok(())
    }

    /// Add EFI/debian to the shared EFI partition. Mount it for writing only
    /// here, near the end, and prove that nothing else on it changed.
    pub(super) fn share_loader(&mut self, space: &Space) -> Result<()> {
        confirm(
            &self.joined.as_ref().unwrap().disk,
            &space.esp,
            space.table.sectorsize,
        )?;
        let place = format!("{TARGET}/boot/efi");
        let root = Path::new(&place);
        self.mount(
            &["-t", "vfat", "-o", "ro,umask=0077", &space.esp.node],
            &place,
        )?;
        let before = others(root)?;
        ensure!(
            !has_loader(root)?,
            "Debian or A5OS is already on this disk."
        );
        self.run("mount", &["-o", "remount,rw", &place], None)?;
        self.joined.as_mut().unwrap().loader = true;
        self.install_efi(false)?;
        rustix::fs::syncfs(fs::File::open(&place)?)?;
        ensure!(
            others(root)? == before,
            "Another system's startup files changed. Check it before you continue."
        );
        // Package updates must keep to the same rules: no fallback loader and
        // no new firmware entry, which would move in front of the other system.
        self.run(
            "chroot",
            &[TARGET, "debconf-set-selections"],
            Some(
                "grub-efi-amd64 grub2/force_efi_extra_removable boolean false\n\
                 grub-efi-amd64 grub2/update_nvram boolean false\n",
            ),
        )
    }

    /// Take back only what this run added. The other systems never needed it.
    pub(super) fn withdraw(&mut self) -> Result<()> {
        let Some(joined) = self.joined.take() else {
            return Ok(());
        };
        if joined.loader {
            let esp = joined
                .before
                .partitions
                .iter()
                .find(|e| e.kind == "C12A7328-F81F-11D2-BA4B-00A0C93EC93B");
            let place = format!("{}/esp", super::RUNTIME);
            self.mount(
                &[
                    "-t",
                    "vfat",
                    "-o",
                    "umask=0077",
                    &esp.context("No EFI partition")?.node,
                ],
                &place,
            )?;
            let removed = fs::remove_dir_all(format!("{place}/EFI/debian"));
            self.unmount()?;
            removed?;
        }
        let now = space::table(&joined.disk).context("Cannot read the partition table.")?;
        let numbers: Vec<String> = now
            .partitions
            .iter()
            .filter(|e| joined.created.iter().any(|c| c.uuid == e.uuid))
            .map(|e| {
                let digits = e
                    .node
                    .trim_start_matches(&joined.disk)
                    .trim_start_matches('p');
                digits.to_owned()
            })
            .collect();
        if !numbers.is_empty() {
            let mut args = vec!["--lock", "--delete", joined.disk.as_str()];
            args.extend(numbers.iter().map(String::as_str));
            self.run("sfdisk", &args, None)?;
        }
        if space::table(&joined.disk).as_ref() != Some(&joined.before) {
            bail!("The new partitions could not be removed.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_only_inside_the_free_space() {
        let space = Space::demo();
        for encrypt in [false, true] {
            let parts = plan(&space, encrypt).unwrap();
            assert_eq!(parts.len(), 1 + usize::from(encrypt));
            assert_eq!(parts[0].start, space.start);
            let last = parts.last().unwrap();
            assert_eq!(last.start + last.size, space.start + space.size);
            for pair in parts.windows(2) {
                assert_eq!(pair[0].start + pair[0].size, pair[1].start);
                assert_eq!(pair[0].size * 512, BOOT_SIZE);
            }
            assert!(
                parts
                    .iter()
                    .all(|p| p.start % 2048 == 0 && p.uuid.len() == 36)
            );
        }
        assert_ne!(random_uuid().unwrap(), random_uuid().unwrap());
    }

    #[test]
    fn any_change_to_an_existing_entry_stops_the_installation() {
        let space = Space::demo();
        let wanted = plan(&space, true).unwrap();
        let mut good = space.table.clone();
        for (i, part) in wanted.iter().enumerate() {
            let mut part = part.clone();
            part.node = format!("/dev/vda{}", i + 3);
            good.partitions.push(part);
        }
        let created = added(&space.table, &good, &wanted).unwrap();
        assert_eq!(created[1].node, "/dev/vda4");
        let changes: [fn(&mut Table); 9] = [
            |t| t.partitions[1].start += 1,
            |t| t.partitions[1].size -= 1,
            |t| t.partitions[1].kind = LINUX.replace('0', "1"),
            |t| t.partitions[1].uuid = "x".into(),
            |t| t.partitions[1].name = "renamed".into(),
            |t| t.partitions[0].node = "/dev/vda9".into(),
            |t| t.id = "other".into(),
            |t| drop(t.partitions.remove(0)),
            |t| t.partitions[3].start += 2048,
        ];
        for (i, change) in changes.into_iter().enumerate() {
            let mut bad = good.clone();
            change(&mut bad);
            assert!(added(&space.table, &bad, &wanted).is_err(), "{i}");
        }
        assert!(added(&space.table, &space.table, &wanted).is_err());
    }

    #[test]
    fn notices_every_change_on_the_shared_partition() {
        let root = std::env::temp_dir().join(format!("a5os-esp-{}", getrandom::u64().unwrap()));
        for path in ["EFI/ubuntu", "EFI/BOOT"] {
            fs::create_dir_all(root.join(path)).unwrap();
        }
        fs::write(root.join("EFI/ubuntu/grub.cfg"), "old").unwrap();
        let before = others(&root).unwrap();
        assert!(!has_loader(&root).unwrap());
        fs::create_dir(root.join("EFI/debian")).unwrap();
        fs::write(root.join("EFI/debian/grub.cfg"), "new").unwrap();
        assert!(has_loader(&root).unwrap());
        assert!(others(&root).unwrap() == before);
        fs::write(root.join("EFI/BOOT/BOOTX64.EFI"), "new").unwrap();
        assert!(others(&root).unwrap() != before);
        fs::remove_file(root.join("EFI/BOOT/BOOTX64.EFI")).unwrap();
        fs::write(root.join("EFI/ubuntu/grub.cfg"), "alt").unwrap();
        assert!(others(&root).unwrap() != before);
        fs::remove_dir_all(root).unwrap();
    }
}
