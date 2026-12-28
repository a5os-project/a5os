use crate::{
    backend::Phase,
    region::Kind,
    wizard::{Action, ConfirmedDisk, FIELDS, Field, Page, REGIONS, Wizard},
};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyCode, KeyEventKind, KeyModifiers, read},
    execute, queue,
    style::{Color, Print, ResetColor, SetBackgroundColor as Paper, SetForegroundColor as Ink},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::io::{self, BufWriter, Write};
use std::time::Duration;

const MIN_COLS: u16 = 60;
const MIN_ROWS: u16 = 18;
const WHITE: Color = Color::White;
const TEXT: Color = Color::Grey;
const DIM: Color = Color::DarkGrey;
const WORDMARK: [&str; 4] = [
    r"    _   ___  ___  ___ ",
    r"   /_\ | __|/ _ \/ __|",
    r"  / _ \|__ \ (_) \__ \",
    r" /_/ \_\___/\___/|___/",
];

// Compose the visible rows before writing. A keystroke or clock tick only
// repaints affected lines, and the terminal never receives a plaintext secret.
struct Frame {
    size: (u16, u16),
    width: u16,
    height: u16,
    left: u16,
    top: u16,
    title: u16,
    accent: Color,
    lines: Vec<Vec<u8>>,
    cursor: Option<MoveTo>,
}

impl Frame {
    fn new((cols, rows): (u16, u16), accent: Color) -> Self {
        let width = cols.saturating_sub(2).clamp(1, 76);
        let height = rows.clamp(1, 24);
        Self {
            size: (cols, rows),
            width,
            height,
            left: cols.saturating_sub(width) / 2,
            top: rows.saturating_sub(height) / 2,
            title: match height {
                23.. => 6,
                20.. => 3,
                _ => 2,
            },
            accent,
            lines: vec![Vec::new(); height as usize],
            cursor: None,
        }
    }

    fn fits(&self) -> bool {
        self.size.0 >= MIN_COLS && self.size.1 >= MIN_ROWS
    }

    fn put(&mut self, row: u16, col: u16, text: &str, color: Color) {
        let room = usize::from(self.width.saturating_sub(col));
        let end = text.char_indices().nth(room).map_or(text.len(), |(n, _)| n);
        let line = &mut self.lines[row as usize];
        queue!(
            line,
            MoveTo(self.left + col, self.top + row),
            Ink(color),
            Print(&text[..end])
        )
        .unwrap();
    }

    fn line(&mut self, row: u16, text: &str, color: Color) {
        self.put(row, 0, text, color);
    }

    fn right(&mut self, row: u16, text: &str, color: Color) {
        self.put(
            row,
            self.width.saturating_sub(text.len() as u16),
            text,
            color,
        );
    }

    fn tab(&mut self, row: u16, col: u16, text: &str) {
        let line = &mut self.lines[row as usize];
        queue!(
            line,
            MoveTo(self.left + col, self.top + row),
            Ink(Color::Black),
            Paper(self.accent),
            Print(text),
            ResetColor
        )
        .unwrap();
    }

    fn header(&mut self, mode: &str, step: Option<usize>) {
        let wide = self.title == 6;
        if wide {
            for (i, text) in WORDMARK.iter().enumerate() {
                self.line(i as u16, text, self.accent);
            }
            self.right(1, mode, TEXT);
        } else {
            self.line(0, "A5OS", self.accent);
            self.put(0, 6, mode, TEXT);
        }
        let row = if wide { 3 } else { 0 };
        if let Some(step) = step {
            let mut x = self.width - 34;
            for (i, label) in [" Disk ", " Region ", " Account ", " Review "]
                .iter()
                .enumerate()
            {
                if i == step {
                    self.tab(row, x, label);
                } else {
                    self.put(row, x, label, if i < step { self.accent } else { TEXT });
                }
                x += label.len() as u16 + 1;
            }
        }
        self.line(row + 1, &"─".repeat(self.width.into()), DIM);
    }

    fn keys(&mut self, pairs: &[(&str, &str)]) {
        let row = self.height - 1;
        self.line(row - 1, &"─".repeat(self.width.into()), DIM);
        let mut x = 0;
        for &(key, text) in pairs {
            self.put(row, x, key, self.accent);
            x += key.len() as u16 + 1;
            self.put(row, x, text, TEXT);
            x += text.len() as u16 + 3;
        }
    }

    fn heading(&mut self, title: &str, hint: &str) {
        self.line(self.title, title, WHITE);
        self.line(self.title + 1, hint, TEXT);
    }

    fn selected(&mut self, row: u16, active: bool) -> Color {
        if active {
            self.tab(row, 0, " > ");
            self.accent
        } else {
            TEXT
        }
    }

    // Only the ASCII code, path, size, serial and model go into this label.
    // Prefer a second line to losing the identifying suffix on narrow screens.
    fn disk(&mut self, row: u16, label: &str, color: Color) {
        let room = (self.width - 4) as usize;
        if label.len() > room {
            let n = label[..room].rfind("   ").unwrap_or(room);
            self.put(row, 4, &label[..n], color);
            self.put(row + 1, 4, label[n..].trim_start(), color);
        } else {
            self.put(row, 4, label, color);
        }
    }

    fn disks(&mut self, w: &Wizard) {
        if w.disks.is_empty() {
            self.heading(
                "No suitable disk found",
                "Connect an internal disk of at least 32 GiB.",
            );
            self.line(
                self.title + 4,
                "A disk needs a stable serial and no active volumes.",
                WHITE,
            );
            self.line(
                self.title + 5,
                "USB, removable and read-only disks are excluded.",
                TEXT,
            );
            self.keys(&[("Enter", "Rescan"), ("Esc", "Cancel")]);
            return;
        }
        self.heading(
            "Install A5OS",
            "Choose a disk. Nothing changes until you confirm.",
        );
        let count = ((self.height - self.title - 10) / 2) as usize;
        let start = window(w.selected, w.disks.len(), count);
        for (i, disk) in w.disks.iter().enumerate().skip(start).take(count) {
            let padding = count.saturating_sub(w.disks.len()) as u16;
            let row = self.title + 3 + padding + 2 * (i - start) as u16;
            let color = self.selected(row, i == w.selected);
            self.disk(row, &disk.label(), color);
        }
        if w.disks.len() > 1 {
            self.right(
                self.title,
                &format!("Disk {} of {}", w.selected + 1, w.disks.len()),
                TEXT,
            );
        }
        if w.real {
            self.line(
                self.height - 5,
                "All partitions on the selected disk will be erased.",
                Color::Red,
            );
            self.line(
                self.height - 4,
                "Whole disk  /  Unencrypted  /  Back up your files first.",
                TEXT,
            );
        } else {
            self.line(
                self.height - 5,
                "Fictional disk. Use a made-up password.",
                WHITE,
            );
            self.line(
                self.height - 4,
                "No disks will be scanned or changed.",
                TEXT,
            );
        }
        if w.disks.len() == 1 {
            self.keys(&[("Enter", "Select"), ("Esc", "Cancel")]);
        } else {
            self.keys(&[("Enter", "Select"), ("Up/Down", "Move"), ("Esc", "Cancel")]);
        }
    }

    fn choice_label(&mut self, row: u16, col: u16, label: &str, code: &str, color: Color) {
        let room = (self.width - col) as usize;
        let free = room.saturating_sub(code.len() + 2);
        if label.chars().count() > free {
            let short: String = label.chars().take(free.saturating_sub(1)).collect();
            self.put(row, col, &format!("{short}…"), color);
        } else {
            self.put(row, col, label, color);
        }
    }

    fn region(&mut self, w: &Wizard) {
        self.heading(
            "Set your region",
            if w.focus == REGIONS.len() {
                "Accept these settings or select one to change it."
            } else {
                "Type to search or press Enter to browse."
            },
        );
        for (i, kind) in REGIONS.into_iter().enumerate() {
            let row = self.title + 3 + i as u16 * 2;
            let color = self.selected(row, w.focus == i);
            self.put(row, 4, kind.label(), color);
            let code = &w.codes[i];
            if let Some(choice) = w.region.lookup(kind, code) {
                self.choice_label(row, 16, &choice.label, code, WHITE);
            }
            self.right(row, code, color);
        }
        let row = self.title + 9;
        let color = self.selected(row, w.focus == REGIONS.len());
        self.put(row, 4, "Continue", color);
        self.line(
            self.height - 4,
            "Setup uses a US keyboard until the first login.",
            TEXT,
        );
        self.keys(&[
            ("Enter", "Select"),
            ("Up/Down", "Move"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn search(&mut self, w: &Wizard, kind: Kind) {
        let results = w.region.search(kind, &w.query);
        self.heading(
            kind.label(),
            "Type a name or code to filter. Ctrl+U clears the search.",
        );
        self.line(self.title + 3, "> ", self.accent);
        self.input(self.title + 3, 2, &w.query, w.cursor, false);
        let count = (self.height - self.title - 9) as usize;
        let start = window(w.result, results.len(), count);
        if results.is_empty() {
            self.line(self.title + 5, "No matches. Try a shorter search.", TEXT);
        } else {
            for (i, choice) in results.iter().enumerate().skip(start).take(count) {
                let row = self.title + 5 + (i - start) as u16;
                let color = self.selected(row, i == w.result);
                self.choice_label(row, 4, &choice.label, &choice.code, color);
                self.right(row, &choice.code, color);
            }
            if w.warning.is_empty() {
                self.right(
                    self.height - 3,
                    &format!("{} of {}", w.result + 1, results.len()),
                    TEXT,
                );
            }
        }
        self.keys(&[
            ("Enter", "Choose"),
            ("Up/Down", "Move"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn input(&mut self, row: u16, col: u16, value: &str, cursor: usize, hidden: bool) {
        let room = usize::from(self.width - col - 1);
        let start = cursor
            .saturating_sub(room - 1)
            .min(value.len().saturating_sub(room));
        let end = (start + room).min(value.len());
        if start > 0 {
            self.put(row, col - 1, "<", self.accent);
        }
        if hidden {
            self.put(row, col, &"*".repeat(end - start), WHITE);
        } else {
            self.put(row, col, &value[start..end], WHITE);
        }
        if end < value.len() {
            self.right(row, ">", self.accent);
        }
        self.cursor = Some(MoveTo(
            self.left + col + (cursor - start) as u16,
            self.top + row,
        ));
    }

    fn account(&mut self, w: &Wizard) {
        self.heading(
            "Create your account",
            "Enter a login and password. Use Tab to edit any field.",
        );
        let focus = FIELDS[w.focus];
        for (i, field) in FIELDS.into_iter().enumerate() {
            let row = self.title + 3 + i as u16 + if i >= 3 { 2 } else { 0 };
            let color = self.selected(row, field == focus);
            self.put(row, 4, field.label(), color);
            let value = w.answer(field);
            if field == focus {
                self.input(row, 17, value, w.cursor, field.hidden());
            } else if field.hidden() {
                self.put(row, 17, &"*".repeat(value.len()), TEXT);
            } else {
                self.put(row, 17, w.value(field), WHITE);
            }
        }
        let hint = match focus {
            Field::Login => "Start with a lowercase letter. Use a-z, 0-9, - or _.",
            Field::Password => "Use the US keyboard. Your password stays hidden.",
            Field::Repeat => "Type the password again using the US keyboard.",
            Field::Name => "Leave blank to use your login as your display name.",
            Field::Host => "Leave blank for a5os. Use a-z, 0-9 or hyphens.",
        };
        self.line(self.height - 4, hint, TEXT);
        let action = if focus == Field::Repeat {
            "Review"
        } else {
            "Next"
        };
        self.keys(&[
            ("Enter", action),
            ("Ctrl+U", "Clear"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn review(&mut self, w: &Wizard) {
        let row = self.title;
        self.line(row, "Review installation", WHITE);
        if w.real {
            self.line(
                row + 1,
                "All partitions will be erased. This cannot be undone.",
                Color::Red,
            );
        } else {
            self.line(row + 1, "Fictional disk. No files will be changed.", TEXT);
        }
        self.disk(row + 2, &w.disk().label(), WHITE);
        let user = w.profile();
        let region = format!("{}   {} keyboard", user.locale, user.layout);
        for (i, (name, value)) in [
            ("Login", user.login),
            ("Your name", user.name),
            ("Computer", user.host),
            ("Region", region),
            ("Time zone", user.zone),
        ]
        .into_iter()
        .enumerate()
        {
            self.line(row + 4 + i as u16, name, TEXT);
            self.put(row + 4 + i as u16, 13, &value, WHITE);
        }
        self.line(
            row + 9,
            "Whole disk  /  Unencrypted  /  Power off when complete",
            TEXT,
        );
        let action = if w.real {
            format!(" Erase {} and install A5OS ", w.disk().path)
        } else {
            " Finish preview ".to_owned()
        };
        self.tab(self.height - 5, 0, " F10 ");
        self.put(self.height - 5, 6, &action, WHITE);
        self.keys(&[("Esc", "Back"), ("Ctrl+C", "Cancel")]);
    }

    fn setup(&mut self, w: &Wizard) {
        if !self.fits() {
            self.line(0, "Resize to 60 x 18 to resume. Ctrl+C cancels.", WHITE);
            return;
        }
        let step = match w.page {
            Page::Disk => 0,
            Page::Region | Page::Search(_) => 1,
            Page::Account => 2,
            Page::Review => 3,
        };
        self.header(if w.real { "INSTALL" } else { "PREVIEW" }, Some(step));
        match w.page {
            Page::Disk => self.disks(w),
            Page::Region => self.region(w),
            Page::Search(kind) => self.search(w, kind),
            Page::Account => self.account(w),
            Page::Review => self.review(w),
        }
        if !w.warning.is_empty() {
            self.line(self.height - 3, w.warning, Color::Red);
        }
    }

    fn progress(&mut self, phase: Phase, elapsed: Duration, checked: Option<(u64, u64)>) {
        if !self.fits() {
            self.line(0, "Installing A5OS. Keep power on.", WHITE);
            return;
        }
        let done = phase == Phase::Done;
        self.header(if done { "FINISHED" } else { "INSTALLING" }, None);
        let seconds = elapsed.as_secs();
        self.line(
            self.title,
            if done {
                "Installation complete"
            } else {
                "Installing A5OS"
            },
            WHITE,
        );
        self.right(
            self.title,
            &format!("{:02}:{:02}", seconds / 60, seconds % 60),
            self.accent,
        );

        for (i, (step, title)) in [
            (Phase::Verify, "Verify the desktop image"),
            (Phase::Partition, "Prepare the selected disk"),
            (Phase::Copy, "Copy the desktop"),
            (Phase::Configure, "Configure the system"),
            (Phase::Boot, "Install the signed bootloader"),
            (Phase::Account, "Create your account"),
            (Phase::Sync, "Save changes and unmount"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = self.title + 3 + i as u16;
            if (step as usize) < phase as usize {
                self.line(row, "[+]", Color::Green);
                self.put(row, 5, title, WHITE);
            } else {
                let color = self.selected(row, step == phase);
                self.put(row, 5, title, color);
            }
            if step == Phase::Verify
                && let Some((bytes, total)) = checked
                && total != 0
            {
                if bytes == total {
                    self.right(row, "Checking size", self.accent);
                } else {
                    self.right(row, &format!("{}%", 100 * bytes / total), self.accent);
                }
            }
            if step == Phase::Copy
                && phase == step
                && let Some(bytes) = crate::backend::target_usage()
            {
                self.right(
                    row,
                    &format!("{:.1} GiB in use", bytes as f64 / (1_u64 << 30) as f64),
                    TEXT,
                );
            }
        }
        self.line(
            self.height - 4,
            "Keep power on. Remove the installer after power off.",
            TEXT,
        );
    }
}

fn window(selected: usize, len: usize, count: usize) -> usize {
    selected
        .saturating_sub(count / 2)
        .min(len.saturating_sub(count))
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Kind::Language => "Language",
            Kind::Keyboard => "Keyboard",
            Kind::Zone => "Time zone",
        }
    }
}

// The live console has no shell to return to. Keep the final message in
// the same layout after restoring normal terminal input and leaving the TUI.
pub fn notice(title: &str, detail: &str, hint: &str) -> anyhow::Result<()> {
    let mut frame = Frame::new(terminal::size()?, Color::Yellow);
    if frame.fits() {
        frame.header("", None);
        frame.line(frame.title, title, WHITE);
        let mut row = frame.title + 2;
        let mut line = String::new();
        for word in detail.split_whitespace() {
            if !line.is_empty() && line.len() + word.len() + 1 > usize::from(frame.width) {
                frame.line(row, &line, TEXT);
                line.clear();
                row += 1;
                if row == frame.height - 5 {
                    break;
                }
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        frame.line(row, &line, TEXT);
        frame.line(frame.height - 4, hint, frame.accent);
    } else {
        frame.line(0, title, WHITE);
    }
    let mut out = io::stdout().lock();
    queue!(out, Clear(ClearType::All))?;
    for line in frame.lines {
        out.write_all(&line)?;
    }
    execute!(out, ResetColor, MoveTo(0, frame.size.1.saturating_sub(2)))?;
    Ok(())
}

pub struct Terminal {
    out: BufWriter<io::Stdout>,
    previous: Option<Frame>,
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
            previous: None,
            accent: if std::env::var("TERM").as_deref() == Ok("linux") {
                Color::Yellow
            } else {
                Color::AnsiValue(209)
            },
        };
        execute!(term.out, EnterAlternateScreen, Hide)?;
        Ok(term)
    }

    fn show(&mut self, frame: Frame) -> io::Result<()> {
        let previous = self.previous.as_ref().filter(|old| old.size == frame.size);
        queue!(self.out, Hide)?;
        if previous.is_none() {
            queue!(self.out, Clear(ClearType::All))?;
        }
        for (i, row) in frame.lines.iter().enumerate() {
            if previous.is_some_and(|old| &old.lines[i] == row) {
                continue;
            }
            if previous.is_some() {
                queue!(
                    self.out,
                    MoveTo(0, frame.top + i as u16),
                    Clear(ClearType::CurrentLine)
                )?;
            }
            self.out.write_all(row)?;
        }
        if let Some(cursor) = frame.cursor {
            queue!(self.out, cursor, Show)?;
        }
        self.previous = Some(frame);
        self.out.flush()
    }

    pub fn status(
        &mut self,
        phase: Phase,
        elapsed: Duration,
        checked: Option<(u64, u64)>,
    ) -> io::Result<()> {
        let mut frame = Frame::new(terminal::size()?, self.accent);
        frame.progress(phase, elapsed, checked);
        self.show(frame)
    }

    pub fn run(&mut self, wizard: &mut Wizard) -> anyhow::Result<Option<ConfirmedDisk>> {
        loop {
            let mut frame = Frame::new(terminal::size()?, self.accent);
            frame.setup(wizard);
            let ready = frame.fits();
            self.show(frame)?;
            let key = match read()? {
                Event::Key(key) if key.kind != KeyEventKind::Release => key,
                _ => continue,
            };
            if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
                return Ok(None);
            }
            if !ready {
                continue;
            }
            if wizard.disks.is_empty() {
                match key.code {
                    KeyCode::Esc => return Ok(None),
                    KeyCode::Enter if wizard.real => wizard.disks = crate::backend::disks()?,
                    _ => {}
                }
                continue;
            }
            match wizard.key(key) {
                Action::Cancel => return Ok(None),
                Action::Confirm(disk) => return Ok(Some(disk)),
                Action::Stay => {}
            }
        }
    }
}
