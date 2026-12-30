mod backend;
mod console;
mod image;
mod keys;
mod region;
mod ui;
mod verify;
mod wipe;
mod wizard;

use anyhow::{Result, bail, ensure};
use backend::{Contents, Disk, Held, Phase, Place, Space};
use std::io::{self, IsTerminal, Write};
use std::process::{Command, ExitCode};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use wizard::Wizard;

#[global_allocator]
static MEMORY: wipe::Wipe = wipe::Wipe;

fn main() -> Result<ExitCode> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let real = match args.as_slice() {
        [] => false,
        [arg] if arg == "--preview" => false,
        [arg] if arg == "--install" => {
            backend::guard()?;
            true
        }
        _ => bail!("Run a5os-installer without arguments for a safe preview."),
    };
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "An interactive terminal is required."
    );
    let dedicated = real || console::preview_boot();
    let result = run(real, dedicated);
    if dedicated && let Err(error) = &result {
        ui::notice(
            "Installation stopped",
            &error
                .chain()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
            "Check the installation media and restart to try again.",
        )?;
        return Ok(ExitCode::FAILURE);
    }
    result.map(|()| ExitCode::SUCCESS)
}

// A VM can opt in to observing only elapsed times. Neither wizard input nor
// disk names, command output or error details ever go to the serial port.
fn timing_port() -> Option<std::fs::File> {
    let flag = std::fs::read("/sys/firmware/qemu_fw_cfg/by_name/opt/a5os/timing/raw").ok()?;
    if flag != b"1" {
        return None;
    }
    std::fs::File::options().write(true).open("/dev/ttyS0").ok()
}

fn run(real: bool, dedicated: bool) -> Result<()> {
    // Only read the immutable ISO in the background. Until confirmation,
    // cancellation simply drops the verifier and leaves all disks alone.
    let mut verification = real.then(backend::verify_image).transpose()?;
    if dedicated {
        console::fit();
    }
    let disks = if real {
        backend::disks()?
    } else {
        vec![Disk::demo()]
    };
    let contents = if real {
        disks.iter().map(backend::inspect).collect()
    } else if std::env::var_os("A5OS_PREVIEW_SHARED").is_some() {
        vec![Contents::Room(Box::new(Space::demo()))]
    } else if std::env::var_os("A5OS_PREVIEW_HELD").is_some() {
        vec![Contents::Held(Held::demo())]
    } else {
        vec![Contents::Empty]
    };
    let mut wizard = Wizard::new(real, disks);
    wizard.contents = contents;
    wizard.license = if real {
        backend::driver_license()
    } else {
        None
    };
    if dedicated {
        wizard.keymap = console::keymap;
    }
    let mut terminal = ui::Terminal::new()?;
    let mut serial = real.then(timing_port).flatten();
    let Some(confirmed) = terminal.run(&mut wizard, verification.as_mut())? else {
        drop(terminal);
        drop(wizard); // The closing pages can stay for long.
        if dedicated {
            return ui::notice(
                "Cancelled",
                "No changes were made.",
                if real {
                    "Restart the computer to start setup again."
                } else {
                    "The preview will power off."
                },
            );
        }
        println!("Cancelled. No changes were made.");
        return Ok(());
    };
    let Some(mut verification) = verification else {
        drop(wizard);
        if dedicated {
            drop(terminal);
            return ui::finished(
                "A5OS preview complete",
                "No target disks were probed or changed.",
                "The preview will power off.",
            );
        }
        // The same ending as an installation, before the terminal comes back.
        ui::finished(
            "Preview complete",
            "This is how an installation ends. No disks were probed or changed.",
            "",
        )?;
        drop(terminal);
        println!("A5OS preview complete. No target disks were probed or changed.");
        return Ok(());
    };

    let start = Instant::now();
    let mut record = |name: &str| {
        if let Some(port) = serial.as_mut() {
            let _ = writeln!(port, "A5OS timing {name} {}", start.elapsed().as_micros());
        }
    };
    record("start");
    let mut timeout = Duration::ZERO;
    loop {
        match verification.ready(timeout) {
            Ok(true) => break,
            Ok(false) => terminal.status(
                Phase::Verify,
                start.elapsed(),
                Some(verification.progress()),
            )?,
            Err(e) => {
                record("failed");
                return Err(e.context("Media check failed. No changes were made."));
            }
        }
        timeout = Duration::from_millis(120);
    }
    terminal.status(Phase::Verify, start.elapsed(), None)?;
    // Keep the terminal responsive while external tools run. A resize or
    // console write failure must never interrupt a disk installation.
    let shared = match confirmed.place() {
        Place::Beside { first, space } => Some((*first, space.starts.clone())),
        Place::WholeDisk { .. } => None,
    };
    let result = std::thread::scope(|scope| {
        let (send, receive) = mpsc::channel();
        let engine = scope.spawn(move || {
            let password = wizard.take_password();
            let keys = wizard.take_keys();
            backend::install(
                &confirmed,
                &wizard.profile(),
                password,
                keys,
                verification,
                |phase| {
                    let _ = send.send(phase);
                },
            )
        });
        let mut phase = Phase::Verify;
        loop {
            let interval = if phase == Phase::Copy {
                Duration::from_millis(120)
            } else {
                Duration::from_secs(1)
            };
            match receive.recv_timeout(interval) {
                Ok(next) => {
                    record(&format!("{next:?}").to_ascii_lowercase());
                    phase = next;
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let _ = terminal.status(phase, start.elapsed(), None);
        }
        engine
            .join()
            .map_err(|_| anyhow::anyhow!("Installation stopped."))?
    });
    record(if result.is_ok() { "complete" } else { "failed" });
    let backend::Outcome {
        entry,
        code,
        old_data,
    } = result?;
    // Keep the result visible on tty1 after the installer service exits.
    drop(terminal);
    // Keys pressed during the installation must not answer the pages below.
    let _ = rustix::termios::tcflush(io::stdin(), rustix::termios::QueueSelector::IFlush);
    if let Some(code) = code {
        let _ = ui::enroll(&code);
        let _ = io::stdin().read_line(&mut String::new());
    }
    if old_data {
        let _ = ui::old_data();
        let _ = io::stdin().read_line(&mut String::new());
    }
    if let Some((first, current)) = shared {
        let _ = ui::shared(entry.as_deref(), first, current.as_deref());
        // These steps are easy to miss. Wait until someone has read them.
        let _ = io::stdin().read_line(&mut String::new());
    } else {
        let _ = ui::complete(start.elapsed());
    }
    if !Command::new("systemctl")
        .arg("poweroff")
        .status()
        .is_ok_and(|status| status.success())
    {
        return ui::notice(
            "Installation complete",
            "The computer could not shut down automatically.",
            "Power off manually, then remove the installer.",
        );
    }
    Ok(())
}
