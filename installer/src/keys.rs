//! What protects an encrypted disk.
use zeroize::Zeroizing;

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
    // The estimator suggests 10^8 for a slow key derivation. It counts every
    // space or hyphen as a surprise, so look at the text without them, too.
    guesses(passphrase) < 100_000_000 || guesses(&joined) < 100_000 || single_word(passphrase)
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
    passphrase.chars().filter(|c| !separates(*c)).count() - letters <= 6
}

#[cfg(test)]
mod tests {
    use super::*;

    const KNOWN: [&str; 3] = ["mira", "Mira West", "testbox"];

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
            // Words that the estimator does not know.
            "Fodbold2026",
            "bl\u{e5}b\u{e6}rgr\u{f8}d",
            "Geburtstag1!",
            "\u{43f}\u{430}\u{440}\u{43e}\u{43b}\u{44c}123",
        ] {
            assert!(guessable(bad, &KNOWN), "{bad}");
        }
    }

    #[test]
    fn several_words_in_any_language_are_accepted() {
        for good in [
            "correct horse",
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
