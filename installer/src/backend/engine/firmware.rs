//! Add one entry to the firmware's startup list and keep all others.
use super::Engine;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

const VARIABLES: &str = "/sys/firmware/efi/efivars";
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
const LABEL: &str = "A5OS";
const LOADER: &str = r"\EFI\debian\shimx64.efi";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Entries {
    boot: BTreeMap<u16, Vec<u8>>,
    order: Vec<u16>,
}

// A variable file starts with four bytes of attributes.
fn numbers(data: &[u8]) -> Option<Vec<u16>> {
    let value = data.get(4..)?;
    (value.len() % 2 == 0).then(|| {
        value
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect()
    })
}

fn entry_number(file: &str) -> Option<u16> {
    let digits = file
        .strip_prefix("Boot")?
        .strip_suffix(&format!("-{GLOBAL}"))?;
    (digits.len() == 4 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u16::from_str_radix(digits, 16).ok())
        .flatten()
}

fn label(data: &[u8]) -> Option<String> {
    // Attributes, load option flags and the path length precede the name.
    let name = numbers(data.get(6..)?.get(..data.len().saturating_sub(6) / 2 * 2)?)?;
    let end = name.iter().position(|&unit| unit == 0)?;
    let text: String = String::from_utf16_lossy(&name[..end])
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(24)
        .collect();
    (!text.trim().is_empty()).then_some(text)
}

fn read(root: &Path) -> Result<Entries> {
    let mut entries = Entries::default();
    for file in fs::read_dir(root)? {
        let file = file?;
        let name = file.file_name();
        let name = name.to_string_lossy();
        if let Some(number) = entry_number(&name) {
            entries.boot.insert(number, fs::read(file.path())?);
        } else if name == format!("BootOrder-{GLOBAL}") {
            entries.order = numbers(&fs::read(file.path())?).context("Invalid BootOrder")?;
        }
    }
    Ok(entries)
}

// A boot entry names its EFI partition by the partition's own ID. The first
// three groups are stored in little-endian order.
fn partition_id(uuid: &str) -> Option<Vec<u8>> {
    let hex: Vec<u8> = uuid.bytes().filter(|b| *b != b'-').collect();
    let mut id = hex
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect::<Option<Vec<_>>>()?;
    if id.len() != 16 {
        return None;
    }
    id[..4].reverse();
    id[4..6].reverse();
    id[6..8].reverse();
    Some(id)
}

fn first_on(entries: &Entries, uuid: &str) -> Option<String> {
    let id = partition_id(uuid)?;
    entries
        .order
        .iter()
        .filter_map(|number| entries.boot.get(number))
        .find(|data| data.windows(id.len()).any(|part| part == id))
        .and_then(|data| label(data))
}

/// The system that starts from this EFI partition without a choice. The
/// installer's own medium can precede it in the list while it is connected.
pub(crate) fn current_default(uuid: &str) -> Option<String> {
    first_on(&read(Path::new(VARIABLES)).ok()?, uuid)
}

fn wanted(before: &Entries, number: u16, first: bool) -> Vec<u16> {
    let mut order: Vec<_> = before
        .order
        .iter()
        .copied()
        .filter(|&n| n != number)
        .collect();
    order.insert(if first { 0 } else { order.len() }, number);
    order
}

/// Another A5OS may already have an entry. Two equal names in the startup
/// menu would leave the choice to luck.
fn free_label(entries: &Entries) -> String {
    let taken: Vec<_> = entries
        .boot
        .values()
        .filter_map(|data| label(data))
        .collect();
    std::iter::once(LABEL.to_owned())
        .chain((2..).map(|n| format!("{LABEL} {n}")))
        .find(|name| !taken.iter().any(|other| other.eq_ignore_ascii_case(name)))
        .unwrap()
}

fn list(order: &[u16]) -> String {
    let hex: Vec<_> = order.iter().map(|n| format!("{n:04X}")).collect();
    hex.join(",")
}

impl Engine {
    /// Run after the new system is complete on disk. The caller treats a
    /// failure as advice to the user, since the installation itself is done.
    pub(super) fn add_entry(&self, disk: &str, partition: &str, first: bool) -> Result<String> {
        let root = Path::new(VARIABLES);
        let before = read(root)?;
        let name = free_label(&before);
        let number = partition.trim_start_matches(disk).trim_start_matches('p');
        ensure!(
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()),
            "Unexpected EFI partition."
        );
        // Without --create-only the new entry would move to the front.
        self.run(
            "efibootmgr",
            &[
                "--quiet",
                "--create-only",
                "--disk",
                disk,
                "--part",
                number,
                "--label",
                &name,
                "--loader",
                LOADER,
            ],
            None,
        )?;
        let created = read(root)?;
        let new: Vec<_> = created
            .boot
            .keys()
            .filter(|n| !before.boot.contains_key(n))
            .copied()
            .collect();
        let [new] = new[..] else {
            anyhow::bail!("The firmware did not add a single entry.");
        };
        let result = self.place_entry(root, &before, new, &name, first);
        if result.is_err() {
            // Leave the firmware exactly as it was.
            let _ = self.run(
                "efibootmgr",
                &[
                    "--quiet",
                    "--bootnum",
                    &format!("{new:04X}"),
                    "--delete-bootnum",
                ],
                None,
            );
            if read(root).is_ok_and(|now| now.order != before.order) && !before.order.is_empty() {
                let _ = self.run(
                    "efibootmgr",
                    &["--quiet", "--bootorder", &list(&before.order)],
                    None,
                );
            }
        }
        result.map(|()| name)
    }

    fn place_entry(
        &self,
        root: &Path,
        before: &Entries,
        new: u16,
        name: &str,
        first: bool,
    ) -> Result<()> {
        let order = wanted(before, new, first);
        self.run(
            "efibootmgr",
            &["--quiet", "--bootorder", &list(&order)],
            None,
        )?;
        let after = read(root)?;
        ensure!(
            after.order == order
                && before
                    .boot
                    .iter()
                    .all(|(number, data)| after.boot.get(number) == Some(data))
                && after.boot.len() == before.boot.len() + 1
                && label(&after.boot[&new]).as_deref() == Some(name),
            "The firmware changed another entry."
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(name: &str) -> Vec<u8> {
        let mut data = vec![7, 0, 0, 0, 1, 0, 0, 0, 0x62, 0];
        data.extend(name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        data.extend([4, 1, 42, 0]);
        data
    }

    #[test]
    fn reads_entries_and_keeps_the_other_system_first() {
        let root = std::env::temp_dir().join(format!("a5os-vars-{}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join(format!("Boot0003-{GLOBAL}")), option("Ubuntu")).unwrap();
        fs::write(
            root.join(format!("Boot000A-{GLOBAL}")),
            option("Disk\u{1b}[2J"),
        )
        .unwrap();
        fs::write(
            root.join(format!("BootOrder-{GLOBAL}")),
            [7, 0, 0, 0, 3, 0, 10, 0],
        )
        .unwrap();
        fs::write(
            root.join(format!("BootCurrent-{GLOBAL}")),
            [6, 0, 0, 0, 3, 0],
        )
        .unwrap();
        fs::write(root.join("Boot0004-other"), "x").unwrap();
        let entries = read(&root).unwrap();
        assert_eq!(entries.order, [3, 10]);
        assert_eq!(entries.boot.len(), 2);
        assert_eq!(label(&entries.boot[&3]).unwrap(), "Ubuntu");
        assert_eq!(label(&entries.boot[&10]).unwrap(), "Disk[2J");
        // The stick at the front is not the system on this disk.
        let mut on_disk = entries.clone();
        let id = "12345678-9ABC-4DEF-8123-456789ABCDEF";
        let bytes = [
            0x78, 0x56, 0x34, 0x12, 0xbc, 0x9a, 0xef, 0x4d, 0x81, 0x23, 0x45, 0x67, 0x89, 0xab,
            0xcd, 0xef,
        ];
        assert_eq!(partition_id(id).unwrap(), bytes);
        assert_eq!(first_on(&on_disk, id), None);
        on_disk.boot.get_mut(&10).unwrap().extend(bytes);
        assert_eq!(first_on(&on_disk, id).unwrap(), "Disk[2J");
        assert_eq!(partition_id("none"), None);
        assert_eq!(wanted(&entries, 4, false), [3, 10, 4]);
        assert_eq!(wanted(&entries, 4, true), [4, 3, 10]);
        assert_eq!(wanted(&Entries::default(), 0, false), [0]);
        assert_eq!(list(&[4, 10]), "0004,000A");
        assert_eq!(free_label(&entries), "A5OS");
        let mut taken = entries.clone();
        taken.boot.insert(1, option("A5OS"));
        assert_eq!(free_label(&taken), "A5OS 2");
        taken.boot.insert(2, option("a5os 2"));
        assert_eq!(free_label(&taken), "A5OS 3");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_variables_are_not_trusted() {
        assert_eq!(numbers(&[7, 0, 0]), None);
        assert_eq!(numbers(&[7, 0, 0, 0, 1]), None);
        for name in [
            "Boot12-x",
            "BootOrder",
            "Boot00G1-8be4df61-93ca-11d2-aa0d-00e098032b8c",
        ] {
            assert_eq!(entry_number(name), None);
        }
        assert_eq!(label(&[7, 0, 0, 0]), None);
        assert_eq!(label(&option("")), None);
    }
}
