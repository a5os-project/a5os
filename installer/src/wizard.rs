use crate::{
    backend::{Contents, Disk, Held, Place, Profile, Space},
    keys::{Keys, Recovery, guessable},
    region::{Kind, Region},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Disk,
    // Only for a disk with room beside its other systems.
    Space,
    // Only for a disk that is in use and has no room.
    Held,
    // The only way to erase a disk that is not empty.
    Erase,
    Region,
    Search(Kind),
    Encrypt,
    // The recovery key, and then a part of it from the paper.
    Recovery,
    Written,
    Account,
    Review,
    License,
}

pub const ERASE: &str = "ERASE";

pub const REGIONS: [Kind; 3] = [Kind::Language, Kind::Keyboard, Kind::Zone];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Login,
    Password,
    Repeat,
    Name,
    Host,
    Passphrase,
    Confirm,
    Part,
}

use Field::*;

pub const FIELDS: [Field; 5] = [Login, Password, Repeat, Name, Host];
// The Encryption page starts on its switch. The two entries follow it.
pub const DISK_FIELDS: [Field; 2] = [Passphrase, Confirm];
pub const MIN_PASSPHRASE: usize = 8;
const NAMED_AFTER: &str = "The disk passphrase is too close to this. Press Esc.";

impl Field {
    pub fn hidden(self) -> bool {
        matches!(self, Password | Repeat | Passphrase | Confirm)
    }

    pub fn label(self) -> &'static str {
        match self {
            Login => "Login",
            Password => "Password",
            Repeat => "Repeat",
            Name => "Your name",
            Host => "Computer",
            Passphrase => "Passphrase",
            Confirm => "Repeat",
            Part => "From paper",
        }
    }
}

// Only a deliberate key on Review can hand the selected device to the engine.
pub struct ConfirmedDisk(Disk, Place);

impl ConfirmedDisk {
    pub fn disk(&self) -> &Disk {
        &self.0
    }

    pub fn place(&self) -> &Place {
        &self.1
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
    // One result per disk, from before anyone decided about it.
    pub contents: Vec<Contents>,
    // The highlighted choice on a disk without room. Never erasing at first.
    pub keep: bool,
    // What was typed on the Erase page. Only the full word sets erase.
    pub word: String,
    erase: bool,
    pub beside: bool,
    // Start A5OS without a choice instead of the system that does so now.
    pub first: bool,
    pub updates: bool,
    // Text to accept with F10 when this computer gets NVIDIA's driver.
    pub license: Option<String>,
    pub scroll: usize,
    pub encrypt: bool,
    // Load a layout on the installer's own console and return the characters
    // it can only type through a dead key. None means the keys still follow
    // the US layout.
    pub keymap: fn(&str) -> Option<String>,
    pub us_keys: bool,
    dead: String,
    pub page: Page,
    pub region: Region,
    pub codes: [String; 3],
    pub focus: usize,
    pub query: String,
    pub result: usize,
    answers: [Zeroizing<String>; 8],
    // From the Encryption page until the installation, never on a disk.
    pub recovery: Option<Recovery>,
    // Another key was on the screen before. Its paper opens nothing.
    pub renewed: bool,
    pub cursor: usize,
    pub warning: &'static str,
    // Why a hidden field gave up. Only Ctrl+U or Esc end this.
    refused: &'static str,
}

impl Wizard {
    pub fn new(real: bool, disks: Vec<Disk>) -> Self {
        Self {
            real,
            selected: 0,
            // The preview has a fictional disk. Real ones have to be looked at.
            contents: if real {
                Vec::new()
            } else {
                vec![Contents::Empty; disks.len()]
            },
            disks,
            keep: true,
            word: String::new(),
            erase: false,
            beside: false,
            first: false,
            updates: true,
            license: None,
            scroll: 0,
            encrypt: false,
            keymap: |_| Some(String::new()),
            us_keys: false,
            dead: String::new(),
            page: Page::Disk,
            region: Region::load(),
            codes: REGIONS.map(|kind| kind.default_code().to_owned()),
            focus: 0,
            query: String::new(),
            result: 0,
            answers: std::array::from_fn(|_| Zeroizing::new(String::with_capacity(128))),
            recovery: None,
            renewed: false,
            cursor: 0,
            warning: "",
            refused: "",
        }
    }

    pub fn disk(&self) -> &Disk {
        &self.disks[self.selected]
    }

    /// Room beside other systems on the selected disk.
    pub fn space(&self) -> Option<&Space> {
        match self.contents.get(self.selected)? {
            Contents::Room(space) => Some(space),
            _ => None,
        }
    }

    /// Why the selected disk can only be erased, if it holds anything.
    pub fn held(&self) -> Option<&Held> {
        match self.contents.get(self.selected)? {
            Contents::Held(held) => Some(held),
            _ => None,
        }
    }

    /// Only a disk that setup has looked at can count as empty.
    pub fn empty(&self) -> bool {
        self.contents.get(self.selected) == Some(&Contents::Empty)
    }

    // Every way back to the disks takes the word back as well.
    fn undecided(&mut self) {
        self.beside = self.space().is_some();
        self.keep = true;
        self.word.clear();
        self.erase = false;
    }

    fn disk_choice(&mut self) {
        self.undecided();
        self.page = if self.empty() {
            Page::Disk
        } else if self.space().is_some() {
            Page::Space
        } else {
            Page::Held
        };
    }

    /// The space to use, or None when the whole disk will be erased.
    pub fn shared(&self) -> Option<&Space> {
        self.space().filter(|_| self.beside)
    }

    fn place(&self) -> Place {
        match self.shared() {
            Some(space) => Place::Beside {
                space: Box::new(space.clone()),
                first: self.first,
            },
            None => Place::WholeDisk {
                empty: self.empty(),
            },
        }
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

    /// Both keys of an encrypted disk. The backend refuses an incomplete pair.
    pub fn take_keys(&mut self) -> Option<Keys> {
        self.encrypt.then(|| Keys {
            passphrase: std::mem::take(&mut self.answers[Passphrase as usize]),
            recovery: self.recovery.take().map(|r| r.key).unwrap_or_default(),
        })
    }

    pub fn profile(&self) -> Profile {
        Profile {
            locale: format!("{}.UTF-8", self.codes[0]),
            layout: self.codes[1].clone(),
            us_keys: self.us_keys,
            zone: self.codes[2].clone(),
            login: self.answer(Login).into(),
            name: self.value(Name).into(),
            host: self.value(Host).into(),
            updates: self.updates,
        }
    }

    fn clear_secrets(&mut self) {
        for field in [Password, Repeat] {
            self.answers[field as usize].zeroize();
        }
    }

    // Going back past the account also returns to the disk choices. Only
    // the Encryption page leads forward again, so it always asks afresh.
    fn clear_all_secrets(&mut self) {
        self.clear_secrets();
        self.clear_keys();
    }

    fn clear_keys(&mut self) {
        for field in [Passphrase, Confirm, Part] {
            self.answers[field as usize].zeroize();
        }
        self.renewed |= self.recovery.take().is_some();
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

    fn encryption(&mut self, focus: usize) {
        self.page = Page::Encrypt;
        self.focus = focus;
        self.cursor = match focus {
            0 => 0,
            _ => self.answer(DISK_FIELDS[focus - 1]).len(),
        };
    }

    fn set_encrypt(&mut self, on: bool) {
        self.encrypt = on;
        self.clear_keys();
    }

    fn show_recovery(&mut self) {
        self.recovery = Recovery::new();
        if self.recovery.is_some() {
            self.page = Page::Recovery;
            self.cursor = 0;
        } else {
            self.clear_all_secrets();
            self.encryption(0);
            self.warning = "No random numbers for a recovery key. Restart setup.";
        }
    }

    // Reading the key back proves that it is on paper and can be typed.
    fn check_part(&mut self) {
        let Some(recovery) = &mut self.recovery else {
            return self.encryption(0);
        };
        let (typed, part) = (self.answers[Part as usize].as_str(), recovery.part());
        if typed == part {
            recovery.noted = true;
            self.answers[Part as usize].zeroize();
            return self.account_field(Login);
        }
        self.warning = if typed.is_empty() {
            "Type the two missing groups, or press Esc to see the key."
        } else if typed.eq_ignore_ascii_case(part) {
            "Use small letters, here and at startup."
        } else if typed.replace([' ', '-'], "") == part.replace('-', "") {
            "Type the hyphen as well, here and at startup."
        } else {
            "That does not match. Check your paper or press Esc."
        };
    }

    // Everything typed after this must match the keys at the first login.
    // Layouts without Latin letters keep US keys, here and on the target.
    fn use_keyboard(&mut self) {
        let layout = self.codes[1].as_str();
        let loaded = (self.keymap)(layout);
        self.us_keys = loaded.is_none() && layout != "us";
        self.dead = loaded.unwrap_or_default();
    }

    fn back(&mut self) -> Action {
        // Reading the license changes nothing.
        if self.page == Page::License {
            self.page = Page::Review;
            return Action::Stay;
        }
        // Another look at the same key.
        if self.page == Page::Written {
            self.answers[Part as usize].zeroize();
            self.page = Page::Recovery;
            return Action::Stay;
        }
        if self.page == Page::Review {
            self.clear_secrets();
        } else {
            self.clear_all_secrets();
        }
        match self.page {
            Page::Disk => return Action::Cancel,
            Page::Region | Page::Erase => self.disk_choice(),
            Page::Space | Page::Held => self.page = Page::Disk,
            Page::Search(_) => self.page = Page::Region,
            Page::Encrypt => self.region(),
            Page::Recovery | Page::Account => self.encryption(0),
            Page::Review => self.account_field(Password),
            Page::Written | Page::License => unreachable!(),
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

    // The disk passphrase came before the names. Compare them as soon as both
    // are there, with everything that is known so far.
    fn named_after(&self) -> bool {
        self.encrypt && self.easy_passphrase()
    }

    fn easy_passphrase(&self) -> bool {
        let known = [Login, Name, Host].map(|field| self.value(field));
        guessable(self.answer(Passphrase), &known)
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
            Login if self.named_after() => Some(NAMED_AFTER),
            Login => match crate::backend::login_taken(value) {
                Err(_) => Some("Cannot check logins. Check the installation media."),
                Ok(false) if !matches!(value, "root" | "nobody" | "admin") => None,
                _ => Some("That login is in use. Choose another."),
            },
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
            Name | Host if self.named_after() => Some(NAMED_AFTER),
            Password if value.trim().is_empty() => {
                Some("Enter a password. Spaces alone won't work.")
            }
            Repeat if value != self.answer(Password) => {
                Some("Passwords did not match. Repeat or press Up to edit.")
            }
            Passphrase if value.trim().chars().count() < MIN_PASSPHRASE => {
                Some("Use at least 8 characters. Three words work well.")
            }
            Passphrase if self.easy_passphrase() => {
                Some("Easy to guess. Use three words with spaces between them.")
            }
            Confirm if value != self.answer(Passphrase) => {
                Some("Passphrases did not match. Repeat or press Up to edit.")
            }
            _ => None,
        }
    }

    fn advance_encryption(&mut self) {
        if !self.encrypt {
            return self.account_field(Login);
        }
        // Tab can reach the second entry first. Check both before leaving.
        let checked = match self.focus {
            0 => return self.encryption(1),
            1 => &DISK_FIELDS[..1],
            _ => &DISK_FIELDS[..],
        };
        for (i, &field) in checked.iter().enumerate() {
            if let Some(message) = self.check(field) {
                if field == Confirm {
                    self.answers[Confirm as usize].zeroize();
                }
                self.encryption(i + 1);
                self.warning = message;
                return;
            }
        }
        if self.focus == 1 {
            self.encryption(2);
        } else {
            self.answers[Confirm as usize].zeroize();
            self.show_recovery();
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
                    self.answers[Repeat as usize].zeroize();
                }
                self.account_field(field);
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
                Repeat | Passphrase | Confirm | Part => unreachable!(),
            };
            self.account_field(next);
        }
    }

    fn enter(&mut self) -> Action {
        match self.page {
            Page::Disk => {
                self.first = false;
                self.disk_choice();
                if self.page == Page::Disk {
                    self.region();
                }
            }
            Page::Space if self.beside => self.region(),
            Page::Held if self.keep => self.page = Page::Disk,
            Page::Space | Page::Held => {
                self.word.clear();
                self.cursor = 0;
                self.page = Page::Erase;
            }
            // Pressing Enter again and again never gets past this page.
            Page::Erase if self.word.trim().eq_ignore_ascii_case(ERASE) => {
                self.erase = true;
                self.region();
            }
            Page::Erase => self.warning = "Type the word ERASE, or press Esc to keep everything.",
            Page::Region if self.focus < REGIONS.len() => self.open_search(false),
            Page::Region => {
                for (i, kind) in REGIONS.into_iter().enumerate() {
                    if self.region.lookup(kind, &self.codes[i]).is_none() {
                        self.focus = i;
                        self.warning = "Unavailable on this media. Choose another setting.";
                        return Action::Stay;
                    }
                }
                self.encryption(0);
            }
            Page::Search(kind) => {
                if let Some(choice) = self.region.search(kind, &self.query).get(self.result) {
                    self.codes[self.focus].clone_from(&choice.code);
                    self.page = Page::Region;
                    self.focus += 1;
                    if kind == Kind::Keyboard {
                        self.use_keyboard();
                    }
                } else {
                    self.warning = "No matches. Clear the search with Ctrl+U.";
                }
            }
            Page::Encrypt => self.advance_encryption(),
            Page::Recovery => {
                self.cursor = 0;
                self.page = Page::Written;
            }
            Page::Written => self.check_part(),
            Page::Account => self.advance_account(),
            Page::Review => {} // A repeated Enter must never authorize a write.
            Page::License => self.page = Page::Review,
        }
        Action::Stay
    }

    fn navigate(&mut self, delta: isize) {
        let index =
            |pos: usize, len: usize| pos.saturating_add_signed(delta).min(len.saturating_sub(1));
        let cycle = |len: usize| (self.focus as isize + delta).rem_euclid(len as isize) as usize;
        match self.page {
            Page::Disk => self.selected = index(self.selected, self.disks.len()),
            Page::Space => self.beside = delta < 0,
            Page::Held => self.keep = delta < 0,
            Page::Erase => {}
            Page::Region => self.focus = cycle(REGIONS.len() + 1),
            Page::Search(kind) => {
                self.result = index(self.result, self.region.search(kind, &self.query).len())
            }
            Page::Encrypt if self.encrypt => self.encryption(cycle(DISK_FIELDS.len() + 1)),
            Page::Encrypt | Page::Recovery | Page::Written => {}
            Page::Account => self.account_field(FIELDS[cycle(FIELDS.len())]),
            Page::Review => {}
            // The page itself stops at the last line.
            Page::License => self.scroll = self.scroll.saturating_add_signed(delta),
        }
    }

    pub fn key(&mut self, key: KeyEvent) -> Action {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        self.warning = "";
        if !self.refused.is_empty() {
            // Nobody sees what a hidden field holds. If it went on without the
            // refused character, the stored secret would not be the typed one.
            let again = control && key.code == KeyCode::Char('u');
            if !again && key.code != KeyCode::Esc {
                self.warning = self.refused;
                return Action::Stay;
            }
            self.refused = "";
        }
        match key.code {
            KeyCode::F(10) if self.page == Page::Review && key.modifiers.is_empty() => {
                // The pages already prevent this. Never erase on their word alone.
                if self.shared().is_none() && !self.empty() && !self.erase {
                    self.clear_all_secrets();
                    self.disk_choice();
                    self.warning = "Choose again what happens to this disk.";
                    return Action::Stay;
                }
                // Never fall back to an unencrypted or weakly protected disk, or to
                // one with a recovery key that nobody has.
                let noted = self.recovery.as_ref().is_some_and(|r| r.noted);
                if self.encrypt && (!noted || self.check(Passphrase).is_some()) {
                    self.clear_all_secrets();
                    self.encryption(1);
                    self.warning = "Enter the disk passphrase again.";
                    return Action::Stay;
                }
                return Action::Confirm(ConfirmedDisk(self.disk().clone(), self.place()));
            }
            // The numbered shortcuts work only on these two menus, never
            // while typing a search, a login or a password.
            KeyCode::Char(digit @ '1'..='3')
                if key.modifiers.is_empty() && self.page == Page::Region =>
            {
                self.focus = digit as usize - '1' as usize;
                self.open_search(false);
            }
            KeyCode::Char(digit @ '1'..='3')
                if key.modifiers.is_empty() && self.page == Page::Review =>
            {
                if digit == '3' {
                    self.clear_secrets();
                } else {
                    self.clear_all_secrets();
                }
                match digit {
                    '1' => {
                        self.undecided();
                        self.page = Page::Disk;
                    }
                    '2' => self.region(),
                    _ => self.account_field(Login),
                }
            }
            KeyCode::Char('4') if key.modifiers.is_empty() && self.page == Page::Review => {
                self.updates = !self.updates;
            }
            KeyCode::Char('7')
                if key.modifiers.is_empty()
                    && self.page == Page::Review
                    && self.license.is_some() =>
            {
                self.scroll = 0;
                self.page = Page::License;
            }
            KeyCode::Char('6')
                if key.modifiers.is_empty()
                    && self.page == Page::Review
                    && self.shared().is_some() =>
            {
                self.first = !self.first;
            }
            KeyCode::Char('5') if key.modifiers.is_empty() && self.page == Page::Review => {
                self.clear_all_secrets();
                self.encryption(0);
            }
            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                if self.page == Page::Encrypt && self.focus == 0 =>
            {
                self.set_encrypt(!self.encrypt);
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
            Page::Erase => (&mut self.word, false),
            Page::Account => (&mut self.answers[self.focus], FIELDS[self.focus].hidden()),
            Page::Written => (&mut self.answers[Part as usize], false),
            Page::Encrypt if self.focus > 0 => (
                &mut self.answers[DISK_FIELDS[self.focus - 1] as usize],
                true,
            ),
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
                // The second text is for fields that show only dots.
                let problem = if !c.is_ascii_graphic() && c != ' ' {
                    Some((
                        "Use A-Z, digits and symbols. No accented letters.",
                        "No accented letters. Press Ctrl+U and start again.",
                    ))
                } else if hidden && self.dead.contains(c) {
                    // The unlock prompt and sign-in may not combine a dead
                    // key with Space the way this console does.
                    Some(("", "That uses a dead key. Press Ctrl+U and start again."))
                } else if value.len() >= 128 {
                    Some((
                        "Limit reached. Delete a character to continue.",
                        "Over 128 characters. Press Ctrl+U and start again.",
                    ))
                } else {
                    None
                };
                match problem {
                    None => {
                        value.insert(*cursor, c);
                        *cursor += 1;
                    }
                    Some((_, again)) if hidden => {
                        value.zeroize();
                        *cursor = 0;
                        self.refused = again;
                        self.warning = again;
                    }
                    Some((visible, _)) => self.warning = visible,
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
        for answer in ["", "", "", "a5fixture", "short", "short"] {
            type_text(&mut w, answer);
            press(&mut w, KeyCode::Enter);
        }
        assert_eq!(w.page, Page::Review);
        assert!(w.profile().updates);
        assert!(matches!(press(&mut w, KeyCode::Char('4')), Action::Stay));
        assert!(!w.profile().updates);
        assert_eq!(w.answer(Password), "short");
        assert!(matches!(press(&mut w, KeyCode::Enter), Action::Stay));
        let Action::Confirm(confirmed) = press(&mut w, KeyCode::F(10)) else {
            panic!("F10 on review must confirm the selected disk");
        };
        press(&mut w, KeyCode::Esc);
        assert!(w.answer(Password).is_empty() && w.answer(Repeat).is_empty());
        assert_eq!(w.answer(Login), "a5fixture");
        for _ in 0..3 {
            press(&mut w, KeyCode::Esc);
        }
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

    // Copy the key to paper and type the part that setup asks for.
    fn note_key(w: &mut Wizard) {
        assert_eq!(w.page, Page::Recovery);
        press(w, KeyCode::Enter);
        assert_eq!(w.page, Page::Written);
        let part = w.recovery.as_ref().unwrap().part().to_owned();
        type_text(w, &part);
        press(w, KeyCode::Enter);
        assert_eq!((w.page, w.focus), (Page::Account, Login as usize));
        assert!(w.answer(Part).is_empty());
    }

    fn encrypted_review(w: &mut Wizard) {
        for answer in [
            "",
            "",
            " ",
            "correct horse battery",
            "correct horse battery",
        ] {
            type_text(w, answer);
            press(w, KeyCode::Enter);
        }
        note_key(w);
        for answer in ["mira", "short", "short"] {
            type_text(w, answer);
            press(w, KeyCode::Enter);
        }
        assert_eq!(w.page, Page::Review);
    }

    fn shared_wizard() -> Wizard {
        let mut w = Wizard::new(false, vec![Disk::demo(), Disk::demo()]);
        w.disks[1].path = "/dev/vdb".into();
        w.contents = vec![
            Contents::Room(Box::new(Space::demo())),
            Contents::Held(Held::demo()),
        ];
        w
    }

    fn review(w: &mut Wizard) {
        for answer in ["", "", "mira", "short", "short"] {
            type_text(w, answer);
            press(w, KeyCode::Enter);
        }
        assert_eq!(w.page, Page::Review);
    }

    #[test]
    fn free_space_and_whole_disk_cannot_be_confused() {
        let mut w = shared_wizard();
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Space);
        assert!(w.beside);
        press(&mut w, KeyCode::Enter);
        review(&mut w);
        assert!(!w.first);
        let Action::Confirm(kept) = press(&mut w, KeyCode::F(10)) else {
            panic!("F10 must confirm");
        };
        assert_eq!(
            kept.place(),
            &Place::Beside {
                space: Box::new(Space::demo()),
                first: false
            }
        );
        press(&mut w, KeyCode::Char('6'));
        let Action::Confirm(first) = press(&mut w, KeyCode::F(10)) else {
            panic!("F10 must confirm");
        };
        assert!(matches!(first.place(), Place::Beside { first: true, .. }));

        // Erasing takes a deliberate step down, and leaves no trace behind.
        press(&mut w, KeyCode::Char('1'));
        press(&mut w, KeyCode::Enter);
        assert!(w.beside && !w.first);
        press(&mut w, KeyCode::Down);
        assert!(!w.beside);
        press(&mut w, KeyCode::Down);
        assert!(!w.beside);
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Erase);
        type_text(&mut w, "ERASE");
        press(&mut w, KeyCode::Enter);
        for answer in ["", "", "", "short", "short"] {
            type_text(&mut w, answer);
            press(&mut w, KeyCode::Enter);
        }
        press(&mut w, KeyCode::Char('6'));
        let Action::Confirm(erased) = press(&mut w, KeyCode::F(10)) else {
            panic!("F10 must confirm");
        };
        assert_eq!(erased.place(), &Place::WholeDisk { empty: false });
        assert!(!w.first);
        // Going back to the disks takes the word back, too.
        press(&mut w, KeyCode::Char('1'));
        assert!(!w.erase && w.word.is_empty() && w.beside);
    }

    #[test]
    fn the_license_can_be_read_without_losing_or_confirming_anything() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        press(&mut w, KeyCode::Enter);
        review(&mut w);
        press(&mut w, KeyCode::Char('7'));
        assert_eq!(w.page, Page::Review);
        w.license = Some("Terms".into());
        press(&mut w, KeyCode::Char('7'));
        assert_eq!(w.page, Page::License);
        assert!(matches!(press(&mut w, KeyCode::F(10)), Action::Stay));
        press(&mut w, KeyCode::Down);
        press(&mut w, KeyCode::PageDown);
        assert_eq!(w.scroll, 6);
        press(&mut w, KeyCode::PageUp);
        press(&mut w, KeyCode::PageUp);
        assert_eq!(w.scroll, 0);
        for key in [KeyCode::Esc, KeyCode::Enter] {
            press(&mut w, key);
            assert_eq!(w.page, Page::Review);
            assert_eq!(w.answer(Password), "short");
            press(&mut w, KeyCode::Char('7'));
        }
    }

    #[test]
    fn a_choice_never_carries_over_to_another_disk() {
        let mut w = shared_wizard();
        press(&mut w, KeyCode::Enter);
        assert!(w.beside);
        press(&mut w, KeyCode::Esc);
        assert_eq!(w.page, Page::Disk);
        press(&mut w, KeyCode::Down);
        // The second disk is in use and offers no room.
        assert!(w.shared().is_none() && w.held().is_some());
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Held);
        press(&mut w, KeyCode::Down);
        press(&mut w, KeyCode::Enter);
        type_text(&mut w, "erase");
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Region);
        assert_eq!(w.place(), Place::WholeDisk { empty: false });
        press(&mut w, KeyCode::Esc);
        assert_eq!((w.page, w.keep, w.erase), (Page::Held, true, false));
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Disk);
        press(&mut w, KeyCode::Up);
        assert!(w.shared().is_none());
        press(&mut w, KeyCode::Enter);
        press(&mut w, KeyCode::Enter);
        press(&mut w, KeyCode::Esc);
        assert_eq!(w.page, Page::Space);
    }

    /// Everything a disk can turn out to be, and one that nobody looked at.
    fn every_disk() -> Vec<(&'static str, Wizard)> {
        let with = |contents: Vec<Contents>| {
            let mut w = Wizard::new(true, vec![Disk::demo()]);
            w.contents = contents;
            w
        };
        vec![
            ("empty", with(vec![Contents::Empty])),
            ("room", with(vec![Contents::Room(Box::new(Space::demo()))])),
            ("held", with(vec![Contents::Held(Held::demo())])),
            ("unknown", with(Vec::new())),
        ]
    }

    // Skip typing an account, which is not what these tests are about.
    fn fill(w: &mut Wizard) {
        if w.page == Page::Account {
            for (field, text) in [(Login, "mira"), (Password, "short"), (Repeat, "short")] {
                w.answers[field as usize].clear();
                w.answers[field as usize].push_str(text);
            }
            w.account_field(Repeat);
        }
    }

    #[test]
    fn enter_alone_never_leads_to_erasing_anything() {
        for (name, mut w) in every_disk() {
            let mut seen = Vec::new();
            for _ in 0..200 {
                fill(&mut w);
                assert!(!matches!(press(&mut w, KeyCode::Enter), Action::Confirm(_)));
                if !seen.contains(&w.page) {
                    seen.push(w.page);
                }
            }
            match name {
                "empty" => assert_eq!(w.place(), Place::WholeDisk { empty: true }),
                "room" => assert!(matches!(w.place(), Place::Beside { .. })),
                _ => {
                    assert_eq!(seen, [Page::Held, Page::Disk], "{name}");
                    continue;
                }
            }
            assert_eq!(w.page, Page::Review, "{name}");
            assert!(!seen.contains(&Page::Erase), "{name}");
        }
    }

    #[test]
    fn the_word_has_to_be_typed_and_is_forgotten_on_the_way_back() {
        let mut w = every_disk().remove(2).1;
        press(&mut w, KeyCode::Enter);
        press(&mut w, KeyCode::Down);
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Erase);
        for wrong in ["", "yes", "ERAS", "ERASEE", "E R A S E", "\u{c9}RASE"] {
            type_text(&mut w, wrong);
            press(&mut w, KeyCode::Enter);
            assert_eq!((w.page, w.erase), (Page::Erase, false), "{wrong}");
            assert!(w.warning.contains("ERASE"), "{wrong}");
            w.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        }
        for key in [
            KeyCode::Tab,
            KeyCode::Down,
            KeyCode::F(10),
            KeyCode::PageDown,
        ] {
            press(&mut w, key);
            assert_eq!((w.page, w.erase), (Page::Erase, false));
        }
        type_text(&mut w, "ERASE");
        press(&mut w, KeyCode::Esc);
        assert_eq!((w.page, w.keep, w.word.as_str()), (Page::Held, true, ""));
        press(&mut w, KeyCode::Down);
        press(&mut w, KeyCode::Enter);
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Erase);
    }

    #[test]
    fn no_sequence_of_other_keys_erases_a_disk_in_use() {
        let mut keys: Vec<_> = "123456789 qwrtyuiopasdfghjklzxcvbnm"
            .chars()
            .map(KeyCode::Char)
            .collect();
        for _ in 0..6 {
            keys.extend([KeyCode::Enter, KeyCode::Down, KeyCode::Up, KeyCode::Tab]);
        }
        keys.extend([KeyCode::Esc, KeyCode::BackTab, KeyCode::Backspace]);
        keys.extend([KeyCode::PageDown, KeyCode::F(10), KeyCode::F(10)]);
        for (name, mut w) in every_disk() {
            let (mut kept, mut erased) = (0, 0);
            let mut state = 0x9e37_79b9_7f4a_7c15u64;
            for step in 0..900_000 {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                fill(&mut w);
                // Without the letter E nobody can type the word. In the second
                // half it is typed on purpose, to prove that this test gets there.
                if step >= 300_000 && w.page == Page::Erase {
                    w.word = "ERASE".into();
                    w.cursor = w.word.len();
                }
                let key = keys[(state >> 20) as usize % keys.len()];
                if let Action::Confirm(disk) = press(&mut w, key) {
                    match disk.place() {
                        Place::Beside { .. } => kept += 1,
                        Place::WholeDisk { empty } => {
                            assert_eq!(*empty, name == "empty");
                            assert!(*empty || step >= 300_000, "{name} at {step}");
                            erased += 1;
                        }
                    }
                }
            }
            assert_eq!(kept > 0, name == "room", "{name} {kept}");
            assert!(erased > 0, "{name} never got to the end");
        }
    }

    #[test]
    fn review_does_not_trust_the_pages_before_it() {
        for (name, mut w) in every_disk().into_iter().skip(1) {
            w.beside = false;
            w.page = Page::Review;
            assert!(matches!(press(&mut w, KeyCode::F(10)), Action::Stay));
            assert!(matches!(w.page, Page::Space | Page::Held), "{name}");
            assert!(w.warning.contains("Choose again"));
        }
    }

    #[test]
    fn symbols_behind_dead_keys_never_enter_a_secret() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        w.keymap = |layout| Some(if layout == "dk" { "^~`" } else { "" }.into());
        w.codes[1] = "dk".into();
        w.use_keyboard();
        assert!(!w.us_keys);
        w.set_encrypt(true);
        w.encryption(1);
        for c in ['^', '~', '`'] {
            type_text(&mut w, &c.to_string());
            assert!(w.warning.contains("dead key"));
            again(&mut w);
        }
        assert!(w.answer(Passphrase).is_empty());
        type_text(&mut w, "a+b");
        assert_eq!(w.answer(Passphrase), "a+b");
        assert!(w.warning.is_empty());
        w.account_field(Password);
        type_text(&mut w, "x~y");
        assert_eq!(w.answer(Password), "");
        again(&mut w);
        type_text(&mut w, "xy");
        // Visible fields are not typed again at a prompt.
        w.account_field(Name);
        type_text(&mut w, "~");
        assert_eq!(w.answer(Name), "~");
        w.codes[1] = "us".into();
        w.use_keyboard();
        w.account_field(Password);
        type_text(&mut w, "~");
        assert_eq!(w.answer(Password), "xy~");
    }

    #[test]
    fn typing_in_a_search_starts_at_its_first_result() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        w.region();
        w.focus = 1;
        w.open_search(true);
        press(&mut w, KeyCode::Down);
        assert_eq!(w.result, 1);
        type_text(&mut w, "d");
        assert_eq!((w.result, w.query.as_str()), (0, "d"));
        type_text(&mut w, "\u{e6}");
        assert!(w.warning.contains("No accented letters") && !w.warning.contains("Ctrl+U"));
        type_text(&mut w, "a");
        assert_eq!(w.query, "da");
    }

    fn again(w: &mut Wizard) {
        w.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert!(w.warning.is_empty());
    }

    #[test]
    fn a_hidden_field_never_stores_less_than_was_typed() {
        let long = "k".repeat(129);
        for typed in [
            "horse~battery7",
            "bl\u{e5}b\u{e6}rgr\u{f8}d",
            "10\u{20ac} a day",
            &long,
        ] {
            let mut w = Wizard::new(false, vec![Disk::demo()]);
            w.keymap = |_| Some("~".into());
            w.use_keyboard();
            w.set_encrypt(true);
            w.encryption(1);
            // Someone types it twice and does not look up.
            for _ in 0..2 {
                type_text(&mut w, typed);
                press(&mut w, KeyCode::Enter);
            }
            for key in [
                KeyCode::Tab,
                KeyCode::Down,
                KeyCode::BackTab,
                KeyCode::Backspace,
                KeyCode::F(10),
            ] {
                press(&mut w, key);
                assert_eq!((w.page, w.focus), (Page::Encrypt, 1), "{typed}");
                assert!(w.warning.contains("Press Ctrl+U"), "{typed}");
            }
            assert!(DISK_FIELDS.iter().all(|&f| w.answer(f).is_empty()));
            // The second entry and the account password follow the same rule.
            again(&mut w);
            type_text(&mut w, "horse-battery7");
            press(&mut w, KeyCode::Enter);
            type_text(&mut w, typed);
            press(&mut w, KeyCode::Enter);
            assert_eq!((w.page, w.focus), (Page::Encrypt, 2));
            again(&mut w);
            type_text(&mut w, "horse-battery7");
            press(&mut w, KeyCode::Enter);
            note_key(&mut w);
            for field in [Password, Repeat] {
                w.account_field(field);
                type_text(&mut w, typed);
                press(&mut w, KeyCode::Enter);
                assert_eq!(w.focus, field as usize);
                assert!(w.answer(field).is_empty());
                again(&mut w);
            }
            assert_eq!(w.answer(Passphrase), "horse-battery7");
            // Leaving with Esc is possible and takes nothing along.
            type_text(&mut w, typed);
            press(&mut w, KeyCode::Esc);
            assert_eq!(w.page, Page::Encrypt);
            assert!(w.answers.iter().all(|a| a.is_empty()) && w.warning.is_empty());
            type_text(&mut w, " ");
            assert!(!w.encrypt, "Keys work again after leaving");
        }
    }

    #[test]
    fn a_passphrase_is_compared_with_every_name_as_soon_as_it_is_known() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        for answer in ["", "", " ", "aaaaaaaa"] {
            type_text(&mut w, answer);
            press(&mut w, KeyCode::Enter);
        }
        assert!(w.warning.contains("Easy to guess"));
        assert_eq!((w.page, w.focus), (Page::Encrypt, 1));
        press(&mut w, KeyCode::Esc);
        // Nothing connects these words with anyone until the names are there.
        for (field, name, passphrase) in [
            (Login, "tovelund", "tove lund 42"),
            (Name, "Tove Quistgaard", "tove quistgaard"),
            (Host, "quistlab", "quist-lab 42"),
        ] {
            let mut w = Wizard::new(false, vec![Disk::demo()]);
            for answer in ["", "", " ", passphrase, passphrase] {
                type_text(&mut w, answer);
                press(&mut w, KeyCode::Enter);
            }
            note_key(&mut w);
            for answer in ["ab", "short", "short"] {
                type_text(&mut w, answer);
                if answer == "ab" && field == Login {
                    w.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
                } else {
                    press(&mut w, KeyCode::Enter);
                }
            }
            w.account_field(field);
            w.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
            type_text(&mut w, name);
            press(&mut w, KeyCode::Enter);
            assert!(w.warning.contains("too close to this"), "{name}");
            assert_eq!((w.page, w.focus), (Page::Account, field as usize));
            // Skipping the field does not skip the comparison.
            w.account_field(Repeat);
            type_text(&mut w, "short");
            press(&mut w, KeyCode::Enter);
            assert_ne!(w.page, Page::Review, "{name}");
            press(&mut w, KeyCode::Esc);
            assert_eq!(w.page, Page::Encrypt);
            assert!(w.answer(Passphrase).is_empty() && w.recovery.is_none());
            // The names are known now, so the page itself refuses it.
            press(&mut w, KeyCode::Enter);
            type_text(&mut w, passphrase);
            press(&mut w, KeyCode::Enter);
            assert!(w.warning.contains("Easy to guess"), "{name}");
        }
    }

    #[test]
    fn nobody_gets_past_the_recovery_key_without_reading_it_back() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        for answer in [
            "",
            "",
            " ",
            "correct horse battery",
            "correct horse battery",
        ] {
            type_text(&mut w, answer);
            press(&mut w, KeyCode::Enter);
        }
        assert_eq!(w.page, Page::Recovery);
        let key = w.recovery.as_ref().unwrap().key.clone();
        // No other key leads on, and none changes what is on the screen.
        for code in [
            KeyCode::Tab,
            KeyCode::Down,
            KeyCode::F(10),
            KeyCode::Char('3'),
        ] {
            press(&mut w, code);
            assert_eq!(w.page, Page::Recovery);
        }
        for _ in 0..5 {
            press(&mut w, KeyCode::Enter);
            assert_eq!(w.page, Page::Written);
        }
        assert!(w.warning.contains("missing groups"));
        let part = w.recovery.as_ref().unwrap().part().to_owned();
        for (wrong, advice) in [
            (part.to_uppercase(), "small letters"),
            (part.replace('-', ""), "hyphen"),
            (part.replace('-', " "), "hyphen"),
            (part[..8].to_owned(), "does not match"),
            (key.to_string(), "does not match"),
        ] {
            type_text(&mut w, &wrong);
            press(&mut w, KeyCode::Enter);
            assert_eq!(w.page, Page::Written);
            assert!(w.warning.contains(advice), "{wrong} {}", w.warning);
            assert!(!w.recovery.as_ref().unwrap().noted);
            again(&mut w);
        }
        // Another look shows the same key and forgets what was typed.
        type_text(&mut w, "abde");
        press(&mut w, KeyCode::Esc);
        assert_eq!(w.page, Page::Recovery);
        assert!(w.answer(Part).is_empty() && !w.renewed);
        assert_eq!(*w.recovery.as_ref().unwrap().key, *key);
        // Going back forgets the key. The next one says that it is new.
        press(&mut w, KeyCode::Esc);
        assert_eq!((w.page, w.focus), (Page::Encrypt, 0));
        assert!(w.recovery.is_none() && w.answer(Passphrase).is_empty());
        for answer in ["", "correct horse battery", "correct horse battery"] {
            type_text(&mut w, answer);
            press(&mut w, KeyCode::Enter);
        }
        assert!(w.renewed);
        assert_ne!(*w.recovery.as_ref().unwrap().key, *key);
        note_key(&mut w);
        let keys = w.take_keys().unwrap();
        assert!(crate::keys::is_recovery(&keys.recovery));
        assert!(w.recovery.is_none());
    }

    #[test]
    fn encryption_needs_a_matching_passphrase() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        press(&mut w, KeyCode::Enter);
        press(&mut w, KeyCode::Enter);
        assert_eq!(w.page, Page::Encrypt);
        assert!(!w.encrypt && w.take_keys().is_none());
        // Text keys on the switch must not collect a hidden passphrase.
        type_text(&mut w, "abc");
        assert!(DISK_FIELDS.iter().all(|&f| w.answer(f).is_empty()));
        press(&mut w, KeyCode::Down);
        assert_eq!(w.focus, 0);
        type_text(&mut w, " ");
        assert!(w.encrypt);
        press(&mut w, KeyCode::Enter);
        for weak in ["", "seven77", "        "] {
            press(&mut w, KeyCode::Enter);
            type_text(&mut w, weak);
            press(&mut w, KeyCode::Enter);
            assert_eq!((w.page, w.focus), (Page::Encrypt, 1), "{weak:?}");
            assert!(!w.warning.is_empty());
            w.key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        }
        // Skipping ahead with Tab still validates the first entry.
        press(&mut w, KeyCode::Tab);
        press(&mut w, KeyCode::Enter);
        assert_eq!((w.page, w.focus), (Page::Encrypt, 1));
        type_text(&mut w, "long enough words");
        press(&mut w, KeyCode::Enter);
        type_text(&mut w, "long enough wordss");
        press(&mut w, KeyCode::Enter);
        assert_eq!((w.page, w.focus), (Page::Encrypt, 2));
        assert!(w.answer(Confirm).is_empty());
        type_text(&mut w, "long enough words");
        press(&mut w, KeyCode::Enter);
        assert!(w.answer(Confirm).is_empty());
        note_key(&mut w);
        assert_eq!(
            w.take_keys().unwrap().passphrase.as_str(),
            "long enough words"
        );
    }

    #[test]
    fn review_never_confirms_an_encrypted_disk_without_its_passphrase() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        encrypted_review(&mut w);
        assert!(matches!(press(&mut w, KeyCode::F(10)), Action::Confirm(_)));
        // Editing the account keeps the passphrase. Earlier pages ask again.
        press(&mut w, KeyCode::Esc);
        assert_eq!(w.page, Page::Account);
        assert!(w.answer(Password).is_empty());
        assert_eq!(w.answer(Passphrase), "correct horse battery");
        press(&mut w, KeyCode::Esc);
        assert_eq!((w.page, w.focus), (Page::Encrypt, 0));
        assert!(w.encrypt && w.answer(Passphrase).is_empty());
        for shortcut in ['1', '2', '5'] {
            let mut w = Wizard::new(false, vec![Disk::demo()]);
            encrypted_review(&mut w);
            type_text(&mut w, &shortcut.to_string());
            assert_ne!(w.page, Page::Review);
            assert!(w.answer(Passphrase).is_empty() && w.answer(Password).is_empty());
            assert!(w.recovery.is_none());
        }
        // A key that nobody read back never reaches the disk.
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        encrypted_review(&mut w);
        w.recovery.as_mut().unwrap().noted = false;
        assert!(matches!(press(&mut w, KeyCode::F(10)), Action::Stay));
        assert_eq!((w.page, w.focus), (Page::Encrypt, 1));
        assert!(w.recovery.is_none() && w.answer(Passphrase).is_empty());
        w.page = Page::Review;
        assert!(matches!(press(&mut w, KeyCode::F(10)), Action::Stay));
        assert_eq!((w.page, w.focus), (Page::Encrypt, 1));
        // Turning encryption off discards the passphrase.
        w.answers[Passphrase as usize].push_str("correct horse battery");
        w.recovery = Recovery::new();
        w.encryption(0);
        type_text(&mut w, " ");
        assert!(!w.encrypt && w.answer(Passphrase).is_empty());
        assert!(w.recovery.is_none() && w.take_keys().is_none());
    }

    #[test]
    fn the_console_follows_the_chosen_keyboard() {
        let mut w = Wizard::new(false, vec![Disk::demo()]);
        w.codes[1] = "dk".into();
        w.use_keyboard();
        assert!(!w.profile().us_keys);
        // No console map for this layout, so both sides keep US keys first.
        w.keymap = |layout| (layout == "us").then(String::new);
        w.codes[1] = "ru".into();
        w.use_keyboard();
        assert!(w.profile().us_keys);
        assert_eq!(w.profile().layout, "ru");
        w.codes[1] = "us".into();
        w.use_keyboard();
        assert!(!w.profile().us_keys);
    }
}
