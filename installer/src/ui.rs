use crate::{
    backend::{Disk, Phase, Space, inspect},
    region::Kind,
    verify::Verification,
    wizard::{Action, ConfirmedDisk, DISK_FIELDS, FIELDS, Field, Page, REGIONS, Wizard},
};
use anyhow::Context;
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{Event, KeyCode, KeyEventKind, KeyModifiers, poll, read},
    execute, queue,
    style::{Color, Print, ResetColor, SetBackgroundColor as Paper, SetForegroundColor as Ink},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::io::{self, BufWriter, Write};
use std::time::Duration;
use zeroize::Zeroize;

mod finish;

const MIN_COLS: u16 = 60;
const MIN_ROWS: u16 = 18;
const WHITE: Color = Color::White;
const TEXT: Color = Color::Grey;
const DIM: Color = Color::DarkGrey;
// The wordmark in half blocks: the open A, the leaning 5 against it, then OS.
// fonts.py adds the half blocks, which Debian's console fonts lack.
const LOGO: [(&str, &str, &str); 6] = [
    (
        "     ▄████▄   ",
        "█████████████   ",
        "▄████████▄    ▄█████████",
    ),
    (
        "    ▄██████▄   ",
        "████▀▀▀▀▀▀▀   ",
        "████▀▀▀▀████  ████▀▀▀▀▀▀▀",
    ),
    (
        "   ▄███▀▀███▄   ",
        "████▄▄▄▄▄    ",
        "████    ████  ████▄▄▄▄▄▄",
    ),
    (
        "  ▄███▀  ▀███▄   ",
        "▀▀▀▀▀████▄  ",
        "████    ████   ▀▀▀▀▀▀████▄",
    ),
    (
        " ▄███▀    ▀███▄  ",
        "▄▄▄▄▄████▀  ",
        "████▄▄▄▄████  ▄▄▄▄▄▄▄████▀",
    ),
    (
        "▄███▀      ▀███▄ ",
        "████████▀    ",
        "▀████████▀   █████████▀",
    ),
];
const LOGO_WIDTH: u16 = 55;
// Smaller screens get the short mark.
const MARK: [(&str, &str); 3] = [
    ("  ▄██▄ ", "██▀▀▀▀▀"),
    (" ▄█▀▀█▄ ", "▀▀▀▀▀█▄"),
    ("▄█▀  ▀█▄ ", "▄▄▄▄█▀"),
];
const STEPS: [&str; 5] = [" Disk ", " Region ", " Encrypt ", " Account ", " Review "];

// Compose the visible rows before writing. A keystroke or clock tick only
// repaints affected lines. The recovery key is the only secret among them, so
// frames are wiped, and so is the output buffer after its page.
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
    secret: bool,
}

impl Drop for Frame {
    fn drop(&mut self) {
        self.lines.zeroize();
    }
}

impl Frame {
    fn new((cols, rows): (u16, u16), accent: Color) -> Self {
        let width = cols.saturating_sub(2).clamp(1, 76);
        // The full logo adds four rows. Every page keeps the same space below.
        let most = if rows >= 35 { 33 } else { 29 };
        let height = rows.saturating_sub(2).max(rows.min(23)).clamp(1, most);
        Self {
            size: (cols, rows),
            width,
            height,
            left: cols.saturating_sub(width) / 2,
            top: rows.saturating_sub(height) / 2,
            title: match height {
                33.. => 11,
                28.. => 7,
                23.. => 6,
                20.. => 3,
                _ => 2,
            },
            accent,
            lines: vec![Vec::new(); height as usize],
            cursor: None,
            secret: false,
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
            self.width.saturating_sub(text.chars().count() as u16),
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
        let row = match self.title {
            8.. => {
                let left = self.width.saturating_sub(LOGO_WIDTH) / 2;
                for (row, (a, five, os)) in (0..).zip(LOGO) {
                    let mut col = left;
                    for (part, color) in [(a, WHITE), (five, self.accent), (os, WHITE)] {
                        self.put(row, col, part, color);
                        col += part.chars().count() as u16;
                    }
                }
                8
            }
            6.. => {
                for (row, (a, five)) in (0..).zip(MARK) {
                    self.line(row, a, WHITE);
                    self.put(row, a.chars().count() as u16, five, self.accent);
                }
                3
            }
            _ => {
                self.line(0, "A", WHITE);
                self.put(0, 1, "5", self.accent);
                0
            }
        };
        // Steps lead under the full logo and close the line next to a mark.
        let wide = STEPS
            .iter()
            .map(|label| label.len() as u16 + 1)
            .sum::<u16>()
            - 1;
        let mut x = if row == 8 { 0 } else { self.width - wide };
        match row {
            8 if step.is_none() => self.line(row, mode, TEXT),
            8 => self.right(row, mode, TEXT),
            3 => self.right(1, mode, TEXT),
            _ => self.put(0, 4, mode, TEXT),
        }
        if let Some(step) = step {
            for (i, label) in STEPS.into_iter().enumerate() {
                if i == step {
                    self.tab(row, x, label);
                } else {
                    self.put(row, x, label, if i < step { self.accent } else { TEXT });
                }
                x += label.len() as u16 + 1;
            }
        }
        self.rule(row + 1);
    }

    fn rule(&mut self, row: u16) {
        self.line(row, &"─".repeat(self.width.into()), DIM);
    }

    fn keys(&mut self, pairs: &[(&str, &str)]) {
        let row = self.height - 1;
        self.rule(row - 1);
        let mut x = 0;
        for (i, &(key, text)) in pairs.iter().enumerate() {
            if i + 1 == pairs.len() {
                x = self.width - (key.len() + text.len() + 1) as u16;
            }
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

    fn field(&mut self, row: u16, active: bool, label: &str) {
        if active {
            self.tab(row, 0, &format!(" > {label:<12}"));
        } else {
            self.put(row, 3, label, TEXT);
        }
    }

    // Always give path and ID their own line, even at 60 columns. The
    // preferred model and capacity are independent of their lengths.
    fn disk(&mut self, row: u16, disk: &Disk, selected: bool) {
        let size = disk.capacity();
        if selected {
            let space = usize::from(self.width) - size.len() - 4;
            self.tab(row, 0, &format!(" > {:<space$}{size} ", disk.model()));
        } else {
            self.put(row, 3, disk.model(), WHITE);
            self.right(row, &format!("{size} "), WHITE);
        }
        self.put(row + 1, 3, &disk.path, TEXT);
        self.right(
            row + 1,
            &format!("Serial ending in {} ", disk.serial_suffix()),
            TEXT,
        );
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
        if w.disks.len() > 1 {
            self.right(
                self.title,
                &format!("Disk {} of {}", w.selected + 1, w.disks.len()),
                TEXT,
            );
        }
        let area = self.height - self.title - 9;
        let spacing = if area >= 8 { 3 } else { 2 };
        let count = ((area + spacing - 2) / spacing) as usize;
        let start = window(w.selected, w.disks.len(), count);
        let used = (w.disks.len().min(count) as u16 - 1) * spacing + 2;
        let first = self.title + 3 + ((area - used) / 2).min(1);
        for (i, disk) in w.disks.iter().enumerate().skip(start).take(count) {
            self.disk(first + spacing * (i - start) as u16, disk, i == w.selected);
        }
        if let Some(space) = w.space() {
            self.line(
                self.height - 5,
                &format!("It holds {} and free space.", space.systems()),
                WHITE,
            );
            self.line(
                self.height - 4,
                "Next, choose to keep everything on it or to erase it.",
                TEXT,
            );
        } else if !w.empty() {
            let found = w.held().map_or(UNKNOWN, |held| &held.found);
            self.line(self.height - 5, found, WHITE);
            self.line(
                self.height - 4,
                "Next, see why A5OS cannot be installed beside it.",
                TEXT,
            );
        } else if w.real {
            self.line(
                self.height - 5,
                "Setup found no partitions or files on this disk.",
                WHITE,
            );
            self.line(
                self.height - 4,
                "Setup uses all of it. You can choose encryption next.",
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
            self.keys(&[("Enter", "Continue"), ("Esc", "Cancel")]);
        } else {
            self.keys(&[
                ("Enter", "Continue"),
                ("Up/Down", "Select disk"),
                ("Esc", "Cancel"),
            ]);
        }
    }

    fn about(&mut self, title: &str, w: &Wizard) {
        let disk = w.disk();
        self.heading(
            title,
            &format!("{}  {}  {}", disk.model(), disk.capacity(), disk.path),
        );
    }

    fn paragraph(&mut self, row: u16, text: &str, color: Color) -> u16 {
        let lines = wrap(text, usize::from(self.width));
        for (i, line) in lines.iter().enumerate() {
            self.line(row + i as u16, line, color);
        }
        row + lines.len() as u16
    }

    // A disk in use without room. Going back comes first and is selected.
    fn held(&mut self, w: &Wizard) {
        self.about("This disk is not empty", w);
        let first = self.title + if self.height >= 20 { 3 } else { 2 };
        match w.held() {
            Some(held) => {
                let row = self.paragraph(first, &held.found, WHITE);
                let row = self.paragraph(row, &held.reason, WHITE);
                self.paragraph(row, &held.advice, TEXT);
            }
            None => {
                self.paragraph(first, UNKNOWN, WHITE);
            }
        }
        for (i, (title, color)) in [
            ("Keep everything and go back", WHITE),
            ("Erase this disk with everything on it", Color::Red),
        ]
        .into_iter()
        .enumerate()
        {
            let row = self.height - 5 + i as u16;
            if w.keep == (i == 0) {
                self.tab(row, 0, &format!(" > {title} "));
            } else {
                self.put(row, 3, title, color);
            }
        }
        self.keys(&[
            ("Enter", if w.keep { "Go back" } else { "Continue" }),
            ("Up/Down", "Choose"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn erase(&mut self, w: &Wizard) {
        self.about("Erase this disk?", w);
        let first = self.title + if self.height >= 20 { 3 } else { 2 };
        let found = match (w.space(), w.held()) {
            (Some(space), _) => space.found(),
            (None, Some(held)) => held.found.clone(),
            (None, None) => UNKNOWN.into(),
        };
        let row = self.paragraph(first, &found, WHITE);
        let row = self.paragraph(
            row,
            "Erasing deletes all of it. Nothing can be recovered afterwards.",
            Color::Red,
        );
        self.line(row + 1, "To go on, type the word ERASE.", WHITE);
        self.tab(row + 3, 0, " Word ");
        self.input(row + 3, 8, &w.word, w.cursor, false);
        if w.warning.is_empty() {
            self.line(
                self.height - 4,
                "Setup uses US keys until you choose a keyboard.",
                TEXT,
            );
        }
        self.keys(&[
            ("Enter", "Continue"),
            ("Ctrl+U", "Clear"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    // Two choices with opposite results. Each states its own in full.
    fn space(&mut self, w: &Wizard, space: &Space) {
        self.about("Keep or erase?", w);
        let systems = space.systems();
        let first = self.title + 3;
        let width = usize::from(self.width);
        for (i, (title, size, result, color)) in [
            (
                "Use free space",
                space.capacity(),
                format!("Erases nothing. Keeps {systems} and all partitions."),
                Color::Green,
            ),
            (
                "Erase disk",
                w.disk().capacity(),
                format!("Deletes {systems} and all other files."),
                Color::Red,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let row = first + 3 * i as u16;
            if w.beside == (i == 0) {
                let room = width - size.len() - 4;
                self.tab(row, 0, &format!(" > {title:<room$}{size} "));
            } else {
                self.put(row, 3, title, WHITE);
                self.right(row, &format!("{size} "), WHITE);
            }
            self.put(row + 1, 3, &result, color);
        }
        let list = first + 6;
        if w.beside {
            let kept = space.kept();
            let room = usize::from(self.height - 3 - list);
            let shown = if kept.len() > room {
                room - 1
            } else {
                kept.len()
            };
            for (i, (name, size, purpose)) in kept.iter().take(shown).enumerate() {
                let row = list + i as u16;
                self.put(row, 3, "Stays", TEXT);
                self.put(row, 10, name, WHITE);
                self.put(row, 24, size, WHITE);
                self.put(row, 36, purpose, TEXT);
            }
            if shown < kept.len() {
                self.put(
                    list + shown as u16,
                    3,
                    &format!("and {} more, unchanged", kept.len() - shown),
                    TEXT,
                );
            }
        } else {
            self.line(
                list,
                "Nothing on this disk can be recovered afterwards.",
                Color::Red,
            );
        }
        self.keys(&[
            ("Enter", "Continue"),
            ("Up/Down", "Choose"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn choice_label(&mut self, row: u16, col: u16, label: &str, code: &str, color: Color) {
        if label == code {
            self.put(row, col, label, color);
            return;
        }
        self.right(row, code, TEXT);
        let room = usize::from(self.width - col);
        let free = room.saturating_sub(code.len() + 2);
        if label.chars().count() > free {
            let short: String = label.chars().take(free.saturating_sub(1)).collect();
            self.put(row, col, &format!("{short}…"), color);
        } else {
            self.put(row, col, label, color);
        }
    }

    fn region(&mut self, w: &Wizard) {
        let accept = w.focus == REGIONS.len();
        self.heading(
            "Set your region",
            if accept {
                "Use these settings or press 1, 2 or 3 to change one."
            } else {
                "Type to search or press Enter to browse."
            },
        );
        let first = self.title + 3 + self.padding();
        for (i, kind) in REGIONS.into_iter().enumerate() {
            let row = first + i as u16 * 2;
            let active = w.focus == i;
            let label = format!("{}  {}", i + 1, kind.label());
            if active {
                self.tab(row, 0, &format!(" {label:<14}"));
            } else {
                self.put(row, 1, &(i + 1).to_string(), self.accent);
                self.put(row, 4, kind.label(), TEXT);
            }
            let code = &w.codes[i];
            self.choice_label(row, 17, w.region.label(kind, code), code, WHITE);
        }
        self.field(first + 6, accept, "Continue");
        self.line(
            self.height - 4,
            if w.us_keys {
                "Type with US keys for now. Alt+Shift switches after sign-in."
            } else if w.codes[1] == Kind::Keyboard.default_code() {
                "Choose your keyboard before you type a password."
            } else {
                "Passwords now use this keyboard, as they will at sign-in."
            },
            TEXT,
        );
        self.keys(&[
            ("Enter", if accept { "Continue" } else { "Browse" }),
            ("Up/Down", "Move"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn padding(&self) -> u16 {
        (self.height - self.title - 16) / 3
    }

    fn search(&mut self, w: &Wizard, kind: Kind) {
        let results = w.region.search(kind, &w.query);
        self.heading(
            kind.label(),
            match kind {
                Kind::Language => "Search by language, country or code.",
                Kind::Keyboard => "Search by layout, country or code.",
                Kind::Zone => "Search by city, country or time zone.",
            },
        );
        self.tab(self.title + 3, 0, " Search ");
        self.input(self.title + 3, 10, &w.query, w.cursor, false);
        let count = (self.height - self.title - 9) as usize;
        let start = window(w.result, results.len(), count);
        if results.is_empty() {
            self.line(self.title + 5, "No matches. Try a shorter search.", TEXT);
        } else {
            for (i, choice) in results.iter().enumerate().skip(start).take(count) {
                let row = self.title + 5 + (i - start) as u16;
                let color = self.selected(row, i == w.result);
                self.choice_label(row, 4, &choice.label, &choice.code, color);
            }
            self.right(
                self.title,
                &format!("{} of {}", w.result + 1, results.len()),
                TEXT,
            );
        }
        self.keys(&[
            ("Enter", "Choose"),
            ("Up/Down", "Move"),
            ("Ctrl+U", "Clear"),
            ("Esc", "Back"),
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

    fn encryption(&mut self, w: &Wizard) {
        self.heading(
            "Encrypt this disk",
            "Keeps your files private if the computer is lost or stolen.",
        );
        let first = self.title + 3 + self.padding();
        self.field(first, w.focus == 0, "Encryption");
        self.put(
            first,
            17,
            if w.encrypt { "On" } else { "Off" },
            if w.encrypt { self.accent } else { WHITE },
        );
        self.right(first, "[Space] Change", self.accent);
        if w.encrypt {
            for (i, field) in DISK_FIELDS.into_iter().enumerate() {
                let row = first + 2 + 2 * i as u16;
                let value = w.answer(field);
                self.field(row, w.focus == i + 1, field.label());
                if w.focus == i + 1 {
                    self.input(row, 17, value, w.cursor, true);
                } else {
                    self.put(row, 17, &"*".repeat(value.len()), TEXT);
                }
            }
            self.line(
                first + 6,
                "Without the passphrase or recovery key, your data is gone.",
                Color::Red,
            );
            if w.disk().can_discard() {
                self.line(
                    first + 7,
                    "Next, setup shows the recovery key. Have paper ready.",
                    TEXT,
                );
            } else {
                self.line(
                    first + 7,
                    "This disk keeps old files until something replaces them.",
                    Color::Red,
                );
            }
            self.line(
                first + 8,
                "No protection while suspended, or if /boot is changed.",
                TEXT,
            );
        } else {
            self.line(
                first + 2,
                "Recommended for laptops. You enter a passphrase at startup.",
                TEXT,
            );
            self.line(
                first + 3,
                "Adding encryption later means installing again.",
                TEXT,
            );
            self.line(
                first + 5,
                "It does not protect a computer that is only suspended, or",
                TEXT,
            );
            self.line(
                first + 6,
                "one whose startup files in /boot someone has changed.",
                TEXT,
            );
        }
        if w.warning.is_empty() && w.focus > 0 {
            self.line(
                self.height - 4,
                if w.us_keys {
                    "Type with US keys. At least 8 characters."
                } else {
                    "At least 8 characters. Several words work well."
                },
                TEXT,
            );
        }
        self.keys(&[
            ("Enter", if w.focus > 0 { "Next" } else { "Continue" }),
            if w.focus > 0 {
                ("Ctrl+U", "Clear")
            } else {
                ("Space", "On/Off")
            },
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn recovery(&mut self, w: &Wizard) {
        self.heading(
            "Write down your recovery key",
            "It opens this disk if you forget the passphrase.",
        );
        let first = self.title + 3 + self.padding();
        if let Some(recovery) = &w.recovery {
            self.secret = true;
            // Enough for the whole line, so that no copy stays behind.
            self.lines[usize::from(first)].reserve(256);
            self.put(first, 3, &recovery.key, self.accent);
        }
        self.line(
            first + 2,
            "Small letters and hyphens, exactly as shown.",
            WHITE,
        );
        self.line(
            first + 3,
            "Keep it on paper, away from this computer. This is the",
            TEXT,
        );
        self.line(
            first + 4,
            "only time you see it. Setup saves no copy.",
            TEXT,
        );
        if w.renewed {
            self.line(
                first + 6,
                "This is a new key. Cross out the one from before.",
                Color::Red,
            );
        }
        self.line(
            self.height - 4,
            "Next, setup hides it and asks you for a part of it.",
            TEXT,
        );
        self.keys(&[
            ("Enter", "I wrote it down"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn written(&mut self, w: &Wizard) {
        self.heading(
            "Check your recovery key",
            "Read it from your paper. The key is hidden now.",
        );
        let first = self.title + 3 + self.padding();
        if let Some(recovery) = &w.recovery {
            self.put(first, 3, &recovery.gap(), TEXT);
            self.line(
                first + 2,
                &format!(
                    "Type groups {} and {} with the hyphen between them.",
                    recovery.asked + 1,
                    recovery.asked + 2
                ),
                WHITE,
            );
        }
        self.field(first + 4, true, Field::Part.label());
        self.input(first + 4, 17, w.answer(Field::Part), w.cursor, false);
        if w.warning.is_empty() {
            self.line(
                self.height - 4,
                if w.us_keys {
                    "Type with US keys, here and at startup."
                } else {
                    "At startup, type the whole key instead of the passphrase."
                },
                TEXT,
            );
        }
        self.keys(&[
            ("Enter", "Check"),
            ("Ctrl+U", "Clear"),
            ("Esc", "Show key"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn account(&mut self, w: &Wizard) {
        self.heading(
            "Create your account",
            "Enter your login and password. Tab moves between fields.",
        );
        let focus = FIELDS[w.focus];
        let first = self.title + 3 + self.padding();
        let stride = if self.height - self.title >= 20 { 2 } else { 1 };
        for (i, field) in FIELDS.into_iter().enumerate() {
            let row = first + i as u16 * stride + if i >= 3 { 2 } else { 0 };
            if field == Field::Name {
                self.put(row - 1, 3, "Optional", self.accent);
                self.put(row - 1, 13, &"─".repeat((self.width - 13).into()), DIM);
            }
            self.field(row, field == focus, field.label());
            let value = w.answer(field);
            if field == focus {
                self.input(row, 17, value, w.cursor, field.hidden());
            } else if field.hidden() {
                self.put(row, 17, &"*".repeat(value.len()), TEXT);
            } else if field == Field::Name && w.value(field).is_empty() {
                self.put(row, 17, "Same as login", TEXT);
            } else {
                self.put(
                    row,
                    17,
                    w.value(field),
                    if value.is_empty() { TEXT } else { WHITE },
                );
            }
        }
        let hint = match focus {
            Field::Login => "Start with a lowercase letter. Use a-z, 0-9, - or _.",
            Field::Password if w.us_keys => "Type with US keys. Your password stays hidden.",
            Field::Password => "Your password stays hidden while you type.",
            Field::Repeat => "Type the password again.",
            Field::Name => "Leave blank to use your login as your display name.",
            Field::Host => "Leave blank for a5os. Use a-z, 0-9 or hyphens.",
            Field::Passphrase | Field::Confirm | Field::Part => "",
        };
        if w.warning.is_empty() {
            self.line(self.height - 4, hint, TEXT);
        }
        let action = if focus == Field::Repeat
            || (focus == Field::Host && !w.answer(Field::Repeat).is_empty())
        {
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

    fn license(&mut self, w: &Wizard) {
        self.heading(
            "NVIDIA driver license",
            "It applies to the graphics driver for this computer.",
        );
        let width = usize::from(self.width);
        let mut lines = Vec::new();
        for paragraph in w.license.as_deref().unwrap_or_default().lines() {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                // Keep to characters that every console font has.
                let word: String = word
                    .chars()
                    .map(|c| if c.is_ascii_graphic() { c } else { '?' })
                    .take(width)
                    .collect();
                if !line.is_empty() && line.len() + word.len() + 1 > width {
                    lines.push(std::mem::take(&mut line));
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(&word);
            }
            lines.push(line);
        }
        let first = self.title + 3;
        let room = usize::from(self.height - 3 - first);
        let start = w.scroll.min(lines.len().saturating_sub(room));
        for (i, line) in lines.iter().skip(start).take(room).enumerate() {
            self.line(first + i as u16, line, TEXT);
        }
        self.right(
            self.title,
            &format!("{} of {}", (start + room).min(lines.len()), lines.len()),
            TEXT,
        );
        self.keys(&[
            ("Up/Down", "Scroll"),
            ("PgUp/PgDn", "Faster"),
            ("Esc", "Back to Review"),
        ]);
    }

    // Nothing on this page may look like the page that erases a disk.
    fn review_shared(&mut self, w: &Wizard, space: &Space) {
        let row = self.title;
        self.line(row, "Review installation", WHITE);
        self.right(
            row,
            if w.encrypt {
                "Free space  /  Encrypted"
            } else {
                "Free space  /  Unencrypted"
            },
            Color::Green,
        );
        // The other system can be called A5OS as well.
        let other = match &space.starts {
            Some(name) => format!("As now, {name}"),
            None => "As now".into(),
        };
        let created = if w.encrypt { 2 } else { 1 };
        let mut groups: Vec<Vec<(&str, String, &str)>> = vec![
            vec![
                (
                    "Keeps",
                    match space.count() {
                        1 => format!("{}, 1 partition", space.systems()),
                        n => format!("{}, all {n} partitions", space.systems()),
                    },
                    "",
                ),
                (
                    "Creates",
                    format!(
                        "{created} partition{} in {} of free space",
                        if created == 1 { "" } else { "s" },
                        space.capacity()
                    ),
                    "",
                ),
                (
                    "Starts first",
                    if w.first {
                        "The new system".into()
                    } else {
                        other
                    },
                    "[6] Change",
                ),
            ],
            vec![("Login", w.value(Field::Login).into(), "")],
            REGIONS
                .into_iter()
                .enumerate()
                .map(|(i, kind)| {
                    (
                        kind.label(),
                        w.region.label(kind, &w.codes[i]).to_owned(),
                        "",
                    )
                })
                .chain([
                    (
                        "A5OS updates",
                        if w.updates {
                            "Stable, daily checks"
                        } else {
                            "Off"
                        }
                        .into(),
                        "[4] Change",
                    ),
                    (
                        "Encryption",
                        if w.encrypt {
                            "On, asks at startup"
                        } else {
                            "Off"
                        }
                        .into(),
                        "[5] Change",
                    ),
                ])
                .collect(),
        ];
        if w.license.is_some() {
            groups[1].insert(
                0,
                (
                    "NVIDIA driver",
                    "F10 accepts its license".into(),
                    "[7] Read",
                ),
            );
        }
        // Title row, disk, three groups and the closing lines.
        let room = usize::from(self.height - 5 - row - 1);
        if room > 2 + 9 + 2 + groups.len() {
            groups[1].extend([
                ("Your name", w.value(Field::Name).into(), ""),
                ("Computer", w.value(Field::Host).into(), ""),
            ]);
        }
        let mut used = 2 + groups.iter().map(Vec::len).sum::<usize>();
        if used > room + 1 {
            // Only with an extra line on the smallest screen.
            groups[1].retain(|(label, _, _)| *label != "Login");
            used -= 1;
        }
        // The smallest screens need the spare line above the key hints.
        let low = u16::from(room < used);
        let gaps = room.saturating_sub(used).min(groups.len() + 1);
        let mut line = row + 1 + u16::from(gaps > groups.len());
        self.disk(line, w.disk(), false);
        line += 2;
        for (i, group) in groups.iter().enumerate() {
            line += u16::from(i < gaps);
            for (label, value, action) in group {
                self.put(line, 3, label, TEXT);
                let free = usize::from(self.width) - 18 - action.len();
                let short: String = value.chars().take(free).collect();
                self.put(line, 17, &short, WHITE);
                self.right(line, action, self.accent);
                line += 1;
            }
        }
        self.line(
            self.height - 5 + low,
            "Nothing is erased. Existing files and systems stay.",
            Color::Green,
        );
        let action = if w.real {
            "Install A5OS in the free space".to_owned()
        } else {
            "Finish preview".to_owned()
        };
        self.tab(self.height - 4 + low, 0, " F10 ");
        self.put(self.height - 4 + low, 7, &action, WHITE);
        self.keys(&[
            ("1", "Disk"),
            ("2", "Region"),
            ("3", "Account"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn review(&mut self, w: &Wizard) {
        if let Some(space) = w.shared() {
            return self.review_shared(w, space);
        }
        let row = self.title;
        self.line(row, "Review installation", WHITE);
        self.right(
            row,
            if w.encrypt {
                "Whole disk  /  Encrypted"
            } else {
                "Whole disk  /  Unencrypted"
            },
            TEXT,
        );
        let space = self.height - row;
        let disk = row + if space >= 18 { 2 } else { 1 };
        self.disk(disk, w.disk(), false);
        let first = disk + if space >= 19 { 3 } else { 2 };
        for (i, field) in [Field::Login, Field::Name, Field::Host]
            .into_iter()
            .enumerate()
        {
            self.put(first + i as u16, 3, field.label(), TEXT);
            self.put(first + i as u16, 17, w.value(field), WHITE);
        }
        let region = first + if space >= 17 { 4 } else { 3 };
        for (i, kind) in REGIONS.into_iter().enumerate() {
            let line = region + i as u16;
            self.put(line, 3, kind.label(), TEXT);
            let code = &w.codes[i];
            self.choice_label(line, 17, w.region.label(kind, code), code, WHITE);
        }
        let updates = region + 3;
        self.put(updates, 3, "A5OS updates", TEXT);
        self.put(
            updates,
            17,
            if w.updates {
                "Stable, daily checks"
            } else {
                "Off"
            },
            WHITE,
        );
        self.right(updates, "[4] Change", self.accent);
        self.put(updates + 1, 3, "Encryption", TEXT);
        self.put(
            updates + 1,
            17,
            if w.encrypt {
                "On, asks at startup"
            } else {
                "Off"
            },
            WHITE,
        );
        self.right(updates + 1, "[5] Change", self.accent);
        if space >= 21 {
            self.line(
                self.height - 7,
                if w.real {
                    "After shutdown, remove the installer and turn on the PC."
                } else {
                    "Press 1, 2 or 3 to edit. Edits clear your password."
                },
                TEXT,
            );
        }
        let action = if w.real {
            self.line(
                self.height - 5,
                "All data on this disk will be lost. This is permanent.",
                Color::Red,
            );
            format!("Erase {} and install A5OS", w.disk().path)
        } else {
            self.line(
                self.height - 5,
                "Fictional disk. No files will be changed.",
                TEXT,
            );
            "Finish preview".to_owned()
        };
        if w.license.is_some() {
            self.line(
                self.height - 3,
                "Adds NVIDIA's driver. F10 accepts its license.",
                TEXT,
            );
            self.right(self.height - 3, "[7] Read", self.accent);
        }
        self.tab(self.height - 4, 0, " F10 ");
        self.put(self.height - 4, 7, &action, WHITE);
        self.keys(&[
            ("1", "Disk"),
            ("2", "Region"),
            ("3", "Account"),
            ("Esc", "Back"),
            ("Ctrl+C", "Cancel"),
        ]);
    }

    fn setup(&mut self, w: &Wizard, check: Option<(u64, u64)>) {
        if !self.fits() {
            self.line(0, "Resize to 60 x 18 to resume. Ctrl+C cancels.", WHITE);
            return;
        }
        let step = match w.page {
            Page::Disk | Page::Space | Page::Held | Page::Erase => 0,
            Page::Region | Page::Search(_) => 1,
            Page::Encrypt | Page::Recovery | Page::Written => 2,
            Page::Account => 3,
            Page::Review | Page::License => 4,
        };
        // Only next to the short mark does this have a row of its own.
        let short = !(6..8).contains(&self.title) && self.width < 66;
        let mode = match check {
            Some((bytes, total)) if total > 0 && bytes < total => {
                let label = if short { "" } else { "Checking media " };
                format!("{label}{}%", 100 * bytes / total)
            }
            Some(_) if short => "Checking".into(),
            Some(_) => "Checking media".into(),
            None if w.real && short => "Verified".into(),
            None if w.real => "Media verified".into(),
            None => "PREVIEW".into(),
        };
        self.header(&mode, Some(step));
        match w.page {
            Page::Disk => self.disks(w),
            Page::Space => {
                if let Some(space) = w.space() {
                    self.space(w, space);
                }
            }
            Page::Held => self.held(w),
            Page::Erase => self.erase(w),
            Page::Region => self.region(w),
            Page::Search(kind) => self.search(w, kind),
            Page::Encrypt => self.encryption(w),
            Page::Recovery => self.recovery(w),
            Page::Written => self.written(w),
            Page::Account => self.account(w),
            Page::Review => self.review(w),
            Page::License => self.license(w),
        }
        if !w.warning.is_empty() {
            self.line(self.height - 3, w.warning, Color::Red);
        }
    }

    // A percentage belongs to a measured operation, never to the install
    // as a whole. Some systems still need to rebuild their boot image.
    fn meter(&mut self, row: u16, phase: Phase, bytes: u64, total: u64) {
        let fraction = bytes as f64 / total as f64;
        let width = self.width - 6;
        let filled = (fraction * f64::from(width)) as u16;
        self.line(row, &"━".repeat(filled.into()), self.accent);
        self.put(row, filled, &"─".repeat((width - filled).into()), DIM);
        self.right(row, &format!("{}%", (100.0 * fraction) as u16), self.accent);
        if bytes == total {
            self.line(
                row + 1,
                if phase == Phase::Copy {
                    "Finishing the filesystem"
                } else {
                    "Checking image size"
                },
                TEXT,
            );
        } else {
            let gib = (1_u64 << 30) as f64;
            let verb = if phase == Phase::Verify {
                "checked"
            } else {
                "copied"
            };
            self.line(
                row + 1,
                &format!(
                    "{:.1} of {:.1} GiB {verb}",
                    bytes as f64 / gib,
                    total as f64 / gib
                ),
                TEXT,
            );
        }
    }

    fn progress(&mut self, phase: Phase, elapsed: Duration, checked: Option<(u64, u64)>) {
        let done = phase == Phase::Done;
        if !self.fits() {
            let message = if done {
                "Installation complete. Powering off."
            } else {
                "Installing A5OS. Keep power on."
            };
            self.line(0, message, WHITE);
            return;
        }
        self.header(if done { "FINISHED" } else { "INSTALLING" }, None);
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
            &format!("{:.1} s", elapsed.as_secs_f64()),
            self.accent,
        );

        for (i, (step, title)) in [
            (Phase::Verify, "Verify the desktop image"),
            (Phase::Partition, "Prepare the selected disk"),
            (Phase::Copy, "Copy the desktop"),
            (
                Phase::Configure,
                if crate::backend::installing_driver() {
                    "Install the NVIDIA driver"
                } else {
                    "Configure the system"
                },
            ),
            (Phase::Boot, "Install the signed bootloader"),
            (Phase::Account, "Create your account"),
            (Phase::Sync, "Save changes and unmount"),
        ]
        .into_iter()
        .enumerate()
        {
            let row = self.title + 2 + self.padding() + i as u16;
            if (step as usize) < phase as usize {
                self.put(row, 1, "✓", Color::Green);
                self.put(row, 5, title, WHITE);
            } else {
                let color = self.selected(row, step == phase);
                self.put(row, 5, title, color);
            }
        }
        let progress = match phase {
            Phase::Verify => checked,
            Phase::Copy => crate::image::progress(),
            _ => None,
        };
        let row = self.title + 10 + self.padding();
        if let Some((bytes, total)) = progress.filter(|&(_, total)| total != 0) {
            self.meter(row, phase, bytes, total);
        } else if phase == Phase::Copy
            && let Some(bytes) = crate::backend::target_usage()
        {
            self.right(
                row,
                &format!("{:.1} GiB in use", bytes as f64 / (1_u64 << 30) as f64),
                TEXT,
            );
        }
        self.line(
            self.height - 4,
            if done {
                "Powering off. Remove the installer after shutdown."
            } else {
                "Keep power on. Remove the installer after shutdown."
            },
            TEXT,
        );
    }
}

const UNKNOWN: &str = "Setup could not look at this disk.";

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().unwrap();
        if line.is_empty() {
            line.push_str(word);
        } else if line.chars().count() + 1 + word.chars().count() <= width {
            line.push(' ');
            line.push_str(word);
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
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
    persist(message(title, detail, hint)?)
}

/// The same page for a good ending, with lightning.
pub fn finished(title: &str, detail: &str, hint: &str) -> anyhow::Result<()> {
    celebrate(message(title, detail, hint)?)
}

fn accent() -> Color {
    if std::env::var("TERM").as_deref() == Ok("linux") {
        Color::Yellow
    } else {
        Color::AnsiValue(209)
    }
}

fn message(title: &str, detail: &str, hint: &str) -> io::Result<Frame> {
    let mut frame = Frame::new(terminal::size()?, accent());
    if frame.fits() {
        frame.header("", None);
        frame.line(frame.title, title, WHITE);
        let mut row = frame.title + 2;
        // Keep the summary and each cause on separate lines. Never let a
        // long diagnostic displace the recovery instruction.
        'details: for detail in detail.lines() {
            let mut line = String::new();
            for word in detail.split_whitespace() {
                if !line.is_empty() && line.len() + word.len() + 1 > usize::from(frame.width) {
                    frame.line(row, &line, TEXT);
                    line.clear();
                    row += 1;
                    if row == frame.height - 5 {
                        break 'details;
                    }
                }
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
            }
            frame.line(row, &line, TEXT);
            row += 1;
            if row == frame.height - 5 {
                break;
            }
        }
        frame.line(frame.height - 4, hint, frame.accent);
    } else {
        frame.line(0, title, WHITE);
    }
    Ok(frame)
}

/// Never leave this to a log that disappears with the installer.
pub fn old_data() -> anyhow::Result<()> {
    notice(
        "Old files may still be readable",
        "This disk could not discard what it held before. Your new files are encrypted. \
         Files from before this installation can stay readable for someone with the disk, \
         until something overwrites them.\n\nIf they were private, erase the whole disk with \
         the maker's tool and install again.",
        "Press Enter to continue.",
    )
}

/// Without this code the firmware's own screen cannot trust the driver.
pub fn enroll(code: &str) -> anyhow::Result<()> {
    notice(
        "Write down this code",
        &format!(
            "{} {}\n\nThe NVIDIA driver needs it once, because Secure Boot is on. \
             At the next start a blue screen appears. Choose Enroll MOK, Continue and Yes. \
             Type the code and choose Reboot.\n\nIf you miss the blue screen, A5OS starts \
             with a simpler driver and offers a new code.",
            &code[..4],
            &code[4..]
        ),
        "Press Enter when you have written it down.",
    )
}

/// Tell how to start the new system next to the other one.
pub fn shared(entry: Option<&str>, first: bool, current: Option<&str>) -> anyhow::Result<()> {
    let detail = match (entry, first) {
        (Some(name), true) => format!(
            "The new system starts when you turn on the PC. Its name is {name}. Your other \
             system is still there. Choose it in the PC's startup menu, often F12."
        ),
        (Some(name), false) => format!(
            "Your other system{} still starts first. To start the new one, open the PC's \
             startup menu, often F12, and choose {name}.",
            current.map_or(String::new(), |c| format!(", {c},"))
        ),
        (None, _) => "The PC refused a new startup entry. Nothing else changed. In the PC's \
                      startup menu, look for a file on this disk and choose \
                      EFI/debian/shimx64.efi."
            .to_owned(),
    };
    finished(
        "Installation complete",
        &detail,
        "Press Enter to power off. Then remove the installer.",
    )
}

pub fn complete(elapsed: Duration) -> anyhow::Result<()> {
    let mut frame = Frame::new(terminal::size()?, accent());
    frame.progress(Phase::Done, elapsed, None);
    celebrate(frame)
}

fn celebrate(mut frame: Frame) -> anyhow::Result<()> {
    if !finish::fits(&frame) {
        return persist(frame);
    }
    let bottom = MoveTo(0, frame.size.1.saturating_sub(2));
    let mut page = Frame::new(frame.size, frame.accent);
    std::mem::swap(&mut page.lines, &mut frame.lines);
    page.lines[..LOGO.len()].fill(Vec::new());
    persist(page)?;
    let mut out = io::stdout().lock();
    finish::play(&frame, &mut out)?;
    execute!(out, bottom)?;
    Ok(())
}

fn persist(frame: Frame) -> anyhow::Result<()> {
    let mut out = io::stdout().lock();
    queue!(out, Clear(ClearType::All))?;
    for line in &frame.lines {
        out.write_all(line)?;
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
            accent: accent(),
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
        self.out.flush()?;
        if frame.secret {
            let used = std::mem::replace(&mut self.out, BufWriter::new(io::stdout()));
            if let (_, Ok(mut buffer)) = used.into_parts() {
                buffer.zeroize();
            }
        }
        self.previous = Some(frame);
        Ok(())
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

    pub fn run(
        &mut self,
        wizard: &mut Wizard,
        mut verification: Option<&mut Verification>,
    ) -> anyhow::Result<Option<ConfirmedDisk>> {
        loop {
            let mut frame = Frame::new(terminal::size()?, self.accent);
            let check = match verification.as_deref_mut() {
                Some(v) => (!v
                    .ready(Duration::ZERO)
                    .context("Media check failed. No changes were made.")?)
                .then(|| v.progress()),
                None => None,
            };
            frame.setup(wizard, check);
            let ready = frame.fits();
            self.show(frame)?;
            // Wait indefinitely once verification ends. Until then, refresh
            // the header even when nobody is typing.
            if check.is_some() && !poll(Duration::from_millis(150))? {
                continue;
            }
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
                    KeyCode::Enter if wizard.real => {
                        wizard.disks = crate::backend::disks()?;
                        wizard.contents = wizard.disks.iter().map(inspect).collect();
                    }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Contents, Held};

    fn text(frame: &Frame) -> String {
        String::from_utf8(frame.lines.concat()).unwrap()
    }

    #[test]
    fn selected_disk_and_destructive_action_stay_visible_at_layout_breakpoints() {
        let mut wizard = Wizard::new(true, vec![Disk::demo(); 12]);
        wizard.selected = 9;
        wizard.disks[9].path = "/dev/nvme10n12".into();
        wizard.contents = vec![Contents::Empty; 12];
        for cols in [60, 80, 106, 240] {
            for rows in 18..=40 {
                for page in [Page::Disk, Page::Review] {
                    wizard.page = page;
                    let mut frame = Frame::new((cols, rows), Color::Yellow);
                    frame.setup(&wizard, Some((3, 4)));
                    let visible = text(&frame);
                    for needle in ["75%", "/dev/nvme10n12", "512.0 GiB", "DEMO0001"] {
                        assert!(visible.contains(needle), "{cols}x{rows} {page:?} {needle}");
                    }
                    if page == Page::Review {
                        assert!(visible.contains("All data on this disk will be lost"));
                        assert!(visible.contains("Erase /dev/nvme10n12 and install A5OS"));
                        assert!(visible.contains("F10"));
                        assert!(visible.contains("Stable, daily checks"));
                        assert!(visible.contains("[4] Change"));
                        assert!(visible.contains("[5] Change"));
                    } else {
                        assert!(visible.contains("Disk 10 of 12"));
                        assert!(!visible.contains("F10"));
                    }
                }
            }
        }
    }

    #[test]
    fn a_disk_in_use_says_everything_at_every_size() {
        let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let long = Held {
            found: "It holds Debian or A5OS, Fedora, Ubuntu, Windows and has 12 partitions.".into(),
            reason: "The free space is split into 3 parts. The largest has 40.0 GiB and A5OS needs 64 GiB in one piece.".into(),
            advice: "Make room in your other system first, or choose another disk.".into(),
        };
        for held in [Held::demo(), long] {
            let mut wizard = Wizard::new(true, vec![Disk::demo()]);
            wizard.contents = vec![Contents::Held(held.clone())];
            for cols in [60, 64, 80, 106] {
                for lines in 18..=40 {
                    let place = format!("{cols}x{lines}");
                    for keep in [true, false] {
                        wizard.keep = keep;
                        wizard.page = Page::Held;
                        let mut frame = Frame::new((cols, lines), Color::Yellow);
                        frame.setup(&wizard, None);
                        let visible = words(&rows(&frame).join(" "));
                        for needle in [&held.found, &held.reason, &held.advice] {
                            assert!(
                                visible.contains(needle.as_str()),
                                "{place} {needle} {visible}"
                            );
                        }
                        assert_eq!(keep, visible.contains("> Keep everything and go back"));
                        assert_eq!(!keep, visible.contains("> Erase this disk"), "{place}");
                        assert!(!visible.contains("F10"));
                    }
                    wizard.page = Page::Erase;
                    wizard.word = "ERAS".into();
                    wizard.cursor = 4;
                    let mut frame = Frame::new((cols, lines), Color::Yellow);
                    frame.setup(&wizard, None);
                    let visible = words(&rows(&frame).join(" "));
                    for needle in [
                        held.found.as_str(),
                        "Nothing can be recovered afterwards.",
                        "type the word ERASE",
                        "Word ERAS",
                        "US keys",
                    ] {
                        assert!(visible.contains(needle), "{place} {needle} {visible}");
                    }
                    wizard.page = Page::Disk;
                    let mut frame = Frame::new((cols, lines), Color::Yellow);
                    frame.setup(&wizard, None);
                    let visible = words(&rows(&frame).join(" "));
                    assert!(visible.contains("see why A5OS cannot"), "{place}");
                    assert!(!visible.contains("no partitions or files"), "{place}");
                }
            }
        }
    }

    // The rendered rows of one frame, without cursor or color sequences.
    pub(super) fn rows(frame: &Frame) -> Vec<String> {
        frame
            .lines
            .iter()
            .map(|line| {
                let mut cells = vec![' '; usize::from(frame.width)];
                let mut col = 0;
                let mut chars = std::str::from_utf8(line).unwrap().chars();
                while let Some(c) = chars.next() {
                    if c == '\x1b' {
                        assert_eq!(chars.next(), Some('['));
                        let mut args = String::new();
                        let end = chars.find(|c| {
                            let last = c.is_ascii_alphabetic();
                            if !last {
                                args.push(*c);
                            }
                            last
                        });
                        if end == Some('H') {
                            let x: usize = args.split(';').nth(1).unwrap().parse().unwrap();
                            col = x - 1 - usize::from(frame.left);
                        }
                    } else {
                        assert_eq!(cells[col], ' ', "overlap in {line:?}");
                        cells[col] = c;
                        col += 1;
                    }
                }
                cells.into_iter().collect()
            })
            .collect()
    }

    #[test]
    fn keeping_and_erasing_read_differently_at_every_size() {
        let mut wizard = Wizard::new(true, vec![Disk::demo()]);
        wizard.contents = vec![Contents::Room(Box::new(Space::demo()))];
        for cols in [60, 64, 80, 106] {
            for lines in 18..=40 {
                for (beside, encrypt) in
                    [(true, false), (true, true), (false, false), (false, true)]
                {
                    wizard.beside = beside;
                    wizard.encrypt = encrypt;
                    let mut show = |page| {
                        wizard.page = page;
                        let mut frame = Frame::new((cols, lines), Color::Yellow);
                        frame.setup(&wizard, None);
                        rows(&frame).join("\n")
                    };
                    let place = format!("{cols}x{lines} beside={beside}");
                    let choice = show(Page::Space);
                    for needle in [
                        "Erases nothing. Keeps Example Linux and all partitions.",
                        "Deletes Example Linux and all other files.",
                        "/dev/vda",
                    ] {
                        assert!(choice.contains(needle), "{place} {needle}");
                    }
                    assert_eq!(beside, choice.contains("> Use free space"), "{place}");
                    assert_eq!(!beside, choice.contains("> Erase disk"), "{place}");
                    assert_eq!(beside, choice.contains("Stays"), "{place}");
                    let review = show(Page::Review);
                    for needle in [
                        "Free space  /",
                        "Nothing is erased. Existing files and systems stay.",
                        "Install A5OS in the free space",
                        "Example Linux, all 2 partitions",
                        "of free space",
                        "Starts first",
                        "[6] Change",
                    ] {
                        assert_eq!(beside, review.contains(needle), "{place} {needle}");
                    }
                    for needle in ["Whole disk", "Erase /dev/vda", "will be lost"] {
                        assert_eq!(!beside, review.contains(needle), "{place} {needle}");
                    }
                    for needle in ["/dev/vda", "DEMO0001", "F10", "[4] Change", "[5] Change"] {
                        assert!(review.contains(needle), "{place} {needle}");
                    }
                    assert!(!review.contains("[7] Read"));
                    wizard.license = Some("Terms ".repeat(400));
                    wizard.page = Page::Review;
                    let mut frame = Frame::new((cols, lines), Color::Yellow);
                    frame.setup(&wizard, None);
                    let review = rows(&frame).join("\n");
                    for needle in ["NVIDIA", "F10 accepts its license", "[7] Read", "F10"] {
                        assert!(review.contains(needle), "{place} {needle}");
                    }
                    wizard.page = Page::License;
                    wizard.scroll = usize::MAX;
                    let mut frame = Frame::new((cols, lines), Color::Yellow);
                    frame.setup(&wizard, None);
                    assert!(rows(&frame).join("\n").contains("Terms"), "{place}");
                    wizard.license = None;
                }
            }
        }
    }

    #[test]
    fn encryption_choice_and_warning_fit_every_layout_without_overlap() {
        let mut wizard = Wizard::new(true, vec![Disk::demo()]);
        for cols in [60, 64, 68, 80, 106] {
            for lines in 18..=40 {
                for encrypt in [false, true] {
                    for (page, check) in [
                        (Page::Encrypt, None),
                        (Page::Encrypt, Some((3, 4))),
                        (Page::Review, None),
                        (Page::Region, Some((4, 4))),
                        (Page::Account, None),
                    ] {
                        wizard.page = page;
                        wizard.encrypt = encrypt;
                        wizard.focus = usize::from(encrypt);
                        let mut frame = Frame::new((cols, lines), Color::Yellow);
                        frame.setup(&wizard, check);
                        let visible = rows(&frame).join("\n");
                        assert!(visible.contains(" Encrypt "), "{cols}x{lines}");
                        if page == Page::Encrypt {
                            assert!(visible.contains(if encrypt {
                                "Without the passphrase or recovery key, your data is gone."
                            } else {
                                "Recommended for laptops."
                            }));
                            assert_eq!(encrypt, visible.contains("At least 8 characters"));
                            assert!(visible.contains("suspended") && visible.contains("/boot"));
                        }
                        if page == Page::Review {
                            assert!(visible.contains(if encrypt {
                                "Whole disk  /  Encrypted"
                            } else {
                                "Whole disk  /  Unencrypted"
                            }));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_recovery_key_is_complete_on_one_page_and_hidden_on_the_next() {
        let mut wizard = Wizard::new(true, vec![Disk::demo()]);
        wizard.encrypt = true;
        wizard.recovery = crate::keys::Recovery::new();
        let key = wizard.recovery.as_ref().unwrap().key.clone();
        let part = wizard.recovery.as_ref().unwrap().part().to_owned();
        for cols in [60, 64, 68, 80, 106] {
            for lines in 18..=32 {
                for (renewed, us_keys) in [(false, false), (true, true)] {
                    wizard.renewed = renewed;
                    wizard.us_keys = us_keys;
                    let mut show = |page, warning| {
                        wizard.page = page;
                        wizard.warning = warning;
                        let mut frame = Frame::new((cols, lines), Color::Yellow);
                        frame.setup(&wizard, Some((3, 4)));
                        (rows(&frame).join("\n"), frame.secret)
                    };
                    let place = format!("{cols}x{lines}");
                    let (shown, secret) = show(Page::Recovery, "");
                    assert!(secret && shown.contains(key.as_str()), "{place}");
                    for needle in [
                        "Small letters and hyphens, exactly as shown.",
                        "only time you see it. Setup saves no copy.",
                        "asks you for a part of it.",
                        "Enter I wrote it down",
                    ] {
                        assert!(shown.contains(needle), "{place} {needle}");
                    }
                    assert_eq!(renewed, shown.contains("Cross out the one from before."));
                    let (check, secret) = show(Page::Written, "");
                    assert!(!secret && !check.contains(&part), "{place}");
                    assert!(check.contains("****-") && check.contains("____-____"));
                    assert!(check.contains("with the hyphen between them."));
                    assert_eq!(us_keys, check.contains("Type with US keys"));
                    let (wrong, _) = show(Page::Written, "Wrong");
                    assert!(wrong.contains("Wrong") && wrong.contains("Esc Show key"));
                }
            }
        }
    }

    #[test]
    fn bytes_drive_the_current_phase_only() {
        for size in [(60, 18), (80, 24), (160, 50)] {
            let mut frame = Frame::new(size, Color::Yellow);
            let gib = 1 << 30;
            frame.progress(Phase::Verify, Duration::from_secs(2), Some((gib, 4 * gib)));
            assert!(text(&frame).contains("25%"));
            assert!(text(&frame).contains("1.0 of 4.0 GiB checked"));
            let mut frame = Frame::new(size, Color::Yellow);
            frame.meter(frame.title + 10, Phase::Copy, 3 * gib, 4 * gib);
            assert!(text(&frame).contains("75%"));
            assert!(text(&frame).contains("3.0 of 4.0 GiB copied"));
            let mut frame = Frame::new(size, Color::Yellow);
            frame.progress(Phase::Sync, Duration::from_secs(6), None);
            assert!(!text(&frame).contains('%'));
            assert!(text(&frame).contains("Save changes and unmount"));
        }
    }
}
