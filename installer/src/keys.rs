//! The two secrets of an encrypted disk: the passphrase someone chooses and
//! the recovery key they write down.
use zeroize::Zeroizing;

/// Every layout that setup offers types these on the key that carries the
/// letter, in setup and at startup. tests/layouts.py checks that. Digits need
/// Shift in French, and Turkmen and Esperanto have no plain c, q, v, w, x or y.
/// The letters i, j, l and o are easily misread. 16 letters are 4 bits each.
const LETTERS: &[u8; 16] = b"abdefghkmnprstuz";
pub const GROUPS: usize = 8;
const GROUP: usize = 4;
/// Eight groups with a hyphen between them. The hyphens belong to the key,
/// because the startup prompt compares every character.
pub const RECOVERY_LEN: usize = GROUPS * (GROUP + 1) - 1;

pub struct Keys {
    pub passphrase: Zeroizing<String>,
    pub recovery: Zeroizing<String>,
}

pub struct Recovery {
    pub key: Zeroizing<String>,
    // The first of two neighboring groups to type back from paper.
    pub asked: usize,
    pub noted: bool,
}

impl Recovery {
    /// 128 bits from the kernel, and a position to ask for.
    pub fn new() -> Option<Self> {
        let mut random = Zeroizing::new([0; GROUPS * GROUP / 2 + 1]);
        getrandom::fill(&mut *random).ok()?;
        let (position, bits) = random.split_last()?;
        let mut key = Zeroizing::new(String::with_capacity(RECOVERY_LEN));
        for (i, byte) in bits.iter().enumerate() {
            if i > 0 && i % (GROUP / 2) == 0 {
                key.push('-');
            }
            for half in [byte >> 4, byte & 15] {
                key.push(char::from(LETTERS[usize::from(half)]));
            }
        }
        Some(Self {
            key,
            asked: usize::from(*position) % (GROUPS - 1),
            noted: false,
        })
    }

    pub fn part(&self) -> &str {
        let start = self.asked * (GROUP + 1);
        &self.key[start..start + 2 * GROUP + 1]
    }

    /// The key as it is on paper, with a gap for the part to type.
    pub fn gap(&self) -> String {
        let group = |i| {
            if (self.asked..self.asked + 2).contains(&i) {
                "____"
            } else {
                "****"
            }
        };
        (0..GROUPS).map(group).collect::<Vec<_>>().join("-")
    }
}

/// Nothing else may ever become the second key of a disk.
pub fn is_recovery(key: &str) -> bool {
    key.len() == RECOVERY_LEN
        && key.split('-').count() == GROUPS
        && key
            .split('-')
            .all(|group| group.len() == GROUP && group.bytes().all(|b| LETTERS.contains(&b)))
}

/// Someone who has the disk can try passphrases without limit, at a few
/// guesses per second and computer. `known` is what they may know about the
/// owner: the login, the name and the computer.
pub fn guessable(passphrase: &str, known: &[&str]) -> bool {
    // Each name as it is, in one piece and word by word.
    let mut names = Vec::new();
    for name in known {
        let words = name.split(|c: char| !c.is_alphanumeric());
        names.push(name.to_string());
        names.push(words.clone().collect());
        names.extend(words.map(str::to_owned));
    }
    names.retain(|name| !name.is_empty());
    let names: Vec<_> = names.iter().map(String::as_str).collect();
    let guesses = |text: &str| zxcvbn::zxcvbn(text, &names).guesses();
    let mut joined = Zeroizing::new(String::with_capacity(passphrase.len()));
    joined.extend(passphrase.chars().filter(|c| !separates(*c)));
    // Two common words are among the first million pairs, with or without a
    // number behind them. A third one makes up for words that are common.
    let words = passphrase
        .split(separates)
        .filter(|word| word.chars().any(char::is_alphabetic))
        .count();
    let enough = if words > 2 { 100_000 } else { 10_000_000 };
    // The estimator suggests 10^8 for a slow key derivation. It counts every
    // space or hyphen as a surprise, so look at the text without them, too.
    guesses(passphrase) < 100_000_000 || guesses(&joined) < enough || single_word(passphrase)
}

fn separates(c: char) -> bool {
    c.is_whitespace() || "-_.,/".contains(c)
}

/// One word with a number or a date around it. The estimator knows English
/// words only. This finds the others in scripts with capital letters.
fn single_word(passphrase: &str) -> bool {
    let word = passphrase.trim_matches(|c: char| !c.is_alphabetic());
    let letters = word.chars().count();
    let cased = |c: char| c.is_lowercase() || c.is_uppercase();
    if letters >= 16
        || !word.chars().all(cased)
        || !(word.chars().skip(1).all(char::is_lowercase) || word.chars().all(char::is_uppercase))
    {
        return false;
    }
    // What stands around it, for example 2026!!! or a whole date, has to be hard to
    // guess by itself.
    let mut rest = Zeroizing::new(String::with_capacity(passphrase.len()));
    rest.extend(
        passphrase
            .chars()
            .filter(|c| !separates(*c) && !c.is_alphabetic()),
    );
    rest.chars().count() <= 6 || zxcvbn::zxcvbn(&rest, &[]).guesses() < 100_000
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 3] = ["mira", "Mira West", "testbox"];

    #[test]
    fn a_recovery_key_is_new_every_time_and_has_a_fixed_shape() {
        let keys: Vec<_> = (0..200).map(|_| Recovery::new().unwrap()).collect();
        let mut letters: Vec<_> = keys.iter().flat_map(|k| k.key.bytes()).collect();
        letters.sort_unstable();
        letters.dedup();
        assert_eq!(letters, b"-abdefghkmnprstuz");
        let mut asked: Vec<_> = keys.iter().map(|k| k.asked).collect();
        asked.sort_unstable();
        asked.dedup();
        assert_eq!(asked, [0, 1, 2, 3, 4, 5, 6]);
        for (i, key) in keys.iter().enumerate() {
            assert!(is_recovery(&key.key), "{}", *key.key);
            assert!(!key.noted);
            assert_eq!(key.key.matches(key.part()).count(), 1);
            assert_eq!(key.gap().find("____-____"), key.key.find(key.part()));
            assert_eq!(key.gap().len(), RECOVERY_LEN);
            assert!(keys[..i].iter().all(|other| other.key != key.key));
        }
        let key = &keys[0].key;
        for other in [
            String::new(),
            key.to_uppercase(),
            key.replace('-', ""),
            key.replace('-', " "),
            format!("{}x", &key[1..]),
            format!("{}-", &key[..RECOVERY_LEN - 1]),
        ] {
            assert!(!is_recovery(&other), "{other}");
        }
    }

    #[test]
    fn the_first_guesses_do_not_protect_a_disk() {
        for bad in [
            "aaaaaaaa",
            "abababab",
            "        a",
            "12345678",
            "12345679",
            "hgfedcba",
            "Password",
            "password1!",
            "pass word 1",
            "password 2026 !",
            "P@ssw0rd2026",
            "1qwerty1",
            "qwertyuiop",
            "1q2w3e4r",
            "1qaz2wsx",
            "iloveyou123",
            "Summer2026",
            "summer 2026",
            "Winter-2026!",
            "Liverpool1",
            "jennifer1987",
            "24.12.1987",
            "24 december 1987",
            "19871224",
            "miramira",
            "Mira2026",
            "mira-1987",
            "Mira West",
            "MiraWest1987",
            "testbox2026!",
            "testbox 2026",
            // Two common words.
            "correct horse",
            "happy birthday",
            "monkey-dragon",
            "good morning 7",
            // Words that the estimator does not know.
            "Fodbold2026",
            "bl\u{e5}b\u{e6}rgr\u{f8}d",
            "Geburtstag1!",
            "Password2026!!!",
            "Fodbold2026!!!",
            "Fodbold12345678",
            "Geburtstag 24.12.1987",
            "\u{43f}\u{430}\u{440}\u{43e}\u{43b}\u{44c}123",
        ] {
            assert!(guessable(bad, &KNOWN), "{bad}");
        }
    }

    #[test]
    fn several_words_in_any_language_are_accepted() {
        for good in [
            "correct horse battery",
            "correct horse 7&",
            "correct horse 7-&",
            "vault-word-one",
            "second-word-two",
            "horse-battery7",
            "password for my disk",
            "mirabelle tart",
            "mira likes tea",
            "the red house",
            "dog cat fish",
            "my cat likes milk",
            "kage og kaffe",
            "r\u{f8}de p\u{f8}lser med br\u{f8}d",
            "solen skinner i dag",
            "\u{43f}\u{440}\u{438}\u{432}\u{435}\u{442} \u{43a}\u{430}\u{43a} \u{434}\u{435}\u{43b}\u{430}",
            "\u{6211}\u{7684}\u{732b}\u{559c}\u{6b22}\u{559d}\u{725b}\u{5976}\u{548c}\u{8336}",
            "correcthorsebattery",
            // From a password generator.
            "kT9#fq2L",
            "Fodbold 7482915",
            "9f3c51d07ab2e864-",
            "}#;%&=?(!@[",
        ] {
            assert!(!guessable(good, &KNOWN), "{good}");
        }
        let long = "correct horse battery staple summer2026 ".repeat(4);
        let start = std::time::Instant::now();
        assert!(!guessable(&long[..128], &KNOWN));
        // Checked again with every name, on slow computers as well.
        assert!(start.elapsed().as_millis() < 500);
    }
}
