use crate::{
    backend::{Disk, Profile},
    region::{Kind, Region},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Disk,
    Region,
    Search(Kind),
    Account,
    Review,
}

pub const REGIONS: [Kind; 3] = [Kind::Language, Kind::Keyboard, Kind::Zone];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Login,
    Password,
    Repeat,
    Name,
    Host,
}

use Field::*;

pub const FIELDS: [Field; 5] = [Login, Password, Repeat, Name, Host];

impl Field {
    pub fn hidden(self) -> bool {
        matches!(self, Password | Repeat)
    }

    pub fn label(self) -> &'static str {
        match self {
            Login => "Login",
            Password => "Password",
            Repeat => "Repeat",
            Name => "Your name",
            Host => "Computer",
        }
    }
}

// Only a deliberate key on Review can hand the selected device to the engine.
pub struct ConfirmedDisk(Disk);

impl ConfirmedDisk {
    pub fn disk(&self) -> &Disk {
        &self.0
    }
}

pub enum Action {
    Stay,
    Cancel,
    Confirm(ConfirmedDisk),
}

pub struct Wizard {
    pub real: bool,
    pub disks: Vec<Disk>,
    pub selected: usize,
    pub page: Page,
    pub region: Region,
    pub codes: [String; 3],
    pub focus: usize,
    pub query: String,
    pub result: usize,
    answers: [Zeroizing<String>; 5],
    pub cursor: usize,
    pub warning: &'static str,
}

impl Wizard {
    pub fn new(real: bool, disks: Vec<Disk>) -> Self {
        Self {
            real,
            disks,
            selected: 0,
            page: Page::Disk,
            region: Region::load(),
            codes: REGIONS.map(|kind| kind.default_code().to_owned()),
            focus: 0,
            query: String::new(),
            result: 0,
            answers: std::array::from_fn(|_| Zeroizing::new(String::with_capacity(128))),
            cursor: 0,
            warning: "",
        }
    }

    pub fn disk(&self) -> &Disk {
        &self.disks[self.selected]
    }

    pub fn answer(&self, field: Field) -> &str {
        &self.answers[field as usize]
    }

    pub fn value(&self, field: Field) -> &str {
        match field {
            Name if self.answer(Name).is_empty() => self.answer(Login),
            Host if self.answer(Host).is_empty() => "a5os",
            _ => self.answer(field),
        }
    }

    pub fn take_password(&mut self) -> Zeroizing<String> {
        std::mem::take(&mut self.answers[Password as usize])
    }

    pub fn profile(&self) -> Profile {
        Profile {
            locale: format!("{}.UTF-8", self.codes[0]),
            layout: self.codes[1].clone(),
            zone: self.codes[2].clone(),
            login: self.answer(Login).into(),
            name: self.value(Name).into(),
            host: self.value(Host).into(),
        }
    }

    fn clear_secrets(&mut self) {
        for field in [Password, Repeat] {
            self.answers[field as usize].zeroize();
        }
    }

    fn account_field(&mut self, field: Field) {
        self.page = Page::Account;
        self.focus = field as usize;
        self.cursor = self.answer(field).len();
    }

    fn region(&mut self) {
        self.page = Page::Region;
        self.focus = REGIONS.len(); // Continue with the displayed settings.
    }

    fn back(&mut self) -> Action {
        self.clear_secrets();
        match self.page {
            Page::Disk => return Action::Cancel,
            Page::Region => self.page = Page::Disk,
            Page::Search(_) => self.page = Page::Region,
            Page::Account => self.region(),
            Page::Review => self.account_field(Password),
        }
        Action::Stay
    }

    fn open_search(&mut self, typed: bool) {
        if self.focus == REGIONS.len() {
            self.focus = 0;
        }
        let kind = REGIONS[self.focus];
        self.query.clear();
        self.cursor = 0;
        self.page = Page::Search(kind);
        self.result = if typed {
            0
        } else {
            self.region
                .search(kind, "")
                .iter()
                .position(|c| c.code == self.codes[self.focus])
                .unwrap_or(0)
        };
    }

    fn check(&self, field: Field) -> Option<&'static str> {
        let value = self.value(field);
        let simple = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
        let valid_start = value.as_bytes().first().is_some_and(u8::is_ascii_lowercase);
        match field {
            Login
                if !valid_start
                    || value.len() > 32
                    || !value.bytes().all(|b| simple(b) || b == b'_') =>
            {
                Some("Use 1-32 characters, starting with a lowercase letter.")
            }
            Login
                if matches!(value, "root" | "ubuntu" | "nobody" | "admin" | "gdm")
                    || std::fs::read_to_string("/etc/passwd").is_ok_and(|passwd| {
                        passwd.lines().any(|s| s.split(':').next() == Some(value))
                    }) =>
            {
                Some("That login is in use. Choose another.")
            }
            Name if value.trim().is_empty() || value.len() > 40 || value.contains([':', ',']) => {
                Some("Use 1-40 characters without commas or colons.")
            }
            Host if !valid_start
                || value.len() > 32
                || value.ends_with('-')
                || !value.bytes().all(simple) =>
            {
                Some("Use 1-32 characters. Do not end with a hyphen.")
            }
            Password if value.trim().is_empty() => {
                Some("Enter a password. Spaces alone won't work.")
            }
            Repeat if value != self.answer(Password) => {
                Some("Passwords did not match. Please try again.")
            }
            _ => None,
        }
    }

    fn advance_account(&mut self) {
        let current = FIELDS[self.focus];
        // Tab and arrow keys can bypass any field. Validate the entire form
        // before review, including the two optional overrides.
        let review = current == Repeat || (current == Host && !self.answer(Repeat).is_empty());
        let fields = if review {
            &FIELDS[..]
        } else {
            std::slice::from_ref(&current)
        };
        for &field in fields {
            if let Some(message) = self.check(field) {
                if field == Repeat {
                    self.clear_secrets();
                    self.account_field(Password);
                } else {
                    self.account_field(field);
                }
                self.warning = message;
                return;
            }
        }
        if review {
            self.answers[Repeat as usize].zeroize();
            self.page = Page::Review;
            self.cursor = 0;
        } else {
            let next = match current {
                Login => Password,
                Password => Repeat,
                Name => Host,
                Host if self.answer(Login).is_empty() => Login,
                Host if !self.answer(Password).is_empty() => Repeat,
                Host => Password,
                Repeat => unreachable!(),
            };
            self.account_field(next);
        }
    }

    fn enter(&mut self) -> Action {
        match self.page {
            Page::Disk => self.region(),
            Page::Region if self.focus < REGIONS.len() => self.open_search(false),
            Page::Region => {
                for (i, kind) in REGIONS.into_iter().enumerate() {
                    if self.region.lookup(kind, &self.codes[i]).is_none() {
                        self.focus = i;
                        self.warning = "Unavailable on this media. Choose another setting.";
                        return Action::Stay;
                    }
                }
                self.account_field(Login);
            }
            Page::Search(kind) => {
                if let Some(choice) = self.region.search(kind, &self.query).get(self.result) {
                    self.codes[self.focus].clone_from(&choice.code);
                    self.page = Page::Region;
                    self.focus += 1;
                } else {
                    self.warning = "No matches. Clear the search with Ctrl+U.";
                }
            }
            Page::Account => self.advance_account(),
            Page::Review => {} // A repeated Enter must never authorize a write.
        }
        Action::Stay
    }

    fn navigate(&mut self, delta: isize) {
        let index =
            |pos: usize, len: usize| pos.saturating_add_signed(delta).min(len.saturating_sub(1));
        let cycle = |len: usize| (self.focus as isize + delta).rem_euclid(len as isize) as usize;
        match self.page {
            Page::Disk => self.selected = index(self.selected, self.disks.len()),
            Page::Region => self.focus = cycle(REGIONS.len() + 1),
            Page::Search(kind) => {
                self.result = index(self.result, self.region.search(kind, &self.query).len())
            }
            Page::Account => self.account_field(FIELDS[cycle(FIELDS.len())]),
            Page::Review => {}
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        self.warning = "";
        match key.code {
            KeyCode::F(10) if self.page == Page::Review && key.modifiers.is_empty() => {
                return Action::Confirm(ConfirmedDisk(self.disk().clone()));
            }
            KeyCode::Esc => return self.back(),
            KeyCode::Enter => return self.enter(),
            KeyCode::Up | KeyCode::BackTab => self.navigate(-1),
            KeyCode::Down | KeyCode::Tab => self.navigate(1),
            KeyCode::PageUp => self.navigate(-5),
            KeyCode::PageDown => self.navigate(5),
            _ => {
                if self.page == Page::Region && matches!(key.code, KeyCode::Char(_)) && !control {
                    self.open_search(true);
                }
                self.edit(key.code, control);
            }
        }
        Action::Stay
    }

    fn edit(&mut self, key: KeyCode, control: bool) {
        let (value, hidden): (&mut String, bool) = match self.page {
            Page::Search(_) => (&mut self.query, false),
            Page::Account => (&mut self.answers[self.focus], FIELDS[self.focus].hidden()),
            _ => return,
        };
        let cursor = &mut self.cursor;
        match key {
            KeyCode::Left if !hidden => *cursor = cursor.saturating_sub(1),
            KeyCode::Right if !hidden => *cursor = (*cursor + 1).min(value.len()),
            KeyCode::Home if !hidden => *cursor = 0,
            KeyCode::End if !hidden => *cursor = value.len(),
            KeyCode::Char('u') if control => {
                value.zeroize();
                *cursor = 0;
            }
            KeyCode::Backspace if *cursor > 0 => {
                *cursor -= 1;
                value.remove(*cursor);
            }
            KeyCode::Delete if *cursor < value.len() => {
                value.remove(*cursor);
            }
            KeyCode::Char(c) if !control => {
                if !c.is_ascii_graphic() && c != ' ' {
                    self.warning = "Use printable ASCII characters.";
                } else if value.len() >= 128 {
                    self.warning = "Limit reached. Delete a character to continue.";
                } else {
                    value.insert(*cursor, c);
                    *cursor += 1;
                }
            }
            _ => return,
        }
        if matches!(self.page, Page::Search(_))
            && !matches!(
                key,
                KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End
            )
        {
            self.result = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(wizard: &mut Wizard, key: KeyCode) -> Action {
        wizard.key(KeyEvent::new(key, KeyModifiers::NONE))
    }

    fn type_text(wizard: &mut Wizard, text: &str) {
        for c in text.chars() {
            press(wizard, KeyCode::Char(c));
        }
    }

    #[test]
    fn confirmation_is_bound_to_the_reviewed_disk_and_back_clears_passwords() {
        let mut second = Disk::demo();
        second.path = "/dev/vdb".into();
        let mut w = Wizard::new(false, vec![Disk::demo(), second]);
        for answer in ["", "", "a5fixture", "short", "short"] {
            type_text(&mut w, answer);
            press(&mut w, KeyCode::Enter);
        }
        assert_eq!(w.page, Page::Review);
        assert!(matches!(press(&mut w, KeyCode::Enter), Action::Stay));
        let Action::Confirm(confirmed) = press(&mut w, KeyCode::F(10)) else {
            panic!("F10 on review must confirm the selected disk");
        };
        press(&mut w, KeyCode::Esc);
        assert!(w.answer(Password).is_empty() && w.answer(Repeat).is_empty());
        assert_eq!(w.answer(Login), "a5fixture");
        press(&mut w, KeyCode::Esc);
        press(&mut w, KeyCode::Esc);
        press(&mut w, KeyCode::Down);
        assert_eq!(w.disk().path, "/dev/vdb");
        assert_eq!(confirmed.disk().path, "/dev/vda");
        assert!(matches!(press(&mut w, KeyCode::F(10)), Action::Stay));
    }

    #[test]
    fn tab_cannot_skip_account_validation() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        w.account_field(Repeat);
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Account);
        assert_eq!(w.focus, Login as usize);
        for (field, invalid) in [
            (Login, "root"),
            (Login, "a:b"),
            (Name, "a:b"),
            (Host, "-name"),
            (Host, "name-"),
            (Password, "   "),
        ] {
            w.answers[field as usize].clear();
            w.answers[field as usize].push_str(invalid);
            assert!(w.check(field).is_some());
        }
    }

    #[test]
    fn editing_at_the_limit_keeps_the_cursor_and_clears_feedback() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        w.account_field(Login);
        type_text(&mut w, &"a".repeat(129));
        assert!(!w.warning.is_empty());
        press(&mut w, KeyCode::Home);
        press(&mut w, KeyCode::Delete);
        type_text(&mut w, "b");
        assert!(w.warning.is_empty());
        assert!(w.answer(Login).starts_with('b'));
        press(&mut w, KeyCode::End);
        press(&mut w, KeyCode::Right);
        assert_eq!(w.cursor, 128);
        press(&mut w, KeyCode::Backspace);
        assert_eq!(w.cursor, 127);
    }
}
