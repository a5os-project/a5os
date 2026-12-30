//! Only the interactive wizard can enter the installation backend.
mod engine;
mod space;
use crate::keys::Keys;
use crate::verify::{self, Verification};
use anyhow::{Result, anyhow, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha_crypt::{Algorithm, Params, PasswordHasher, ShaCrypt};
use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::Command;

pub use space::{Contents, Held, Space, find as inspect};

const RUNTIME: &str = "/run/a5os-installer";
// live-boot mounts the medium here. The desktop lives outside /live, because
// live-boot would stack any filesystem image it finds there onto the console.
const MEDIUM: &str = "/run/live/medium";
const IMAGE: &str = "/run/live/medium/a5os/a5os.squashfs";
pub(crate) const PACKED: &str = "/run/live/medium/a5os/a5os.btrfs.zst";
pub(crate) const PREFLIGHT: &str = "/usr/lib/a5os-installer/desktop";
const GIB: u64 = 1 << 30;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Disk {
    pub path: String,
    model: String,
    size: u64,
    serial: String,
    sequence: u64,
}

impl Disk {
    pub fn demo() -> Self {
        Self {
            path: "/dev/vda".into(),
            model: "Preview SSD".into(),
            size: 512 * GIB,
            serial: "A5OS-DEMO0001".into(),
            sequence: 1,
        }
    }

    pub fn model(&self) -> &str {
        match self.model.trim() {
            "" if self.path.starts_with("/dev/vd") => "Virtual disk",
            "" if self.path.starts_with("/dev/nvme") => "NVMe drive",
            "" => "Internal drive",
            model => model,
        }
    }

    pub fn capacity(&self) -> String {
        format!("{:.1} GiB", self.size as f64 / GIB as f64)
    }

    /// Some disks cannot drop old data on request. The real answer comes from
    /// the attempt. This one lets the encryption page warn before F10.
    pub fn can_discard(&self) -> bool {
        self.path == Self::demo().path && self.serial == Self::demo().serial
            || fs::read_to_string(format!(
                "/sys/block/{}/queue/discard_max_bytes",
                &self.path[5..]
            ))
            .is_ok_and(|bytes| bytes.trim() != "0")
    }

    pub fn serial_suffix(&self) -> &str {
        &self.serial[self.serial.len().saturating_sub(8)..]
    }
}

#[derive(Deserialize)]
struct Device {
    path: String,
    size: u64,
    model: Option<String>,
    tran: Option<String>,
    #[serde(rename = "type")]
    kind: String,
    ro: bool,
    rm: bool,
    hotplug: bool,
    mountpoints: Vec<Option<String>>,
    #[serde(default)]
    children: Vec<Device>,
}

impl Device {
    fn unused(&self) -> bool {
        // Exclude mounted partitions, active swap, LVM, RAID and dm-crypt mappings.
        matches!(self.kind.as_str(), "part" | "disk")
            && self.mountpoints.iter().all(Option::is_none)
            && self.children.iter().all(Device::unused)
    }
    fn eligible(&self) -> bool {
        self.kind == "disk"
            && self.unused()
            && self.size >= 32 * GIB
            && !self.ro
            && !self.rm
            && !self.hotplug
            && self.tran.as_deref() != Some("usb")
            && ["/dev/sd", "/dev/vd", "/dev/nvme", "/dev/mmcblk"]
                .iter()
                .any(|p| self.path.starts_with(p))
            && self.path[5..].bytes().all(|b| b.is_ascii_alphanumeric())
    }
}

fn output(cmd: &str, args: &[&str]) -> Result<String> {
    let result = Command::new(cmd).args(args).output()?;
    ensure!(
        result.status.success(),
        "Could not check the installer environment."
    );
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

fn inventory(data: &str, identify: impl Fn(&str) -> Result<String>) -> Result<Vec<Disk>> {
    #[derive(Deserialize)]
    struct Inventory {
        blockdevices: Vec<Device>,
    }
    let mut disks = Vec::new();
    for device in serde_json::from_str::<Inventory>(data)?.blockdevices {
        if !device.eligible() {
            continue;
        }
        // The kernel disk sequence also changes on removal and reattachment.
        let properties = identify(&device.path)?;
        let Some(sequence) = properties
            .lines()
            .find_map(|s| s.strip_prefix("DISKSEQ="))
            .and_then(|v| v.parse().ok())
        else {
            continue;
        };
        let Some(serial) = properties
            .lines()
            .find_map(|s| s.strip_prefix("ID_SERIAL="))
        else {
            continue;
        };
        if serial.is_empty()
            || serial.len() > 256
            || !serial
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._:+-".contains(&b))
        {
            continue;
        }
        let model = device
            .model
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_graphic() || *c == ' ')
            .take(22)
            .collect();
        disks.push(Disk {
            path: device.path,
            size: device.size,
            model,
            serial: serial.into(),
            sequence,
        });
    }
    Ok(disks)
}

pub fn disks() -> Result<Vec<Disk>> {
    let data = output(
        "lsblk",
        &[
            "--json",
            "--tree",
            "--bytes",
            "--output",
            "NAME,PATH,SIZE,TYPE,MODEL,TRAN,RM,RO,HOTPLUG,MOUNTPOINTS",
        ],
    )?;
    inventory(&data, |path| {
        output("udevadm", &["info", "--query=property", "--name", path])
    })
}

fn catalog_ok(catalog: &Value, packed: bool) -> bool {
    let Some([item]) = catalog["sources"].as_array().map(Vec::as_slice) else {
        return false;
    };
    catalog["version"] == 2
        && item["default"] == true
        && item["id"] == "a5os"
        && item["type"] == "fsimage"
        && item["path"]
            == if packed {
                "a5os.btrfs.zst"
            } else {
                "a5os.squashfs"
            }
        && item["variant"] == "desktop"
        && item["variations"].is_null()
        && (item["preinstalled_langs"].is_null() || item["preinstalled_langs"] == json!([]))
}

// Options that make live-boot take its system from a network, another disk
// or a file on one, keep changes on a disk, or activate swap found there.
const FOREIGN: [&str; 22] = [
    "live-boot.",
    "live-media",
    "bootfrom=",
    "fromiso=",
    "isofrom=",
    "findiso=",
    "persistence",
    "persistent",
    "toram",
    "todisk",
    "fetch=",
    "httpfs=",
    "ftpfs=",
    "iscsi=",
    "netboot",
    "nfs",
    "ip=",
    "module=",
    "plainroot",
    "exposedroot",
    "swap",
    "root=",
];

fn boot_ok(cmdline: &str) -> bool {
    let flags: Vec<_> = cmdline.split_ascii_whitespace().collect();
    [
        "boot=live",
        "nopersistence",
        "a5os.install=1",
        "systemd.unit=a5os-installer.target",
    ]
    .iter()
    .all(|flag| flags.contains(flag))
        && !flags
            .iter()
            .any(|f| f.contains("autoinstall") || FOREIGN.iter().any(|name| f.starts_with(name)))
}

// Read one kernel snapshot for all three checks. Mountinfo field 5 is the
// mount point, and the filesystem type follows a variable list of fields
// terminated by " - ". Reject stacked mounts just as we reject missing ones.
fn mounts_ok(table: &str) -> bool {
    [("/", "overlay"), (MEDIUM, "iso9660"), ("/run", "tmpfs")]
        .into_iter()
        .all(|(path, expected)| {
            let mut rows = table
                .lines()
                .filter(|row| row.split_ascii_whitespace().nth(4) == Some(path));
            let kind = rows
                .next()
                .and_then(|row| row.split_once(" - "))
                .and_then(|(_, tail)| tail.split_ascii_whitespace().next());
            kind == Some(expected) && rows.next().is_none()
        })
}

fn media() -> Result<()> {
    ensure!(
        boot_ok(&fs::read_to_string("/proc/cmdline")?) && rustix::process::geteuid().is_root(),
        "Installation is available only on A5OS installer media."
    );
    ensure!(
        mounts_ok(&fs::read_to_string("/proc/self/mountinfo")?),
        "Unexpected installer filesystem."
    );
    let packed = Path::new(PREFLIGHT).is_dir();
    let image = if packed { PACKED } else { IMAGE };
    ensure!(
        fs::read_to_string(format!("{MEDIUM}/.disk/a5os-installer"))?.trim() == "A5OS"
            && Path::new(image).is_file()
            && Path::new(&format!("{image}.sha256")).is_file()
            && Path::new("/sys/firmware/efi").is_dir()
            && engine::ubuntu_free(Path::new("/")),
        "Expected an A5OS installer without Ubuntu or Snap files, booted in UEFI mode."
    );
    let catalog = serde_yaml_ng::from_str(&fs::read_to_string(format!(
        "{MEDIUM}/a5os/install-sources.yaml"
    ))?)?;
    ensure!(
        catalog_ok(&catalog, packed),
        "Expected a single A5OS desktop source."
    );
    Ok(())
}

pub fn guard() -> Result<()> {
    media()?;
    let answers = format!("{MEDIUM}/autoinstall.yaml");
    for path in ["/autoinstall.yaml", RUNTIME, &answers] {
        ensure!(
            matches!(fs::symlink_metadata(path), Err(e) if e.kind()==std::io::ErrorKind::NotFound),
            "Existing installation state detected. Boot clean media."
        );
    }
    Ok(())
}

pub struct Profile {
    pub locale: String,
    pub layout: String,
    // The password was typed on US keys. Keep that layout first on the
    // installed system, with the chosen one a shortcut away.
    pub us_keys: bool,
    pub zone: String,
    pub name: String,
    pub login: String,
    pub host: String,
    pub updates: bool,
}

fn approve(disk: &Disk, available: &[Disk]) -> Result<()> {
    ensure!(
        available.contains(disk),
        "The selected disk changed. Installation stopped."
    );
    Ok(())
}

/// Where the system goes. The two never share a code path that partitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// Setup found nothing on the disk, or someone typed the word that
    /// erases it. An empty disk has to be empty still when the write begins.
    WholeDisk {
        empty: bool,
    },
    Beside {
        space: Box<Space>,
        first: bool,
    },
}

/// What the user still has to know when setup is done.
pub struct Outcome {
    /// The name of the new firmware entry beside another system. None there
    /// means that the firmware refused it.
    pub entry: Option<String>,
    /// One-time code for Secure Boot to trust the NVIDIA driver.
    pub code: Option<zeroize::Zeroizing<String>>,
    /// Files from before an encrypted installation can still be readable.
    pub old_data: bool,
}

pub fn driver_license() -> Option<String> {
    engine::drivers::license()
}

pub fn installing_driver() -> bool {
    engine::drivers::active()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Verify,
    Partition,
    Copy,
    Configure,
    Boot,
    Account,
    Sync,
    Done,
}

// Filesystem usage is a measurement, not an estimate of completion.
pub fn target_usage() -> Option<u64> {
    let fs = rustix::fs::statvfs(engine::TARGET).ok()?;
    fs.f_blocks
        .checked_sub(fs.f_bfree)?
        .checked_mul(fs.f_frsize)
}

// Use the same user and group databases as deployment when the packed
// desktop provides them. The backend repeats this check before partitioning.
pub fn login_taken(login: &str) -> std::io::Result<bool> {
    let desktop = Path::new(PREFLIGHT);
    if desktop.is_dir() {
        return engine::login_taken(desktop, login);
    }
    Ok(fs::read_to_string("/etc/passwd")
        .is_ok_and(|passwd| passwd.lines().any(|s| s.split(':').next() == Some(login))))
}

pub fn verify_image() -> Result<Verification> {
    verify::start(if Path::new(PREFLIGHT).is_dir() {
        PACKED
    } else {
        IMAGE
    })
}

pub fn install(
    confirmed: &crate::wizard::ConfirmedDisk,
    user: &Profile,
    password: zeroize::Zeroizing<String>,
    keys: Option<Keys>,
    verification: Verification,
    status: impl FnMut(Phase),
) -> Result<Outcome> {
    guard()?;
    ensure!(!password.trim().is_empty(), "Enter a password.");
    if let Some(keys) = &keys {
        let known = [&*user.login, &user.name, &user.host];
        ensure!(
            keys.passphrase.trim().chars().count() >= crate::wizard::MIN_PASSPHRASE,
            "Enter a longer disk passphrase."
        );
        ensure!(
            !crate::keys::guessable(&keys.passphrase, &known),
            "Enter a disk passphrase that is harder to guess."
        );
        ensure!(
            crate::keys::is_recovery(&keys.recovery),
            "The recovery key is missing. Nothing was written."
        );
    }
    let payload = verification.finish()?;
    ensure!(
        matches!(payload, verify::Payload::Packed(_)) == Path::new(PREFLIGHT).is_dir(),
        "Desktop source changed."
    );
    let disk = confirmed.disk();
    approve(disk, &disks()?)?;
    let hash = password_hash(&password)?;
    drop(password);
    DirBuilder::new().mode(0o700).create(RUNTIME)?;
    engine::deploy(
        disk,
        confirmed.place(),
        user,
        hash.as_str(),
        keys,
        payload,
        status,
    )
}

fn password_hash(password: &str) -> Result<sha_crypt::PasswordHash> {
    // SHA512-crypt allows a maximum of 16 encoded salt characters.
    let mut salt = [0; 12];
    getrandom::fill(&mut salt).map_err(|_| anyhow!("Random source unavailable."))?;
    let hash = ShaCrypt::new(Algorithm::Sha512Crypt, Params::new(100_000).unwrap())
        .hash_password_with_salt(password.as_bytes(), &salt)
        .map_err(|_| anyhow!("Could not secure the account password."))?;
    Ok(hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn disk() -> Value {
        json!({"path":"/dev/vda", "type":"disk", "size":64*GIB, "rm":false,
          "hotplug":false,"ro":false,"mountpoints":[null],"model":"A5OS"})
    }

    fn scan(d: Value, id: &str) -> Vec<Disk> {
        inventory(&json!({"blockdevices":[d]}).to_string(), |_| {
            Ok(format!("DISKSEQ=45\nID_SERIAL={id}"))
        })
        .unwrap()
    }

    #[test]
    fn only_internal_unmounted_disks() {
        assert_eq!(scan(disk(), "abc-123").len(), 1);
        for (key, value) in [
            ("ro", json!(true)),
            ("rm", json!(true)),
            ("hotplug", json!(true)),
            ("tran", json!("usb")),
            ("size", json!(GIB)),
            ("type", json!("loop")),
            ("path", json!("/dev/sd*")),
            ("mountpoints", json!(["/run/live/medium"])),
        ] {
            let mut d = disk();
            d[key] = value;
            assert!(scan(d, "abc").is_empty(), "{key}");
        }
        for id in ["", "abc?", "S[12]", "*"] {
            assert!(scan(disk(), id).is_empty());
        }
        let mut d = disk();
        let mut part = disk();
        part["type"] = json!("part");
        part["mountpoints"] = json!(["[SWAP]"]);
        d["children"] = json!([part]);
        assert!(scan(d, "abc").is_empty());
    }

    #[test]
    fn confirms_exact_disk_and_identity() {
        let d = Disk::demo();
        assert!(approve(&d, std::slice::from_ref(&d)).is_ok());
        let moved = Disk {
            path: "/dev/vdb".into(),
            ..d.clone()
        };
        assert!(approve(&d, &[moved]).is_err());
        assert!(approve(&d, &[]).is_err());
        let reattached = Disk {
            sequence: 2,
            ..d.clone()
        };
        assert!(approve(&d, &[reattached]).is_err());
        let other = Disk {
            serial: "changed".into(),
            ..d.clone()
        };
        assert!(approve(&d, &[other]).is_err());
    }

    #[test]
    fn media_mounts_must_be_exact_and_unambiguous() {
        let table = "11 0 0:1 / / rw shared:4 - overlay overlay rw
12 11 0:2 / /run rw - tmpfs tmpfs rw
13 12 0:3 / /run/live/medium ro shared:7 master:4 - iso9660 /dev/sr0 ro
14 11 0:4 / /run/other rw - tmpfs tmpfs rw";
        assert!(mounts_ok(table));
        for (from, to) in [
            ("iso9660", "ext4"),
            ("overlay", "tmpfs"),
            ("/run ", "/tmp "),
            ("/run/live/medium ", "/run/live/medium/live "),
            ("/run/live/medium ", "/cdrom "),
            ("- tmpfs", "tmpfs"),
        ] {
            assert!(!mounts_ok(&table.replace(from, to)));
        }
        assert!(!mounts_ok(&format!("{table}\n{table}")));
    }

    #[test]
    fn boot_and_source_guards() {
        let flags =
            "boot=live nopersistence a5os.install=1 systemd.unit=a5os-installer.target quiet";
        assert!(boot_ok(flags));
        assert!(boot_ok(&format!("BOOT_IMAGE=/live/vmlinuz {flags} ---")));
        assert!(!boot_ok(&flags.replace("boot=live", "boot=casper")));
        assert!(!boot_ok(&flags.replace("nopersistence ", "")));
        for option in [
            "persistence",
            "persistence-label=data",
            "toram",
            "todisk=/dev/sda",
            "fetch=http://192.0.2.1/a.squashfs",
            "fromiso=/dev/sda1/a.iso",
            "findiso=/a.iso",
            "live-media=/dev/sda1",
            "live-boot.swap=true",
            "swap=/dev/sda2",
            "root=/dev/sda2",
            "ip=dhcp",
            "netboot=nfs",
            "nfsroot=192.0.2.1:/a",
        ] {
            assert!(!boot_ok(&format!("{flags} {option}")), "{option}");
        }
        assert!(!boot_ok("quiet splash"));
        assert!(!boot_ok(&flags.replace("a5os.install=1", "")));
        assert!(!boot_ok(&format!("{flags} autoinstall")));
        let mut cat = json!({"version":2,"sources":[{"id":"a5os","type":"fsimage",
          "default":true,"variant":"desktop","path":"a5os.squashfs","preinstalled_langs":[]}]});
        assert!(catalog_ok(&cat, false));
        assert!(!catalog_ok(&cat, true));
        cat["sources"][0]["path"] = json!("a5os.btrfs.zst");
        assert!(catalog_ok(&cat, true));
        assert!(!catalog_ok(&cat, false));
        cat["sources"][0]["path"] = json!("a5os.squashfs");
        cat["sources"][0]["variations"] = json!({"other":{}});
        assert!(!catalog_ok(&cat, false));
        cat["sources"] = json!([{}, {}]);
        assert!(!catalog_ok(&cat, false));
    }

    #[test]
    fn hash_uses_fresh_linux_compatible_salt() {
        use sha_crypt::PasswordVerifier;
        let password = "x";
        let a = password_hash(password).unwrap();
        let b = password_hash(password).unwrap();
        assert_ne!(a.as_str(), b.as_str());
        assert_eq!(a.as_str().split('$').nth(3).unwrap().len(), 16);
        assert!(
            ShaCrypt::default()
                .verify_password(password.as_bytes(), &a)
                .is_ok()
        );
    }
}
