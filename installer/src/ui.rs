use crate::{CONFIRM, FIELDS, PASSWORD, Wizard};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyCode, KeyEventKind, KeyModifiers, read},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor as Ink},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::io::{self, Write};

const WHITE: Color = Color::White;

pub struct Terminal {
    out: io::Stdout,
    left: u16,
    top: u16,
    accent: Color,
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = execute!(self.out, ResetColor, Show, LeaveAlternateScreen);
        let _ = terminal::disable_raw_mode();
    }
}

impl Terminal {
    pub fn new() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let mut term = Self {
            out: io::stdout(),
            left: 0,
            top: 0,
            accent: if std::env::var("TERM").as_deref() == Ok("linux") {
                Color::Yellow
            } else {
                Color::AnsiValue(209)
            },
        };
        execute!(term.out, EnterAlternateScreen, Hide)?;
        Ok(term)
    }

    fn line(&mut self, row: u16, text: &str, color: Color) -> io::Result<()> {
        queue!(
            self.out,
            MoveTo(self.left, self.top + row),
            Ink(color),
            Print(text.chars().take(74).collect::<String>())
        )
    }

    fn frame(&mut self, right: &str) -> io::Result<()> {
        let (width, height) = terminal::size()?;
        if width < 76 || height < 22 {
            return Err(io::Error::other(
                "A5OS needs a terminal at least 76 columns by 22 rows.",
            ));
        }
        self.left = (width - 74) / 2;
        self.top = (height - 21) / 2;
        queue!(self.out, Hide, Clear(ClearType::All))?;
        self.line(
            0,
            &format!("A5OS  /  INSTALLATION{:>53}", right),
            self.accent,
        )?;
        self.line(1, &"─".repeat(74), Color::DarkGrey)
    }

    pub fn status(&mut self, phase: &str) -> io::Result<()> {
        self.frame("INSTALLING")?;
        self.line(7, phase, WHITE)?;
        self.line(
            9,
            "Keep your computer on. It will power off when finished.",
            self.accent,
        )?;
        self.out.flush()
    }

    fn draw(&mut self, wizard: &Wizard) -> io::Result<()> {
        let step = wizard.step;
        let mode = if wizard.real { "INSTALL" } else { "PREVIEW" };
        self.frame(&format!("{mode}    {:02} / 11", step + 1))?;
        let (title, hint, _) = FIELDS[step];
        self.line(3, title, WHITE)?;
        self.line(
            5,
            hint,
            if step == CONFIRM {
                Color::Red
            } else {
                Color::Grey
            },
        )?;
        let keys = match step {
            0 => "Enter  Start setup                                   Esc  Cancel",
            1 => "↑ ↓  Choose disk      Enter  Select      Esc  Back      Ctrl+C  Cancel",
            _ => "Enter  Continue      Esc  Back      Ctrl+U  Clear      Ctrl+C  Cancel",
        };
        self.line(17, wizard.warning, Color::Red)?;
        self.line(19, &"─".repeat(74), Color::DarkGrey)?;
        self.line(20, keys, Color::Grey)?;
        match step {
            0 => {
                self.line(8, "01   Choose an internal disk", self.accent)?;
                self.line(9, "02   Set language, keyboard and local time", self.accent)?;
                self.line(
                    10,
                    "03   Create your account and review the plan",
                    self.accent,
                )?;
                self.line(
                    13,
                    if wizard.real {
                        "Setup uses an entire disk without encryption."
                    } else {
                        "Simulation only. Use a made-up password to explore setup."
                    },
                    WHITE,
                )?;
                self.line(
                    14,
                    "No changes are made before you type the final confirmation.",
                    Color::Grey,
                )?;
            }
            1 => {
                let start = wizard.selected.saturating_sub(4);
                for (idx, disk) in wizard.disks.iter().enumerate().skip(start).take(7) {
                    let active = idx == wizard.selected;
                    let prefix = if active { "  › " } else { "    " };
                    self.line(
                        7 + (idx - start) as u16,
                        &format!("{prefix}{}", disk.label()),
                        if active { self.accent } else { Color::Grey },
                    )?;
                }
                self.line(
                    15,
                    &format!(
                        "Disk {} of {}    Mounted, removable and USB disks are excluded.",
                        wizard.selected + 1,
                        wizard.disks.len()
                    ),
                    WHITE,
                )?;
            }
            _ => {
                let secret = (PASSWORD..CONFIRM).contains(&step);
                if step == CONFIRM {
                    let user = wizard.profile();
                    self.line(7, &wizard.disk().label(), WHITE)?;
                    self.line(
                        8,
                        &format!("{}  ·  {}@{}", user.name, user.login, user.host),
                        WHITE,
                    )?;
                    self.line(
                        9,
                        &format!(
                            "{}  ·  {} keyboard  ·  {}",
                            user.locale, user.layout, user.zone
                        ),
                        WHITE,
                    )?;
                    self.line(
                        10,
                        "Whole disk  ·  Unencrypted  ·  Power off when complete",
                        Color::Grey,
                    )?;
                    self.line(
                        12,
                        &format!("Type {} to confirm", wizard.disk().phrase()),
                        self.accent,
                    )?;
                } else if !wizard.default_value().is_empty() {
                    self.line(
                        9,
                        &format!("Press Enter to use {}", wizard.default_value()),
                        self.accent,
                    )?;
                }
                let row = if step == CONFIRM { 14 } else { 11 };
                let value = &wizard.answers[step];
                let visible = if secret {
                    "*".repeat(value.len().min(64))
                } else {
                    value[value.len().saturating_sub(64)..].to_string()
                };
                self.line(row, &format!("  > {visible}"), WHITE)?;
                queue!(
                    self.out,
                    MoveTo(self.left + 4 + visible.len() as u16, self.top + row),
                    Show
                )?;
            }
        }
        self.out.flush()
    }

    pub fn run(&mut self, wizard: &mut Wizard) -> io::Result<bool> {
        loop {
            self.draw(wizard)?;
            let Event::Key(key) = read()? else { continue };
            if key.kind == KeyEventKind::Release {
                continue;
            }
            let step = wizard.step;
            let control = key.modifiers.contains(KeyModifiers::CONTROL);
            match key.code {
                KeyCode::Char('c') if control => return Ok(false),
                KeyCode::Esc if step == 0 => return Ok(false),
                KeyCode::Esc => wizard.back(),
                KeyCode::Enter => {
                    if wizard.next() {
                        return Ok(true);
                    }
                }
                KeyCode::Up if step == 1 => wizard.selected = wizard.selected.saturating_sub(1),
                KeyCode::Down if step == 1 => {
                    wizard.selected = (wizard.selected + 1).min(wizard.disks.len() - 1)
                }
                KeyCode::Char('u') if control => wizard.answers[step].clear(),
                KeyCode::Backspace => {
                    wizard.answers[step].pop();
                }
                KeyCode::Char(c)
                    if step >= 2
                        && !control
                        && (c.is_ascii_graphic() || c == ' ')
                        && wizard.answers[step].len() < 128 =>
                {
                    wizard.warning = "";
                    wizard.answers[step].push(c);
                }
                _ => {}
            }
        }
    }
}
