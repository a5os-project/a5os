//! Find room beside other systems. Everything in this file only reads.
//! engine/beside.rs creates the new partitions after F10.
use super::{Disk, GIB, output};
use serde::Deserialize;
use std::fs;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::process::{Command, Stdio};

const MIB: u64 = 1 << 20;
pub(super) const ROOM: u64 = 64 * GIB;
const ESP_ROOM: u64 = 200 * MIB;
const ESP: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
// Leave room in the default table of 128 entries for the two new ones.
const ENTRIES: usize = 120;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Entry {
    pub node: String,
    pub start: u64,
    pub size: u64,
    #[serde(rename = "type")]
    pub kind: String,
    pub uuid: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub attrs: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub(super) struct Table {
    pub label: String,
    pub id: String,
    pub firstlba: u64,
    pub lastlba: u64,
    pub sectorsize: u64,
    #[serde(default)]
    pub partitions: Vec<Entry>,
}

/// Setup writes this into EFI/debian before the loader and removes it as its
/// very last write. It tells an interrupted installation from a finished one.
pub(super) const UNFINISHED: &str = "a5os-setup";
/// The names of the partitions that setup creates beside another system.
pub(super) const NAMES: [&str; 2] = ["A5OS", "A5OS boot"];

/// What setup finds on a disk before anyone decides about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    /// No partitions, no signature and nothing but zeros in every sample.
    Empty,
    Room(Box<Space>),
    Held(Held),
}

/// A disk that is in use and has no room for A5OS. In plain words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub found: String,
    pub reason: String,
    pub advice: String,
}

impl Held {
    fn new(found: impl Into<String>, reason: impl Into<String>, advice: &str) -> Self {
        Self {
            found: found.into(),
            reason: reason.into(),
            advice: advice.into(),
        }
    }

    pub fn demo() -> Self {
        interrupted(holds(&["Example Linux".into()], 4), true, true)
    }
}

/// One unallocated region on a disk that keeps everything else it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Space {
    pub(super) table: Table,
    // In sectors of the disk's own size, aligned to whole MiB.
    pub(super) start: u64,
    pub(super) size: u64,
    pub(super) esp: Entry,
    systems: Vec<String>,
    // The firmware's name for the system that starts from here now.
    pub starts: Option<String>,
}

impl Space {
    pub fn demo() -> Self {
        let entry = |number: u32, start, size, kind: &str| Entry {
            node: format!("/dev/vda{number}"),
            start,
            size,
            kind: kind.into(),
            uuid: format!("00000000-0000-4000-8000-00000000000{number}"),
            name: String::new(),
            attrs: String::new(),
        };
        let esp = entry(1, 2048, 2_097_152, ESP);
        let table = Table {
            label: "gpt".into(),
            id: "00000000-0000-4000-8000-000000000000".into(),
            firstlba: 34,
            lastlba: 1_073_741_790,
            sectorsize: 512,
            partitions: vec![
                esp.clone(),
                entry(
                    2,
                    2_099_200,
                    545_259_520,
                    "0FC63DAF-8483-4772-8E79-3D69D8477DE4",
                ),
            ],
        };
        let (start, size) = room(&table).unwrap();
        Self {
            table,
            start,
            size,
            esp,
            systems: vec!["Example Linux".into()],
            starts: Some("Example Linux".into()),
        }
    }

    pub fn bytes(&self) -> u64 {
        self.size * self.table.sectorsize
    }

    pub fn capacity(&self) -> String {
        format!("{:.1} GiB", self.bytes() as f64 / GIB as f64)
    }

    /// The systems that the EFI partition can start, in plain words.
    pub fn systems(&self) -> String {
        match self.systems.as_slice() {
            [] => "Your other data".into(),
            names => names.join(", "),
        }
    }

    pub fn count(&self) -> usize {
        self.table.partitions.len()
    }

    pub fn found(&self) -> String {
        holds(&self.systems, self.count())
    }

    /// Name, size and use of each partition that stays.
    pub fn kept(&self) -> Vec<(String, String, &'static str)> {
        let mut entries: Vec<_> = self.table.partitions.iter().collect();
        entries.sort_by_key(|entry| entry.start);
        entries
            .into_iter()
            .map(|entry| {
                let bytes = entry.size * self.table.sectorsize;
                let size = if bytes < GIB {
                    format!("{} MiB", bytes / MIB)
                } else {
                    format!("{:.1} GiB", bytes as f64 / GIB as f64)
                };
                let name = entry.node.trim_start_matches("/dev/").to_owned();
                (name, size, purpose(&entry.kind))
            })
            .collect()
    }
}

fn purpose(kind: &str) -> &'static str {
    match kind {
        ESP => "Startup files, shared",
        "0FC63DAF-8483-4772-8E79-3D69D8477DE4" | "4F68BCE3-E8CD-4DB1-96E7-FBCAF984B709" => "Linux",
        "BC13C2FF-59E6-4262-A352-B275FD6F7172" => "Linux startup",
        "0657FD6D-A4AB-43C4-84E5-0933C84B4F4F" => "Linux swap",
        "933AC7E1-2EB4-4F13-B844-0E14E2AEF915" => "Linux home",
        "E6D6D379-F507-44C2-A23C-238F2A3DF928" => "Linux volumes",
        "CA7D7CCB-63ED-4C53-861C-1742536059CC" => "Linux encrypted",
        "EBD0A0A2-B9E5-4433-87C0-68B6B72699C7" => "Windows or data",
        "E3C9E316-0B5C-4DB8-817D-F92DF00215AE" => "Windows reserved",
        "DE94BBA4-06D1-4D40-A16A-BFD50179D6AC" => "Windows recovery",
        _ => "Other",
    }
}

fn parse(json: &str) -> Option<Table> {
    #[derive(Deserialize)]
    struct Output {
        partitiontable: Table,
    }
    let table = serde_json::from_str::<Output>(json).ok()?.partitiontable;
    let end = table.lastlba.checked_add(1)?;
    let mut entries: Vec<_> = table.partitions.iter().collect();
    entries.sort_by_key(|entry| entry.start);
    let mut cursor = table.firstlba;
    for entry in entries {
        // Overlapping or misplaced entries mean that the table cannot be
        // trusted to say which space is free.
        if entry.start < cursor || entry.size == 0 {
            return None;
        }
        cursor = entry.start.checked_add(entry.size)?;
    }
    (table.label == "gpt" && [512, 4096].contains(&table.sectorsize) && cursor <= end)
        .then_some(table)
}

/// Read the table without changing the disk. None unless it is a sound GPT.
pub(super) fn table(path: &str) -> Option<Table> {
    let sound = Command::new("sfdisk")
        .args(["--verify", "--quiet", path])
        .stdin(Stdio::null())
        .output()
        .is_ok_and(|result| result.status.success());
    sound
        .then(|| output("sfdisk", &["--json", path]).ok())
        .flatten()
        .and_then(|json| parse(&json))
}

fn holds(systems: &[String], partitions: usize) -> String {
    let parts = match partitions {
        1 => "1 partition".to_owned(),
        n => format!("{n} partitions"),
    };
    match systems {
        [] => format!("It holds {parts}."),
        names => format!("It holds {} and has {parts}.", names.join(", ")),
    }
}

fn interrupted(found: String, partitions: bool, others: bool) -> Held {
    Held::new(
        found,
        if partitions {
            "An earlier installation of A5OS was interrupted. Its unfinished partitions take up the free space."
        } else {
            "An earlier installation of A5OS was interrupted and left unfinished startup files."
        },
        if others {
            "Start your other system. Delete the partitions named A5OS and the folder EFI/debian there, then start setup again. The commands are in the README under Interrupted installation."
        } else {
            "If you need nothing else on this disk, erase it. Otherwise delete the partitions named A5OS and the folder EFI/debian from another system first. See the README under Interrupted installation."
        },
    )
}

/// All unallocated regions, aligned to whole MiB.
fn gaps(table: &Table) -> Vec<(u64, u64)> {
    let unit = MIB / table.sectorsize;
    let mut entries: Vec<_> = table.partitions.iter().collect();
    entries.sort_by_key(|entry| entry.start);
    let mut found = Vec::new();
    let mut cursor = table.firstlba;
    for next in entries
        .iter()
        .map(|entry| (entry.start, entry.start + entry.size))
        .chain([(table.lastlba + 1, table.lastlba + 1)])
    {
        let start = cursor.next_multiple_of(unit);
        let end = next.0 / unit * unit;
        if end > start {
            found.push((start, end - start));
        }
        cursor = next.1;
    }
    found
}

fn room(table: &Table) -> Result<(u64, u64), String> {
    let bytes = |gap: &(u64, u64)| gap.1 * table.sectorsize;
    let mut free = gaps(table);
    let fits: Vec<_> = free.iter().copied().filter(|g| bytes(g) >= ROOM).collect();
    if let [region] = fits.as_slice() {
        return Ok(*region);
    }
    // Small gaps between partitions are normal and not worth a word.
    free.retain(|gap| bytes(gap) >= GIB);
    let largest = free.iter().map(bytes).max().unwrap_or(0) as f64 / GIB as f64;
    Err(match (fits.len(), free.len()) {
        (0, 0) => "There is no free space. Partitions fill the whole disk.".into(),
        (0, 1) => {
            format!("The free space is too small. It has {largest:.1} GiB and A5OS needs 64 GiB.")
        }
        (0, parts) => format!(
            "The free space is split into {parts} parts. The largest has {largest:.1} GiB and A5OS needs 64 GiB in one piece."
        ),
        (areas, _) => format!(
            "The disk has {areas} separate free areas of 64 GiB or more. Setup cannot tell which one to use."
        ),
    })
}

fn system(name: &str) -> Option<String> {
    let known = match name.to_ascii_lowercase().as_str() {
        // Fallback loaders and vendor tools do not identify a system. Neither
        // does the A5OS tool that makes room.
        "boot" | "tools" | "hp" | "dell" | "lenovo" | "a5os-room" => return None,
        "ubuntu" => "Ubuntu",
        "microsoft" => "Windows",
        "fedora" => "Fedora",
        "arch" => "Arch Linux",
        "opensuse" => "openSUSE",
        "systemd" => "Linux",
        "debian" => "Debian or A5OS",
        _ => "",
    };
    if !known.is_empty() {
        return Some(known.into());
    }
    let shown: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || " ._-".contains(*c))
        .take(16)
        .collect();
    (!shown.is_empty()).then_some(shown)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Startup {
    systems: Vec<String>,
    debian: bool,
    unfinished: bool,
    room: bool,
}

/// Look at the existing EFI partition. A FAT mount without write access
/// leaves the disk alone. It ends before anyone can press F10.
fn startup_files(node: &str) -> Option<Startup> {
    const PLACE: &str = "/run/a5os-esp";
    let tool = |name: &str, args: &[&str]| {
        Command::new(name)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let _ = fs::create_dir(PLACE);
    if !tool(
        "mount",
        &[
            "-t",
            "vfat",
            "-o",
            "ro,nosuid,nodev,noexec,umask=0077",
            node,
            PLACE,
        ],
    ) {
        return None;
    }
    let result = startup(Path::new(PLACE));
    if !tool("umount", &[PLACE]) {
        return None;
    }
    let _ = fs::remove_dir(PLACE);
    result
}

fn startup(root: &Path) -> Option<Startup> {
    let space = rustix::fs::statvfs(root).ok()?;
    let mut found = Startup {
        room: space.f_bavail * space.f_frsize >= ESP_ROOM,
        ..Startup::default()
    };
    let entries = match fs::read_dir(root.join("EFI")) {
        Ok(entries) => entries,
        // A new EFI partition, for example of an interrupted installation.
        Err(error) if error.kind() == ErrorKind::NotFound => return Some(found),
        Err(_) => return None,
    };
    for entry in entries {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.eq_ignore_ascii_case("debian") {
            found.debian = true;
            found.unfinished = fs::read_dir(entry.path())
                .ok()?
                .flatten()
                .any(|file| file.file_name().eq_ignore_ascii_case(UNFINISHED));
        }
        found.systems.extend(system(&name));
    }
    if found.unfinished {
        found
            .systems
            .retain(|name| Some(name) != system("debian").as_ref());
    }
    found.systems.sort();
    found.systems.dedup();
    Some(found)
}

const ELSEWHERE: &str = "Make room in your other system first, or choose another disk.";
const BACKUP: &str = "Choose another disk, or back up its files and erase it.";

/// What a file system or volume without partitions is called.
fn volume(kind: &str) -> String {
    match kind {
        "crypto_LUKS" | "BitLocker" => "an encrypted volume".into(),
        "LVM2_member" => "a part of an LVM volume".into(),
        "linux_raid_member" | "isw_raid_member" | "ddf_raid_member" => "a part of a RAID".into(),
        "iso9660" | "udf" => "an installation medium".into(),
        "swap" => "swap space".into(),
        name => format!("the file system {name}"),
    }
}

/// The signatures on the disk itself. None when it cannot be read or when the
/// signatures contradict each other.
fn probe(path: &str) -> Option<(Option<String>, Option<String>)> {
    // blkid gives the same answer for an empty and an unreadable disk.
    let mut first = [0; 4096];
    fs::File::open(path).ok()?.read_exact(&mut first).ok()?;
    let result = Command::new("blkid")
        .args(["--probe", "--output", "export", path])
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&result.stdout);
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
            .map(str::to_owned)
    };
    match result.status.code() {
        Some(0) => Some((value("PTTYPE"), value("TYPE"))),
        Some(2) => Some((None, None)),
        _ => None,
    }
}

/// Read the first MiB, the last block and samples in between.
fn blank(path: &str) -> bool {
    const BLOCK: u64 = 4096;
    let read = || -> std::io::Result<bool> {
        let mut disk = fs::File::open(path)?;
        let blocks = disk.seek(SeekFrom::End(0))? / BLOCK;
        let mut data = vec![0; MIB as usize];
        disk.read_exact_at(&mut data, 0)?;
        let mut zero = data.iter().all(|b| *b == 0);
        data.truncate(BLOCK as usize);
        for sample in 1..=128 {
            disk.read_exact_at(&mut data, (blocks - 1) * sample / 128 * BLOCK)?;
            zero &= data.iter().all(|b| *b == 0);
        }
        Ok(zero)
    };
    read().unwrap_or(false)
}

/// Look without changing anything. Whatever is unclear counts as contents.
pub fn find(disk: &Disk) -> Contents {
    let path = disk.path.as_str();
    let held = |found: &str, reason: &str, advice| Contents::Held(Held::new(found, reason, advice));
    let Some((table_kind, kind)) = probe(path) else {
        return held(
            "It holds data that setup cannot identify.",
            "Setup cannot tell what would be lost, or which space is free.",
            BACKUP,
        );
    };
    let bare = || match &kind {
        None => Contents::Empty,
        Some(kind) => held(
            &format!("It holds {} without partitions.", volume(kind)),
            "A5OS can only share a disk that has GPT partitions.",
            BACKUP,
        ),
    };
    let damaged = || {
        held(
            "It has a partition table that is damaged.",
            "Setup cannot tell which space is free.",
            "Repair it in your other system first, or choose another disk.",
        )
    };
    match table_kind.as_deref() {
        // Encryption without a header, for example, looks like this.
        None if kind.is_none() && !blank(path) => held(
            "It holds data that setup does not recognize.",
            "It can be encrypted or belong to an unusual system. A5OS can only share a disk with GPT.",
            BACKUP,
        ),
        None => bare(),
        Some("gpt") => match table(path) {
            None => damaged(),
            Some(table) if table.partitions.is_empty() => bare(),
            Some(table) => share(table),
        },
        Some("PMBR") => damaged(),
        Some(_) => match output("sfdisk", &["--json", path])
            .ok()
            .and_then(|j| count(&j))
        {
            None => damaged(),
            Some(0) => bare(),
            Some(partitions) => held(
                &holds(&[], partitions),
                "Its partition table has the older MBR format. A5OS can only share a disk with GPT.",
                BACKUP,
            ),
        },
    }
}

fn count(json: &str) -> Option<usize> {
    let table = serde_json::from_str::<serde_json::Value>(json).ok()?;
    let table = table.get("partitiontable")?;
    Some(
        table
            .get("partitions")
            .and_then(|p| p.as_array())
            .map_or(0, Vec::len),
    )
}

fn share(table: Table) -> Contents {
    let mut loaders = table.partitions.iter().filter(|entry| entry.kind == ESP);
    let esp = match (loaders.next(), loaders.next()) {
        (Some(esp), None) => Some(esp.clone()),
        _ => None,
    };
    let startup = esp.as_ref().and_then(|esp| startup_files(&esp.node));
    let starts = esp
        .as_ref()
        .and_then(|esp| super::engine::firmware::current_default(&esp.uuid));
    judge(table, esp, startup, starts)
}

fn judge(
    table: Table,
    esp: Option<Entry>,
    startup: Option<Startup>,
    starts: Option<String>,
) -> Contents {
    let known = startup.clone().unwrap_or_default();
    let found = holds(&known.systems, table.partitions.len());
    let held = |reason: &str, advice: &str| Contents::Held(Held::new(&found, reason, advice));
    // Partitions with our names, but no finished loader that belongs to them.
    let ours = table
        .partitions
        .iter()
        .any(|entry| NAMES.contains(&entry.name.as_str()));
    if startup.is_some() && (known.unfinished || ours && !known.debian) {
        return Contents::Held(interrupted(found, ours, !known.systems.is_empty()));
    }
    if table.partitions.len() > ENTRIES {
        return held("The disk has too many partitions.", BACKUP);
    }
    let Some(esp) = esp else {
        return held(
            "To share a disk, A5OS needs exactly one EFI partition on it.",
            BACKUP,
        );
    };
    let Some(startup) = startup else {
        return held("The disk's EFI partition cannot be read.", BACKUP);
    };
    if startup.debian {
        return held(
            "Debian or A5OS is already on this disk. Setup cannot put a second one beside it.",
            "To start it, open the PC's startup menu, often F12.",
        );
    }
    let (start, size) = match room(&table) {
        Ok(region) => region,
        Err(reason) => return held(&reason, ELSEWHERE),
    };
    if !startup.room {
        return held("The disk's EFI partition needs 200 MiB free.", ELSEWHERE);
    }
    Contents::Room(Box::new(Space {
        starts,
        table,
        start,
        size,
        esp,
        systems: startup.systems,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    // The disk of the first real dual boot, with its free space at the end.
    pub(crate) const REAL: &str = r#"{"partitiontable": {"label": "gpt",
        "id": "C99830CD-5331-4C45-B572-7EEB841E585A", "device": "/dev/nvme0n1", "unit": "sectors",
        "firstlba": 34, "lastlba": 2000409230, "sectorsize": 512, "partitions": [
        {"node": "/dev/nvme0n1p1", "start": 2048, "size": 2201600,
         "type": "C12A7328-F81F-11D2-BA4B-00A0C93EC93B", "uuid": "EB70BCD6-FB44-48E7-BDF5-450808614884",
         "name": "EFI System Partition"},
        {"node": "/dev/nvme0n1p2", "start": 2203648, "size": 1473828864,
         "type": "0FC63DAF-8483-4772-8E79-3D69D8477DE4", "uuid": "9DC135D1-A355-423A-A079-D79E178C9B79",
         "attrs": "LegacyBIOSBootable"}]}}"#;

    fn with(change: impl FnOnce(&mut Table)) -> Table {
        let mut table = parse(REAL).unwrap();
        change(&mut table);
        table
    }

    #[test]
    fn only_systems_are_named() {
        assert_eq!(system("ubuntu").as_deref(), Some("Ubuntu"));
        assert_eq!(system("Other").as_deref(), Some("Other"));
        for name in ["BOOT", "Dell", "a5os-room", "A5OS-ROOM"] {
            assert_eq!(system(name), None, "{name}");
        }
    }

    #[test]
    fn finds_the_single_aligned_region_and_touches_no_partition() {
        let table = parse(REAL).unwrap();
        let (start, size) = room(&table).unwrap();
        let last = table.partitions[1].start + table.partitions[1].size;
        assert!(start >= last && start - last < 2048);
        assert!(start + size <= table.lastlba + 1);
        assert_eq!((start % 2048, size % 2048), (0, 0));
        assert!((size * 512).abs_diff(250 * GIB) < 2 * GIB);
        // Room between two partitions counts just as well.
        let middle = with(|t| {
            t.partitions[1].start = 1_000_001_536;
            t.partitions[1].size = 1_000_407_040;
        });
        let (start, size) = room(&middle).unwrap();
        assert_eq!(start, 2_203_648);
        assert!(start + size <= 1_000_001_536);
        let large = with(|t| {
            t.sectorsize = 4096;
            t.partitions.truncate(1);
        });
        assert_eq!(room(&large).unwrap().0 % 256, 0);
    }

    #[test]
    fn refuses_small_split_or_unsound_layouts() {
        let full = with(|t| t.partitions[1].size = 1_900_000_000);
        assert!(room(&full).unwrap_err().contains("64 GiB"));
        let split = with(|t| {
            t.partitions[1].start = 900_000_768;
            t.partitions[1].size = 400_000_000;
        });
        assert!(room(&split).unwrap_err().contains("2 separate free areas"));
        let pieces = with(|t| {
            t.partitions[1].start = 104_859_648;
            t.partitions[1].size = 1_790_689_280;
        });
        let reason = room(&pieces).unwrap_err();
        assert!(reason.contains("split into 2 parts"), "{reason}");
        assert!(reason.contains("in one piece"), "{reason}");
        let small = with(|t| t.partitions[1].size = 1_900_000_000);
        assert!(
            room(&small)
                .unwrap_err()
                .contains("too small. It has 46.8 GiB")
        );
        let none = with(|t| t.partitions[1].size = 2_000_409_231 - 2_203_648);
        assert!(room(&none).unwrap_err().contains("no free space"));
        for (from, to) in [
            ("\"gpt\"", "\"dos\""),
            // An overlap, an empty entry and one past the end of the disk.
            ("\"start\": 2203648", "\"start\": 4096"),
            ("\"size\": 2201600", "\"size\": 0"),
            ("\"size\": 1473828864", "\"size\": 2000000000"),
            ("\"sectorsize\": 512", "\"sectorsize\": 520"),
        ] {
            assert!(REAL.contains(from));
            assert!(parse(&REAL.replace(from, to)).is_none(), "{from}");
        }
        assert!(parse("sfdisk: no table").is_none());
    }

    fn judged(change: impl FnOnce(&mut Table), startup: Option<Startup>) -> Contents {
        let table = with(change);
        let esp = table.partitions.iter().find(|e| e.kind == ESP).cloned();
        judge(table, esp, startup, None)
    }

    fn ubuntu() -> Startup {
        Startup {
            systems: vec!["Ubuntu".into()],
            room: true,
            ..Startup::default()
        }
    }

    // What the first real rehearsal of a power cut left on the disk.
    fn leftovers(table: &mut Table) {
        let mut start = 1_476_034_560;
        for (name, size) in [("A5OS boot", 4_194_304), ("A5OS", 520_000_000)] {
            table.partitions.push(Entry {
                node: String::new(),
                start,
                size,
                kind: "0FC63DAF-8483-4772-8E79-3D69D8477DE4".into(),
                uuid: name.into(),
                name: name.into(),
                attrs: String::new(),
            });
            start += size;
        }
    }

    #[test]
    fn an_interrupted_installation_is_recognized_and_a_finished_one_is_not() {
        let reason = |contents: Contents| match contents {
            Contents::Held(held) => format!("{} {} {}", held.found, held.reason, held.advice),
            other => panic!("{other:?}"),
        };
        let debian = |unfinished| Startup {
            debian: true,
            unfinished,
            ..ubuntu()
        };
        // Before the loader, in the middle of it, and right before the end.
        for startup in [ubuntu(), debian(true)] {
            let text = reason(judged(leftovers, Some(startup)));
            for needle in [
                "It holds Ubuntu and has 4 partitions.",
                "was interrupted",
                "Delete the partitions named A5OS and the folder EFI/debian",
                "Interrupted installation",
            ] {
                assert!(text.contains(needle), "{needle}: {text}");
            }
        }
        // Nothing else that starts. Then erasing can be the way out.
        let alone = Startup {
            systems: Vec::new(),
            ..debian(true)
        };
        let text = reason(judged(leftovers, Some(alone)));
        assert!(
            text.contains("nothing else on this disk, erase it"),
            "{text}"
        );
        assert!(!text.contains("Start your other system"), "{text}");
        let text = reason(judged(|_| {}, Some(debian(true))));
        assert!(text.contains("left unfinished startup files"), "{text}");
        let text = reason(judged(leftovers, Some(debian(false))));
        assert!(text.contains("already on this disk"), "{text}");
        assert!(!text.contains("interrupted"), "{text}");
        assert!(matches!(judged(|_| {}, Some(ubuntu())), Contents::Room(_)));
    }

    #[test]
    fn every_other_obstacle_is_named() {
        let cases: [(&str, Contents); 6] = [
            ("cannot be read", judged(|_| {}, None)),
            (
                "exactly one EFI partition",
                judged(|t| t.partitions[0].kind = "x".into(), Some(ubuntu())),
            ),
            (
                "200 MiB",
                judged(
                    |_| {},
                    Some(Startup {
                        room: false,
                        ..ubuntu()
                    }),
                ),
            ),
            (
                "too small",
                judged(|t| t.partitions[1].size = 1_900_000_000, Some(ubuntu())),
            ),
            (
                "too many partitions",
                judged(
                    |t| {
                        let last = t.partitions[1].clone();
                        t.partitions.resize(121, last);
                    },
                    Some(ubuntu()),
                ),
            ),
            (
                "already on this disk",
                judged(
                    |_| {},
                    Some(Startup {
                        debian: true,
                        ..ubuntu()
                    }),
                ),
            ),
        ];
        for (needle, contents) in cases {
            let Contents::Held(held) = contents else {
                panic!("{needle}");
            };
            assert!(held.reason.contains(needle), "{needle}: {}", held.reason);
            assert!(!held.advice.is_empty() && held.found.starts_with("It holds "));
        }
    }

    #[test]
    fn startup_files_tell_a_finished_loader_from_an_unfinished_one() {
        let root = std::env::temp_dir().join(format!("a5os-esp-{}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        // A freshly formatted EFI partition has no folder at all.
        let found = startup(&root).unwrap();
        assert!(found.systems.is_empty() && !found.debian);
        for folder in ["EFI/BOOT", "EFI/ubuntu", "EFI/Debian"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let found = startup(&root).unwrap();
        assert!(found.debian && !found.unfinished);
        assert_eq!(found.systems, ["Debian or A5OS", "Ubuntu"]);
        fs::write(root.join("EFI/Debian").join(UNFINISHED.to_uppercase()), "").unwrap();
        let found = startup(&root).unwrap();
        assert!(found.debian && found.unfinished);
        assert_eq!(found.systems, ["Ubuntu"]);
        fs::remove_dir_all(root).unwrap();
    }

    // The real tools on image files. Only an empty disk may count as empty.
    #[test]
    fn only_an_empty_disk_is_empty() {
        let path = std::env::temp_dir().join(format!("a5os-disk-{}", getrandom::u64().unwrap()));
        let mut disk = Disk::demo();
        disk.path = path.to_str().unwrap().into();
        let run = |tool: &str, args: &[&str], input: &str| {
            use std::io::Write;
            let mut child = Command::new(tool)
                .args(args)
                .arg(&path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(input.as_bytes())
                .unwrap();
            assert!(child.wait().unwrap().success(), "{tool}");
        };
        let fresh = || {
            let _ = fs::remove_file(&path);
            fs::File::create(&path).unwrap().set_len(1 << 30).unwrap();
        };
        let found = || match find(&disk) {
            Contents::Held(held) => format!("{} {}", held.found, held.reason),
            Contents::Empty => "empty".into(),
            Contents::Room(_) => "room".into(),
        };
        assert!(found().contains("cannot identify"), "missing disk");
        fresh();
        assert_eq!(found(), "empty");
        for label in ["gpt", "dos"] {
            fresh();
            run("sfdisk", &["-q"], &format!("label: {label}\n"));
            assert_eq!(found(), "empty", "{label} without partitions");
        }
        run("sfdisk", &["-q"], "label: dos\n,100M\n,\n");
        assert!(found().contains("It holds 2 partitions. Its partition table has the older MBR"));
        fresh();
        run("sfdisk", &["-q"], "label: gpt\n,100M,U\n,,L\n");
        assert!(found().contains("It holds 2 partitions."), "{}", found());
        fresh();
        run("mkswap", &["-q"], "");
        assert!(found().contains("It holds swap space without partitions."));
        // Old data without any signature, only somewhere in the middle.
        for offset in [0, 600 * MIB] {
            fresh();
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.write_all_at(&vec![0xa5; 8 << 20], offset).unwrap();
            assert!(found().contains("does not recognize"), "{offset}");
        }
        // Too short to read, like a disk that fails.
        fs::write(&path, [0; 100]).unwrap();
        assert!(
            found().contains("cannot identify"),
            "a disk that cannot be read"
        );
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn says_what_stays_in_plain_words() {
        assert_eq!(system("ubuntu").unwrap(), "Ubuntu");
        assert_eq!(system("Microsoft").unwrap(), "Windows");
        assert_eq!(system("BOOT"), None);
        assert_eq!(system("my\x1b[31mos").unwrap(), "my31mos");
        let table = parse(REAL).unwrap();
        let (start, size) = room(&table).unwrap();
        let space = Space {
            esp: table.partitions[0].clone(),
            table,
            start,
            size,
            systems: vec!["Ubuntu".into()],
            starts: None,
        };
        assert_eq!(space.count(), 2);
        assert_eq!(space.systems(), "Ubuntu");
        assert_eq!(
            space.kept(),
            [
                (
                    "nvme0n1p1".to_owned(),
                    "1.0 GiB".to_owned(),
                    "Startup files, shared"
                ),
                ("nvme0n1p2".to_owned(), "702.8 GiB".to_owned(), "Linux"),
            ]
        );
    }
}
