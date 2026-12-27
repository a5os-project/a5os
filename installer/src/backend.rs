//! Only this module can arm the ISO's one-shot installation engine.
use anyhow::{Result, anyhow, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha_crypt::{Algorithm, Params, PasswordHasher, ShaCrypt};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::process::Command;

const RUNTIME: &str = "/run/a5os-installer";
const CONFIG: &str = "/autoinstall.yaml";
const PASSWORD: &str = "/run/a5os-installer/password";
const READY: &str = "/run/a5os-installer/confirmed";
const GIB: u64 = 1 << 30;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Disk {
    pub path: String,
    model: String,
    size: u64,
    serial: String,
}

impl Disk {
    pub fn demo() -> Self {
        Self {
            path: "/dev/vda".into(),
            model: "Preview SSD".into(),
            size: 512 * GIB,
            serial: "A5OS-DEMO0001".into(),
        }
    }

    pub fn label(&self) -> String {
        let suffix = &self.serial[self.serial.len().saturating_sub(8)..];
        format!(
            "{}   {:.1} GiB   {}   #{}",
            self.path,
            self.size as f64 / GIB as f64,
            self.model,
            suffix
        )
    }

    pub fn phrase(&self) -> String {
        format!("ERASE {}", self.path)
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
        // Subiquity matches ID_SERIAL, not the shortened lsblk serial, as a glob.
        let properties = identify(&device.path)?;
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

fn catalog_ok(catalog: &Value) -> bool {
    let Some([item]) = catalog["sources"].as_array().map(Vec::as_slice) else {
        return false;
    };
    catalog["version"] == 2
        && item["default"] == true
        && item["id"] == "a5os"
        && item["type"] == "fsimage-layered"
        && item["path"] == "a5os.squashfs"
        && item["variant"] == "desktop"
        && item["variations"].is_null()
        && (item["preinstalled_langs"].is_null() || item["preinstalled_langs"] == json!([]))
}

fn boot_ok(cmdline: &str) -> bool {
    let flags: Vec<_> = cmdline.split_ascii_whitespace().collect();
    [
        "boot=casper",
        "a5os.install=1",
        "autoinstall",
        "systemd.unit=a5os-installer.target",
    ]
    .iter()
    .all(|flag| flags.contains(flag))
        && !flags
            .iter()
            .any(|f| f.starts_with("subiquity.autoinstallpath"))
}

fn media() -> Result<()> {
    ensure!(
        boot_ok(&fs::read_to_string("/proc/cmdline")?) && output("id", &["-u"])? == "0",
        "Installation is available only on A5OS installer media."
    );
    for (mount, expected) in [("/", "overlay"), ("/cdrom", "iso9660"), ("/run", "tmpfs")] {
        ensure!(
            output("findmnt", &["-nr", "-o", "FSTYPE", "-M", mount])? == expected,
            "Unexpected installer filesystem."
        );
    }
    ensure!(
        fs::read_to_string("/cdrom/.disk/a5os-installer")?.trim() == "A5OS"
            && Path::new("/cdrom/casper/a5os.squashfs").is_file()
            && Path::new("/snap/subiquity/current/usr/bin/subiquity-server").is_file(),
        "Expected A5OS media with the Subiquity server."
    );
    let catalog =
        serde_yaml_ng::from_str(&fs::read_to_string("/cdrom/casper/install-sources.yaml")?)?;
    ensure!(
        catalog_ok(&catalog),
        "Expected a single A5OS desktop source."
    );
    Ok(())
}

pub fn guard() -> Result<()> {
    media()?;
    for path in [
        CONFIG,
        RUNTIME,
        "/cdrom/autoinstall.yaml",
        "/run/subiquity/socket",
        "/run/subiquity/cloud.autoinstall.yaml",
    ] {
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
    pub zone: String,
    pub name: String,
    pub login: String,
    pub host: String,
}

fn plan(disk: &Disk, account: &Profile) -> Value {
    // Subiquity copies autoinstall answers to the target logs. Keep even the
    // hash out of that file. The late command unlocks the newly created user.
    let mut config = json!({
        "version": 1, "refresh-installer": {"update": false},
        "source": {"id": "a5os", "search_drivers": false},
        "locale": account.locale, "keyboard": {"layout": account.layout},
        "timezone": account.zone,
        "identity": {"hostname": account.host, "username": account.login,
                     "realname": account.name, "password": "!"},
        "storage": {"layout": {"name": "direct", "match": {
            "path": disk.path, "serial": disk.serial}}},
        "late-commands": [
            ["curtin", "in-target", "--target=/target", "--", "/usr/bin/python3", "-I",
             "/usr/share/a5os/cleanup.py", "image", account.locale],
            ["curtin", "in-target", "--target=/target", "--", "/usr/lib/a5os-greeter/select", "--apply"],
            ["/usr/lib/a5os-installer/wizard", "--finish"],
            ["curtin", "in-target", "--target=/target", "--", "systemctl", "enable", "a5os-boot-label.service"]
        ],
        "shutdown": "poweroff"
    });
    if account.locale.starts_with("zh_") {
        config["packages"] = json!([
            "ibus-libpinyin",
            "ibus-table-cangjie-big",
            "ibus-table-cangjie3",
            "ibus-table-cangjie5"
        ]);
    }
    config
}

fn private_file(path: &str) -> Result<File> {
    Ok(OpenOptions::new()
        .create_new(true)
        .write(true)
        .mode(0o600)
        .open(path)?)
}

fn approve(disk: &Disk, phrase: &str, available: &[Disk]) -> Result<()> {
    ensure!(
        phrase == disk.phrase() && available.contains(disk),
        "Disk changed or confirmation did not match. Installation stopped."
    );
    Ok(())
}

pub fn install(disk: &Disk, user: &Profile, password: &str, phrase: &str) -> Result<()> {
    guard()?;
    ensure!(password.len() >= 12, "Password missing or too short.");
    let hash = password_hash(password)?;
    approve(disk, phrase, &disks()?)?;
    DirBuilder::new().mode(0o700).create(RUNTIME)?;
    writeln!(private_file(PASSWORD)?, "{}:{}", user.login, hash.as_str())?;
    serde_yaml_ng::to_writer(private_file(CONFIG)?, &plan(disk, user))?;
    private_file(READY)?;
    ensure!(
        Command::new("systemctl")
            .args(["start", "a5os-engine.service"])
            .status()?
            .success(),
        "Could not start the installation engine."
    );
    Ok(())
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

pub fn finish() -> Result<()> {
    media()?;
    ensure!(
        Path::new(READY).is_file()
            && Path::new("/target/usr/bin/harbor").is_file()
            && Path::new("/target/etc/shadow").is_file()
            && Command::new("mountpoint")
                .args(["-q", "/target"])
                .status()?
                .success(),
        "No mounted A5OS target."
    );
    ensure!(
        Command::new("chroot")
            .args(["/target", "/usr/sbin/chpasswd", "--encrypted"])
            .stdin(File::open(PASSWORD)?)
            .status()?
            .success(),
        "Account setup failed."
    );
    fs::remove_file(PASSWORD)?;
    private_file("/run/a5os-installer/finished")?;
    Ok(())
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
            Ok(format!("ID_SERIAL_SHORT=test\nID_SERIAL={id}"))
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
            ("mountpoints", json!(["/cdrom"])),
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
        assert!(approve(&d, "ERASE /dev/vda", std::slice::from_ref(&d)).is_ok());
        assert!(approve(&d, "ERASE /dev/vdb", std::slice::from_ref(&d)).is_err());
        assert!(approve(&d, &d.phrase(), &[]).is_err());
        let other = Disk {
            serial: "changed".into(),
            ..d.clone()
        };
        assert!(approve(&d, &d.phrase(), &[other]).is_err());
    }

    #[test]
    fn boot_and_source_guards() {
        let flags = "boot=casper a5os.install=1 autoinstall systemd.unit=a5os-installer.target";
        assert!(boot_ok(flags));
        assert!(!boot_ok("quiet splash"));
        assert!(!boot_ok(&flags.replace("autoinstall", "")));
        assert!(!boot_ok(&format!(
            "{flags} subiquity.autoinstallpath=/tmp/plan"
        )));
        let mut cat = json!({"version":2,"sources":[{"id":"a5os","type":"fsimage-layered",
          "default":true,"variant":"desktop","path":"a5os.squashfs","preinstalled_langs":[]}]});
        assert!(catalog_ok(&cat));
        cat["sources"][0]["variations"] = json!({"other":{}});
        assert!(!catalog_ok(&cat));
        cat["sources"] = json!([{}, {}]);
        assert!(!catalog_ok(&cat));
    }

    #[test]
    fn plan_pins_disk_and_contains_no_credentials() {
        let mut profile = Profile {
            locale: "en_US.UTF-8".into(),
            layout: "us".into(),
            zone: "UTC".into(),
            login: "example".into(),
            host: "a5os".into(),
            name: "Example".into(),
        };
        let p = plan(&Disk::demo(), &profile);
        profile.locale = "zh_TW.UTF-8".into();
        let zh = plan(&Disk::demo(), &profile);
        assert_eq!(zh["packages"][0], "ibus-libpinyin");
        assert_eq!(zh["late-commands"][0][8], profile.locale);
        let yaml = serde_yaml_ng::to_string(&p).unwrap();
        assert_eq!(p, serde_yaml_ng::from_str::<Value>(&yaml).unwrap());
        assert_eq!(p["identity"]["password"], "!");
        assert_eq!(p["source"]["id"], "a5os");
        assert!(p.get("packages").is_none());
        assert_eq!(
            p["late-commands"][0],
            json!([
                "curtin",
                "in-target",
                "--target=/target",
                "--",
                "/usr/bin/python3",
                "-I",
                "/usr/share/a5os/cleanup.py",
                "image",
                "en_US.UTF-8"
            ])
        );
        assert_eq!(
            p["late-commands"][1],
            json!([
                "curtin",
                "in-target",
                "--target=/target",
                "--",
                "/usr/lib/a5os-greeter/select",
                "--apply"
            ])
        );
        assert_eq!(p["late-commands"][2][1], "--finish");
        assert_eq!(p["late-commands"][3][6], "a5os-boot-label.service");
        assert_eq!(
            p["storage"]["layout"]["match"],
            json!({"path":"/dev/vda","serial":"A5OS-DEMO0001"})
        );
        assert!(!yaml.contains("$6$"));
    }

    #[test]
    fn hash_uses_fresh_linux_compatible_salt() {
        use sha_crypt::PasswordVerifier;
        let password = "example phrase";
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
