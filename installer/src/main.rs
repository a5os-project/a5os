mod backend;
mod console;
mod region;
mod ui;
mod verify;
mod wizard;

use anyhow::{Result, bail, ensure};
use backend::{Disk, Phase};
use std::io::{self, IsTerminal};
use std::process::{Command, ExitCode};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};
use wizard::Wizard;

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
            &format!("{error:#}"),
            "Check the installation media and restart to try again.",
        )?;
        return Ok(ExitCode::FAILURE);
    }
    result.map(|()| ExitCode::SUCCESS)
}

fn run(real: bool, dedicated: bool) -> Result<()> {
    // Only read the immutable ISO in the background. Until confirmation,
    // cancellation simply drops the verifier and leaves all disks alone.
    let verification = real.then(backend::verify_image);
    if dedicated {
        console::fit();
    }
    let disks = if real {
        backend::disks()?
    } else {
        vec![Disk::demo()]
    };
    let mut wizard = Wizard::new(real, disks);
    let mut terminal = ui::Terminal::new()?;
    let Some(confirmed) = terminal.run(&mut wizard)? else {
        drop(terminal);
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
    let Some(verification) = verification else {
        drop(terminal);
        if dedicated {
            return ui::notice(
                "A5OS preview complete",
                "No target disks were probed or changed.",
                "The preview will power off.",
            );
        }
        println!("A5OS preview complete. No target disks were probed or changed.");
        return Ok(());
    };

    let start = Instant::now();
    while !verification.is_finished() {
        terminal.status(
            Phase::Verify,
            start.elapsed(),
            Some(verification.progress()),
        )?;
        std::thread::sleep(Duration::from_millis(100));
    }
    terminal.status(Phase::Verify, start.elapsed(), None)?;
    // Keep the terminal responsive while external tools run. A resize or
    // console write failure must never interrupt a disk installation.
    std::thread::scope(|scope| {
        let (send, receive) = mpsc::channel();
        let engine = scope.spawn(move || {
            let password = wizard.take_password();
            backend::install(
                &confirmed,
                &wizard.profile(),
                password,
                verification,
                |phase| {
                    let _ = send.send(phase);
                },
            )
        });
        let mut phase = Phase::Verify;
        loop {
            match receive.recv_timeout(Duration::from_secs(1)) {
                Ok(next) => phase = next,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            let _ = terminal.status(phase, start.elapsed(), None);
        }
        engine
            .join()
            .map_err(|_| anyhow::anyhow!("Installation stopped."))?
    })?;
    let _ = terminal.status(Phase::Done, start.elapsed(), None);
    ensure!(
        Command::new("systemctl")
            .arg("poweroff")
            .status()?
            .success(),
        "Installation complete. Power off manually."
    );
    Ok(())
}
