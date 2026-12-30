//! Install NVIDIA's driver from the medium on a computer that needs it.
//! The packaged helper decides on the installed system. Without a working
//! driver the desktop always falls back to nouveau.
use super::{Engine, TARGET, output};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use zeroize::Zeroizing;

const PINS: &str = "/usr/lib/a5os-installer/drivers.sha256";
const CARDS: &str = "/usr/lib/a5os-installer/drivers.gpus";
const LICENSE: &str = "/usr/lib/a5os-installer/drivers.license";
const PACKAGE: &str = "a5os-nvidia";
const HELPER: &str = "/usr/share/a5os/nvidia.py";
const VARIABLES: &str = "/sys/firmware/efi/efivars";
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// True while the driver itself is being installed.
pub(crate) fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// The license to accept, if this computer has a card that will use it.
pub(crate) fn license() -> Option<String> {
    if !Path::new(PINS).is_file() || !supported(Path::new("/sys/bus/pci/devices"), Path::new(CARDS))
    {
        return None;
    }
    // An unreadable license must not turn into silent consent.
    Some(fs::read_to_string(LICENSE).unwrap_or_else(|_| "The license cannot be read.".into()))
}

// The same rule as the helper: one unknown card keeps everything on nouveau.
fn supported(devices: &Path, cards: &Path) -> bool {
    let Ok(list) = fs::read_to_string(cards) else {
        return false;
    };
    let known: BTreeSet<&str> = list
        .lines()
        .filter(|line| !line.starts_with('#'))
        .flat_map(str::split_ascii_whitespace)
        .collect();
    let Ok(entries) = fs::read_dir(devices) else {
        return false;
    };
    let mut found = false;
    for entry in entries.flatten() {
        let read = |name: &str| {
            fs::read_to_string(entry.path().join(name))
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        if read("vendor") == "0x10de" && read("class").starts_with("0x03") {
            if !known.contains(read("device").trim_start_matches("0x")) {
                return false;
            }
            found = true;
        }
    }
    found
}

fn verify(pins: &str, folder: &Path) -> Result<()> {
    let mut count = 0;
    for line in pins.lines() {
        let (expected, name) = line.split_once("  ").context("Invalid driver list")?;
        ensure!(
            expected.len() == 64 && !name.is_empty() && !name.contains('/') && name != "..",
            "Invalid driver list"
        );
        let mut file = File::open(folder.join(name))?;
        let mut hash = Sha256::new();
        let mut buffer = vec![0; 1 << 20];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hash.update(&buffer[..read]);
        }
        let actual: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        ensure!(actual == expected, "Damaged driver file {name}");
        count += 1;
    }
    ensure!(count > 0, "Empty driver list");
    Ok(())
}

fn code(text: &str) -> Option<Zeroizing<String>> {
    let text = text.trim();
    (text.len() == 8 && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| Zeroizing::new(text.to_owned()))
}

fn installed() -> Result<BTreeSet<String>> {
    Ok(
        output("chroot", &[TARGET, "dpkg-query", "-W", "-f=${Package}\\n"])?
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

impl Engine {
    // The helper explains itself on standard error. Its answer stays separate.
    fn ask(&self, action: &[&str]) -> Result<(Option<i32>, String)> {
        let result = Command::new("chroot")
            .args([TARGET, "/usr/bin/python3", "-I", HELPER])
            .args(action)
            .stdin(Stdio::null())
            .output()?;
        (&self.log).write_all(&result.stderr)?;
        Ok((
            result.status.code(),
            String::from_utf8_lossy(&result.stdout).trim().to_owned(),
        ))
    }

    /// Returns the code for the firmware's own screen, if Secure Boot asks.
    pub(super) fn graphics(&mut self) -> Result<Option<Zeroizing<String>>> {
        if !Path::new(PINS).is_file() {
            return Ok(None);
        }
        let (status, answer) = self.ask(&["plan"])?;
        if status != Some(0) || answer != PACKAGE {
            return Ok(None);
        }
        let before = installed()?;
        ACTIVE.store(true, Ordering::Relaxed);
        let result = self.install_driver();
        ACTIVE.store(false, Ordering::Relaxed);
        if let Err(error) = result {
            // The desktop is complete without it. Remove every trace, so that
            // nothing holds nouveau back, and carry on.
            writeln!(&self.log, "NVIDIA driver: {error:#}")?;
            self.remove_driver(&before)?;
            return Ok(None);
        }
        self.driver = true;
        self.trust_driver()
    }

    fn install_driver(&mut self) -> Result<()> {
        let source = format!("{}/a5os/drivers", crate::backend::MEDIUM);
        verify(&fs::read_to_string(PINS)?, Path::new(&source))?;
        let place = format!("{TARGET}/run/a5os-drivers");
        self.mount(&["--bind", &source], &place)?;
        let result = self.install_from("/run/a5os-drivers");
        ensure!(
            self.mounted.last() == Some(&place),
            "Unexpected mount order."
        );
        self.run("umount", &[&place], None)?;
        self.mounted.pop();
        result
    }

    fn install_from(&self, place: &str) -> Result<()> {
        // Only this repository, with its own index. The console has pinned
        // every file in it. The system's own sources stay as they are.
        let list = format!("{place}.list");
        let state = format!("{place}-lists");
        fs::write(
            format!("{TARGET}{list}"),
            format!("deb [trusted=yes] file:{place} ./\n"),
        )?;
        fs::create_dir_all(format!("{TARGET}{state}/partial"))?;
        // The engine builds the final initramfs once, after this.
        let hold = format!("{TARGET}/etc/initramfs-tools/update-initramfs.conf");
        let folder = Path::new(&hold).parent().unwrap();
        let created = !folder.exists();
        let previous = fs::read(&hold).ok();
        fs::create_dir_all(folder)?;
        fs::write(&hold, "update_initramfs=no\n")?;
        let options = [
            format!("-oDir::Etc::sourcelist={list}"),
            "-oDir::Etc::sourceparts=/dev/null".to_owned(),
            format!("-oDir::State::lists={state}"),
            "-oAPT::Sandbox::User=root".to_owned(),
            // The engine flushes the whole target before it reports success.
            "-oDpkg::Options::=--force-unsafe-io".to_owned(),
        ];
        let apt = |action: &[&str]| {
            let mut command = vec!["apt-get"];
            command.extend(options.iter().map(String::as_str));
            command.extend(action);
            self.target(&command)
        };
        // Headers first. NVIDIA's package does not depend on them, so it could
        // be set up before they are ready. Then the tested module would not be
        // used, and the computer would compile one for minutes.
        let result = apt(&["update"]).and_then(|()| {
            [
                ["linux-headers-amd64", "dkms"].as_slice(),
                &[PACKAGE, "nvidia-driver-cuda", "nvidia-settings"],
            ]
            .into_iter()
            .try_for_each(|names| {
                let mut action = vec!["--yes", "--no-remove", "--no-install-recommends", "install"];
                action.extend(names);
                apt(&action)
            })
        });
        match previous {
            Some(data) => fs::write(&hold, data)?,
            None if created => fs::remove_dir_all(folder)?,
            None => fs::remove_file(&hold)?,
        }
        result?;
        self.target(&["apt-get", "check"])
    }

    fn remove_driver(&self, before: &BTreeSet<String>) -> Result<()> {
        let added: Vec<_> = installed()?.difference(before).cloned().collect();
        if !added.is_empty() {
            let mut command = vec!["dpkg", "--purge", "--force-depends"];
            command.extend(added.iter().map(String::as_str));
            self.target(&command)?;
        }
        ensure!(
            installed()? == *before,
            "The NVIDIA driver could not be removed again."
        );
        self.target(&["apt-get", "check"])
    }

    // Ask the firmware to trust the key that signed the driver here. Its
    // variables are visible to the target only for this one step.
    fn trust_driver(&mut self) -> Result<Option<Zeroizing<String>>> {
        let place = format!("{TARGET}{VARIABLES}");
        self.mount(&["--bind", VARIABLES], &place)?;
        let answer = self.ask(&["enroll"]);
        self.run("umount", &[&place], None)?;
        self.mounted.pop();
        // Without a code the helper offers it again after sign-in.
        Ok(answer.ok().and_then(|(_, text)| code(&text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_cards_ask_for_the_license() {
        let root = std::env::temp_dir().join(format!("a5os-gpu-{}", getrandom::u64().unwrap()));
        let cards = root.join("cards");
        let bus = root.join("devices");
        let add = |slot: &str, vendor: &str, class: &str, device: &str| {
            let place = bus.join(slot);
            fs::create_dir_all(&place).unwrap();
            for (name, value) in [("vendor", vendor), ("class", class), ("device", device)] {
                fs::write(place.join(name), format!("{value}\n")).unwrap();
            }
        };
        fs::create_dir_all(&bus).unwrap();
        fs::write(&cards, "# 1b80 is only mentioned here\n2783 2786\n2788\n").unwrap();
        add("00:02.0", "0x8086", "0x030000", "0xa780");
        assert!(!supported(&bus, &cards));
        // The card's sound device does not count.
        add("01:00.1", "0x10de", "0x040300", "0x22bc");
        assert!(!supported(&bus, &cards));
        add("01:00.0", "0x10de", "0x030000", "0x2786");
        assert!(supported(&bus, &cards));
        add("02:00.0", "0x10de", "0x030200", "0x1b80");
        assert!(!supported(&bus, &cards));
        assert!(!supported(&bus, &root.join("missing")));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_changed_missing_or_escaping_file_stops_the_driver() {
        let root = std::env::temp_dir().join(format!("a5os-pins-{}", getrandom::u64().unwrap()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("a.deb"), "abc").unwrap();
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify(&format!("{abc}  a.deb\n"), &root).is_ok());
        for pins in [
            String::new(),
            format!("{abc}  missing.deb\n"),
            format!("{abc}  ../a.deb\n"),
            format!("{abc}  /etc/passwd\n"),
            format!("{abc} a.deb\n"),
            format!("{}  a.deb\n", abc.replace("ba", "bb")),
        ] {
            assert!(verify(&pins, &root).is_err(), "{pins}");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn only_a_plain_code_is_shown() {
        assert_eq!(code("01234567\n").unwrap().as_str(), "01234567");
        for text in ["", "1234567", "123456789", "1234567a", "code 1234"] {
            assert!(code(text).is_none());
        }
    }
}
