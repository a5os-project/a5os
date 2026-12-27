mod backend;
mod ui;

use anyhow::{Result, bail, ensure};
use backend::{Disk, Profile};
use std::io::{self, IsTerminal};
use std::path::Path;
use std::process::Command;
use std::time::Duration;
use zeroize::Zeroizing;

const CONFIRM: usize = 10;
const PASSWORD: usize = 8;
const FIELDS: [(&str, &str, &str); 11] = [
    (
        "Install A5OS",
        "Choose your settings, then review before installing.",
        "",
    ),
    (
        "Choose a disk",
        "Installing erases the entire selected disk.",
        "",
    ),
    (
        "System language",
        "Enter a locale such as en_US, en_GB, da_DK or de_DE.",
        "en_US",
    ),
    (
        "Desktop keyboard",
        "Enter a layout code such as us, gb, dk or de.",
        "us",
    ),
    (
        "Time zone",
        "Enter a zone such as Europe/Copenhagen or America/New_York.",
        "UTC",
    ),
    (
        "Account name",
        "Start with a lowercase letter. Use a-z, 0-9, - or _.",
        "",
    ),
    (
        "Your name",
        "This is the name shown on the sign-in screen.",
        "",
    ),
    (
        "Computer name",
        "Start with a lowercase letter. Use a-z, 0-9 and hyphens.",
        "a5os",
    ),
    (
        "Set a password",
        "Use at least 12 characters. Setup uses a US keyboard.",
        "",
    ),
    (
        "Repeat password",
        "Type the same password again. It stays hidden.",
        "",
    ),
    (
        "Review installation",
        "All partitions will be erased. This cannot be undone.",
        "",
    ),
];

fn valid(field: usize, value: &str) -> bool {
    let first = value.bytes().next().unwrap_or_default();
    let simple = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    match field {
        2 => std::fs::read_to_string("/usr/share/i18n/SUPPORTED").is_ok_and(|supported| {
            let entry = format!("{value}.UTF-8 UTF-8");
            supported.lines().any(|s| s == entry)
        }),
        3 => std::fs::read_to_string("/usr/share/X11/xkb/rules/base.lst").is_ok_and(|rules| {
            rules.split_once("! layout").is_some_and(|(_, section)| {
                section
                    .lines()
                    .take_while(|line| !line.starts_with('!'))
                    .any(|line| line.split_whitespace().next() == Some(value))
            })
        }),
        4 => {
            value == "UTC"
                || std::fs::read_to_string("/usr/share/zoneinfo/zone.tab").is_ok_and(|zones| {
                    zones.lines().any(|line| {
                        !line.starts_with('#') && line.split('\t').nth(2) == Some(value)
                    })
                })
        }
        5 => {
            first.is_ascii_lowercase()
                && value.len() <= 32
                && value.bytes().all(|b| simple(b) || b == b'_')
                && !matches!(value, "root" | "ubuntu" | "nobody" | "admin" | "gdm")
                && !std::fs::read_to_string("/etc/passwd")
                    .is_ok_and(|passwd| passwd.lines().any(|s| s.split(':').next() == Some(value)))
        }
        6 => !value.trim().is_empty() && value.len() <= 40 && !value.contains([':', ',']),
        7 => {
            first.is_ascii_lowercase()
                && value.len() <= 32
                && !value.ends_with('-')
                && value.bytes().all(simple)
        }
        8 => value.len() >= 12 && !value.trim().is_empty(),
        _ => true,
    }
}

struct Wizard {
    real: bool,
    disks: Vec<Disk>,
    selected: usize,
    step: usize,
    answers: [Zeroizing<String>; 11],
    warning: &'static str,
}

impl Wizard {
    fn new(real: bool, disks: Vec<Disk>) -> Self {
        Self {
            real,
            disks,
            selected: 0,
            step: 0,
            answers: std::array::from_fn(|_| Zeroizing::new(String::with_capacity(128))),
            warning: "",
        }
    }

    fn disk(&self) -> &Disk {
        &self.disks[self.selected]
    }

    fn profile(&self) -> Profile {
        let a = &self.answers;
        Profile {
            locale: format!("{}.UTF-8", a[2].as_str()),
            layout: a[3].to_string(),
            zone: a[4].to_string(),
            login: a[5].to_string(),
            name: a[6].to_string(),
            host: a[7].to_string(),
        }
    }

    fn default_value(&self) -> &str {
        if self.step == 6 {
            &self.answers[5]
        } else {
            FIELDS[self.step].2
        }
    }

    fn back(&mut self) {
        self.warning = "";
        if self.step >= PASSWORD {
            for s in &mut self.answers[PASSWORD..] {
                zeroize::Zeroize::zeroize(&mut **s);
            }
            self.step = if self.step == PASSWORD {
                PASSWORD - 1
            } else {
                PASSWORD
            };
        } else {
            self.step = self.step.saturating_sub(1);
        }
    }

    fn next(&mut self) -> bool {
        let step = self.step;
        if self.answers[step].is_empty() {
            let default = self.default_value().to_owned();
            self.answers[step].push_str(&default);
        }
        let value = self.answers[step].as_str();
        if step == CONFIRM {
            if value == self.disk().phrase() {
                return true;
            }
            self.answers[step].clear();
            self.warning = "Check the disk and type the exact phrase.";
        } else if step == 9 && value != self.answers[PASSWORD].as_str() {
            self.back();
            self.warning = "Passwords did not match. Please try again.";
        } else if !valid(step, value) {
            self.warning = match step {
                2 => "Unknown locale. Press Ctrl+U to return to en_US.",
                3 => "Unknown layout. Press Ctrl+U to return to us.",
                4 => "Unknown time zone. Try UTC or Europe/Copenhagen.",
                5 => "Choose an unused login of up to 32 characters.",
                6 => "Use 1 to 40 characters without commas or colons.",
                7 => "Use 1 to 32 characters. Do not end with a hyphen.",
                PASSWORD => "Use 12 or more characters. Spaces alone won't work.",
                _ => "Check the value and try again.",
            };
        } else {
            self.warning = "";
            self.step += 1;
        }
        false
    }
}

fn progress(terminal: &mut ui::Terminal) -> Result<()> {
    // Display only known states. No raw installation output is copied to tty1.
    loop {
        let response = Command::new("curl")
            .args([
                "-fsS",
                "--max-time",
                "2",
                "--unix-socket",
                "/run/subiquity/socket",
                "http://localhost/meta/status",
            ])
            .output()?;
        let status =
            serde_json::from_slice::<serde_json::Value>(&response.stdout).unwrap_or_default();
        let phase = match status["state"].as_str() {
            Some("ERROR" | "EXITED") => {
                bail!("Installation stopped. Check the installer logs before retrying.")
            }
            Some("RUNNING") => "Installing the system and configuring the desktop",
            Some("UU_RUNNING") => "Applying security updates",
            Some("LATE_COMMANDS") => "Finishing account setup",
            Some("DONE") => "Installation complete. Remove the installer after power off.",
            _ => "Preparing the disk and checking the installation source",
        };
        ensure!(
            Command::new("systemctl")
                .args(["is-active", "--quiet", "a5os-engine.service"])
                .status()?
                .success()
                || Path::new("/run/a5os-installer/finished").is_file(),
            "The installation engine stopped."
        );
        terminal.status(phase)?;
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let real = match args.as_slice() {
        [] => false,
        [arg] if arg == "--preview" => false,
        [arg] if arg == "--install" => {
            backend::guard()?;
            true
        }
        [arg] if arg == "--finish" => return backend::finish(),
        _ => bail!("Run a5os-installer without arguments for a safe preview."),
    };
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "An interactive terminal is required."
    );
    let disks = if real {
        backend::disks()?
    } else {
        vec![Disk::demo()]
    };
    ensure!(
        !disks.is_empty(),
        "No eligible internal disk. Check for an unmounted 32 GiB or larger disk with a serial number."
    );
    let mut wizard = Wizard::new(real, disks);
    let mut terminal = ui::Terminal::new()?;
    if !terminal.run(&mut wizard)? {
        drop(terminal);
        println!("Cancelled. No changes were made.");
        return Ok(());
    }
    if !real {
        drop(terminal);
        println!("A5OS preview complete. No target disks were probed or changed.");
        return Ok(());
    }
    backend::install(
        wizard.disk(),
        &wizard.profile(),
        &wizard.answers[PASSWORD],
        &wizard.answers[CONFIRM],
    )?;
    drop(wizard);
    progress(&mut terminal)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_answers() {
        for (field, value) in [
            (2, "en_YY"),
            (3, "unknown"),
            (4, "../etc/shadow"),
            (5, "root"),
            (5, "x:y"),
            (6, "x:y"),
            (7, "-machine"),
            (8, "short"),
        ] {
            assert!(!valid(field, value));
        }
    }

    #[test]
    fn mismatch_and_back_clear_secrets() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        w.step = PASSWORD;
        w.answers[PASSWORD].push_str("sample phrase");
        assert!(!w.next());
        w.answers[PASSWORD + 1].push_str("different phrase");
        assert!(!w.next());
        assert_eq!(w.step, PASSWORD);
        assert!(w.answers[PASSWORD..].iter().all(|s| s.is_empty()));
    }
}
