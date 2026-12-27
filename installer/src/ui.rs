use crate::{CONFIRM, FIELDS, PASSWORD, Wizard};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, read},
    execute, queue,
    style::{Attribute, Color, Print, ResetColor, SetAttribute, SetForegroundColor as Ink},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::io::{self, BufWriter, Write};

const WHITE: Color = Color::White;
const TEXT: Color = Color::Grey;
const MIN_COLS: u16 = 60;
const MIN_ROWS: u16 = 18;

pub struct Terminal {
    out: BufWriter<io::Stdout>,
    left: u16,
    top: u16,
    width: u16,
    height: u16,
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
            out: BufWriter::new(io::stdout()),
            left: 0,
            top: 0,
            width: 0,
            height: 0,
            accent: if std::env::var("TERM").as_deref() == Ok("linux") {
                Color::Yellow
            } else {
                Color::AnsiValue(209)
            },
        };
        execute!(term.out, EnterAlternateScreen, Hide)?;
        Ok(term)
    }

    fn at(&mut self, row: u16, col: u16, text: &str, color: Color) -> io::Result<()> {
        queue!(
            self.out,
            MoveTo(self.left + col, self.top + row),
            Ink(color),
            Print(text)
        )
    }

    fn line(&mut self, row: u16, text: &str, color: Color) -> io::Result<()> {
        self.at(row, 0, text, color)
    }

    fn pair(&mut self, row: u16, label: &str, value: &str) -> io::Result<()> {
        self.line(row, label, self.accent)?;
        self.at(row, 12, value, WHITE)
    }

    fn frame(&mut self, step: Option<usize>, mode: &str) -> io::Result<bool> {
        let (cols, rows) = terminal::size()?;
        queue!(self.out, Hide, Clear(ClearType::All))?;
        if cols < MIN_COLS || rows < MIN_ROWS {
            let message = if step.is_some() {
                format!("Resize to {MIN_COLS} x {MIN_ROWS} to resume. Ctrl+C cancels.")
            } else {
                "Installing A5OS. Keep power on.".into()
            };
            queue!(self.out, MoveTo(0, 0), Ink(WHITE), Print(message))?;
            return Ok(false);
        }
        self.width = (cols - 2).min(74);
        self.height = rows.min(22);
        self.left = (cols - self.width) / 2;
        self.top = (rows - self.height) / 2;

        self.line(0, "A5OS", self.accent)?;
        self.at(0, 6, "/", TEXT)?;
        self.at(0, 9, mode, WHITE)?;
        self.line(1, &"─".repeat(self.width.into()), Color::DarkGrey)?;
        if let Some(step) = step {
            let total = FIELDS.len();
            self.at(
                0,
                self.width - 7,
                &format!("{:02} / {total}", step + 1),
                self.accent,
            )?;
            let completed = self.width as usize * (step + 1) / total;
            self.line(1, &"─".repeat(completed), self.accent)?;
        }
        Ok(true)
    }

    pub fn status(&mut self, phase: &str) -> io::Result<()> {
        if self.frame(None, "INSTALLING")? {
            self.line(7, phase, WHITE)?;
            self.line(
                9,
                "Keep your computer on. It will power off when finished.",
                self.accent,
            )?;
        }
        self.out.flush()
    }

    fn keys(&mut self, wizard: &Wizard) -> io::Result<()> {
        let action = match wizard.step {
            0 if !wizard.real => "Start preview",
            0 => "Start setup",
            1 => "Select",
            CONFIRM if !wizard.real => "Finish",
            CONFIRM => "Erase disk",
            s if wizard.answers[s].is_empty() && !wizard.default_value().is_empty() => {
                "Use default"
            }
            _ => "Continue",
        };
        self.line(
            self.height - 2,
            &"─".repeat(self.width.into()),
            Color::DarkGrey,
        )?;
        let row = self.top + self.height - 1;
        queue!(
            self.out,
            MoveTo(self.left, row),
            Ink(self.accent),
            SetAttribute(Attribute::Reverse),
            Print(" Enter "),
            SetAttribute(Attribute::Reset),
            Ink(WHITE),
            Print(format!(" {action}"))
        )?;
        if wizard.step != 0 {
            let (key, label) = if wizard.step == 1 {
                ("Up/Down", "Move")
            } else {
                ("Ctrl+U", "Clear")
            };
            queue!(
                self.out,
                Ink(self.accent),
                Print(format!("  {key}")),
                Ink(TEXT),
                Print(format!(" {label}")),
                Ink(self.accent),
                Print("  Esc"),
                Ink(TEXT),
                Print(" Back")
            )?;
        }
        let cancel = if wizard.step == 0 { "Esc" } else { "Ctrl+C" };
        self.at(
            self.height - 1,
            self.width - cancel.len() as u16 - 7,
            cancel,
            self.accent,
        )?;
        queue!(self.out, Ink(TEXT), Print(" Cancel"))
    }

    fn welcome(&mut self, real: bool) -> io::Result<()> {
        let row = self.height / 2 - 4;
        self.pair(row, "Disk", "Choose an internal drive")?;
        self.pair(row + 2, "Region", "Set language, keyboard and time zone")?;
        self.pair(row + 4, "Account", "Create your login and password")?;
        self.pair(
            row + 6,
            "Review",
            "Check the plan and type the confirmation",
        )?;
        if real {
            self.line(
                self.height - 5,
                "Installation erases one whole disk without encryption.",
                Color::Red,
            )?;
            self.line(
                self.height - 4,
                "Nothing changes until you type the final confirmation.",
                TEXT,
            )
        } else {
            self.line(
                self.height - 5,
                "Preview uses a fictional disk. Use a made-up password.",
                WHITE,
            )?;
            self.line(
                self.height - 4,
                "No disks will be scanned or changed.",
                TEXT,
            )
        }
    }

    fn disks(&mut self, wizard: &Wizard) -> io::Result<()> {
        let start = wizard
            .selected
            .saturating_sub(2)
            .min(wizard.disks.len().saturating_sub(4));
        for (i, disk) in wizard.disks.iter().enumerate().skip(start).take(4) {
            let row = self.height / 2 - 4 + 2 * (i - start) as u16;
            let active = i == wizard.selected;
            let color = if active { self.accent } else { TEXT };
            if active {
                self.line(row, ">", color)?;
            }
            self.disk_label(row, 2, &disk.label(), color)?;
        }
        self.line(
            self.height - 5,
            &format!("Disk {} of {}", wizard.selected + 1, wizard.disks.len()),
            WHITE,
        )?;
        self.line(
            self.height - 4,
            "Mounted, removable and USB disks are excluded.",
            TEXT,
        )
    }

    // Disk labels are ASCII. Keep the serial suffix visible on narrow screens.
    fn disk_label(&mut self, row: u16, col: u16, label: &str, color: Color) -> io::Result<()> {
        let limit = (self.width - col) as usize;
        if label.len() <= limit {
            return self.at(row, col, label, color);
        }
        let split = label[..limit].rfind("   ").unwrap_or(limit);
        self.at(row, col, &label[..split], color)?;
        self.at(row + 1, col, label[split..].trim_start(), color)
    }

    fn review(&mut self, wizard: &Wizard) -> io::Result<()> {
        let row = self.height / 2 - 5;
        let user = wizard.profile();
        self.disk_label(row, 0, &wizard.disk().label(), WHITE)?;
        self.pair(row + 2, "Name", &user.name)?;
        self.pair(row + 3, "Login", &user.login)?;
        self.pair(row + 4, "Computer", &user.host)?;
        self.pair(
            row + 5,
            "Region",
            &format!("{}   {} keyboard", user.locale, user.layout),
        )?;
        self.pair(row + 6, "Time zone", &user.zone)?;
        self.line(
            row + 7,
            "Whole disk  /  Unencrypted  /  Power off when complete",
            TEXT,
        )?;
        self.line(
            self.height - 6,
            &format!("Type {} to confirm", wizard.disk().phrase()),
            self.accent,
        )
    }

    fn input(&mut self, wizard: &Wizard, cursor: usize) -> io::Result<()> {
        let step = wizard.step;
        let value = &wizard.answers[step];
        let secret = (PASSWORD..CONFIRM).contains(&step);
        let row = if step == CONFIRM {
            self.height - 5
        } else {
            self.height / 2
        };

        // Repaint just the input and feedback while typing, even on the review page.
        queue!(self.out, Hide)?;
        for offset in 0..=if step == PASSWORD { 2 } else { 1 } {
            queue!(
                self.out,
                MoveTo(0, self.top + row + offset),
                Clear(ClearType::CurrentLine)
            )?;
        }
        if step == PASSWORD && value.len() < 12 {
            self.line(
                row + 2,
                &format!("{} of 12 characters minimum", value.len()),
                TEXT,
            )?;
        }
        if !wizard.warning.is_empty() {
            self.line(row + 1, &format!("! {}", wizard.warning), Color::Red)?;
        }

        // All input is printable ASCII. Only the mask enters the output buffer.
        let room = self.width as usize - 5;
        let room = if secret { room.min(64) } else { room };
        // At the right edge, keep the character under the cursor visible.
        let start = cursor
            .saturating_sub(room - 1)
            .min(value.len().saturating_sub(room));
        let end = (start + room).min(value.len());
        self.line(row, if start > 0 { "< " } else { "> " }, self.accent)?;
        if secret {
            self.at(row, 2, &"*".repeat(end - start), WHITE)?;
        } else {
            self.at(row, 2, &value[start..end], WHITE)?;
        }
        if end < value.len() {
            self.at(row, self.width - 1, ">", self.accent)?;
        }
        queue!(
            self.out,
            MoveTo(self.left + 2 + (cursor - start) as u16, self.top + row),
            Show
        )
    }

    fn draw(&mut self, wizard: &Wizard, cursor: usize) -> io::Result<bool> {
        let step = wizard.step;
        let mode = if wizard.real { "INSTALL" } else { "PREVIEW" };
        if !self.frame(Some(step), mode)? {
            return Ok(false);
        }
        let (title, hint, _) = FIELDS[step];
        let row = if self.height >= 20 { 3 } else { 2 };
        queue!(self.out, SetAttribute(Attribute::Bold))?;
        self.line(row, title, WHITE)?;
        queue!(self.out, SetAttribute(Attribute::Reset))?;
        self.line(
            row + 1,
            hint,
            if step == CONFIRM { Color::Red } else { TEXT },
        )?;
        self.keys(wizard)?;
        match step {
            0 => self.welcome(wizard.real)?,
            1 => self.disks(wizard)?,
            CONFIRM => self.review(wizard)?,
            _ => {
                let row = self.height / 2;
                if wizard.answers[step].is_empty() && !wizard.default_value().is_empty() {
                    self.pair(row - 2, "Default", wizard.default_value())?;
                }
                if step < PASSWORD {
                    self.line(row + 2, "Left/Right to move   Home/End to jump", TEXT)?;
                }
            }
        }
        if step >= 2 {
            self.input(wizard, cursor)?;
        }
        Ok(true)
    }

    pub fn run(&mut self, wizard: &mut Wizard) -> io::Result<bool> {
        let mut cursor = 0;
        let mut ready = self.draw(wizard, cursor)?;
        loop {
            self.out.flush()?;
            let key = match read()? {
                Event::Resize(..) => {
                    ready = self.draw(wizard, cursor)?;
                    continue;
                }
                Event::Key(key) if key.kind != KeyEventKind::Release => key,
                _ => continue,
            };
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                return Ok(false);
            }
            if !ready {
                continue;
            }
            let step = wizard.step;
            match key.code {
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
                _ if step >= 2 => {
                    let empty = wizard.answers[step].is_empty();
                    edit(wizard, &mut cursor, key);
                    // The default and Enter label change together.
                    if empty != wizard.answers[step].is_empty()
                        && !wizard.default_value().is_empty()
                    {
                        ready = self.draw(wizard, cursor)?;
                    } else {
                        self.input(wizard, cursor)?;
                    }
                    continue;
                }
                _ => {}
            }
            cursor = wizard.answers[wizard.step].len();
            ready = self.draw(wizard, cursor)?;
        }
    }
}

fn edit(wizard: &mut Wizard, cursor: &mut usize, key: KeyEvent) {
    let value = &mut wizard.answers[wizard.step];
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    let movable = !(PASSWORD..CONFIRM).contains(&wizard.step);
    match key.code {
        KeyCode::Left if movable => *cursor = cursor.saturating_sub(1),
        KeyCode::Right if movable => *cursor = (*cursor + 1).min(value.len()),
        KeyCode::Home if movable => *cursor = 0,
        KeyCode::End if movable => *cursor = value.len(),
        KeyCode::Char('u') if control => {
            wizard.warning = "";
            value.clear();
            *cursor = 0;
        }
        KeyCode::Backspace if *cursor > 0 => {
            wizard.warning = "";
            *cursor -= 1;
            value.remove(*cursor);
        }
        KeyCode::Delete if *cursor < value.len() => {
            wizard.warning = "";
            value.remove(*cursor);
        }
        KeyCode::Char(c) if !control => {
            if !c.is_ascii_graphic() && c != ' ' {
                wizard.warning = "Use printable ASCII characters.";
            } else if value.len() >= 128 {
                wizard.warning = "Limit reached. Delete a character to continue.";
            } else {
                wizard.warning = "";
                value.insert(*cursor, c);
                *cursor += 1;
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Disk;

    #[test]
    fn editing_at_the_limit_keeps_the_cursor_and_clears_stale_feedback() {
        let mut wizard = Wizard::new(false, vec![Disk::demo()]);
        wizard.step = 2;
        let mut cursor = 0;
        let mut press = |key| {
            edit(
                &mut wizard,
                &mut cursor,
                KeyEvent::new(key, KeyModifiers::NONE),
            );
            (cursor, wizard.warning)
        };
        for _ in 0..128 {
            press(KeyCode::Char('x'));
        }
        assert!(!press(KeyCode::Char('y')).1.is_empty());
        assert_eq!(press(KeyCode::Home).0, 0);
        assert_eq!(press(KeyCode::Delete), (0, ""));
        assert_eq!(press(KeyCode::Char('a')), (1, ""));
        assert_eq!(press(KeyCode::End).0, 128);
        assert_eq!(press(KeyCode::Right).0, 128);
        assert_eq!(press(KeyCode::Backspace), (127, ""));
        assert!(wizard.answers[2].starts_with('a'));
    }
}
