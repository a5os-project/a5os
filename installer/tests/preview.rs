// Exercise a real controlling terminal, including SIGWINCH on resize.
// No test supplies a production flag or connects to a real disk.
use rustix::pty::{OpenptFlags, ioctl_tiocgptpeer, openpt, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};
use std::fs::File;
use std::io::{Read, Write};
use std::process::{Child, Command};

struct Preview {
    child: Child,
    tty: File,
    transcript: String,
}

impl Preview {
    fn new(cols: u16, rows: u16) -> Self {
        Self::with(cols, rows, "A5OS_PREVIEW_EMPTY")
    }

    // The fictional disk is empty, has room or is in use.
    fn with(cols: u16, rows: u16, disk: &str) -> Self {
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
        let tty = File::from(openpt(flags).unwrap());
        unlockpt(&tty).unwrap();
        let peer = ioctl_tiocgptpeer(&tty, flags).unwrap();
        resize(&tty, cols, rows);
        let child = Command::new("setsid")
            .args([
                "--ctty",
                "timeout",
                "--foreground",
                "15s",
                env!("CARGO_BIN_EXE_a5os-installer"),
                "--preview",
            ])
            .env("TERM", "linux")
            .env(disk, "1")
            .stdin(peer.try_clone().unwrap())
            .stdout(peer)
            .spawn()
            .unwrap();
        let mut preview = Self {
            child,
            tty,
            transcript: String::new(),
        };
        // Raw mode must disable echo before any fixture input.
        preview.expect("\x1b");
        preview
    }

    fn send(&mut self, keys: &[u8]) {
        self.tty.write_all(keys).unwrap();
    }

    fn expect(&mut self, needle: &str) {
        let mut bytes = Vec::new();
        let mut buf = [0; 4096];
        loop {
            let n = self
                .tty
                .read(&mut buf)
                .unwrap_or_else(|e| panic!("missing {needle}: {e}"));
            assert!(n > 0, "missing {needle}");
            bytes.extend_from_slice(&buf[..n]);
            let text = String::from_utf8_lossy(&bytes);
            if text.contains(needle) {
                self.transcript.push_str(&text);
                return;
            }
        }
    }

    // Read the recovery key as a person would and type the part setup asks for.
    fn note_key(&mut self) -> String {
        let start = self.transcript.len();
        self.expect("I wrote it down");
        let shown = &self.transcript[start..];
        let key = shown
            .as_bytes()
            .windows(39)
            .find(|text| {
                let hyphen = |(i, &b): (usize, &u8)| match i % 5 {
                    4 => b == b'-',
                    _ => b.is_ascii_lowercase(),
                };
                text.iter().enumerate().all(hyphen)
            })
            .unwrap_or_else(|| panic!("no recovery key in {shown}"));
        let key = String::from_utf8(key.to_vec()).unwrap();
        self.send(b"\r");
        let start = self.transcript.len();
        self.expect("Show key");
        let gap = self.transcript[start..].find("____-____").unwrap();
        let mask = self.transcript[start..].find("****").unwrap().min(gap);
        let part = &key[gap - mask..gap - mask + 9];
        self.send(part.as_bytes());
        self.send(b"\r");
        self.expect("Create your account");
        key
    }

    fn finish(mut self, keys: &[u8], message: &str) -> String {
        self.send(keys);
        self.expect(message);
        assert!(self.child.wait().unwrap().success());
        self.transcript
    }
}

fn resize(tty: &File, cols: u16, rows: u16) {
    tcsetwinsize(
        tty,
        Winsize {
            ws_col: cols,
            ws_row: rows,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )
    .unwrap();
}

#[test]
fn six_enters_and_f10_finish_with_a_one_character_password() {
    for (cols, rows) in [(60, 18), (80, 24), (106, 33), (240, 68)] {
        let text =
            Preview::new(cols, rows).finish(b"\r\r\ra5fixture\rx\rx\r\x1b[21~", "preview complete");
        for expected in [
            "PREVIEW",
            "Install A5OS",
            "Set your region",
            "Encrypt this disk",
            "Create your account",
            "Review installation",
            "English (United States)",
            "English (US)",
            "Coordinated Universal Time",
            "Unencrypted",
        ] {
            assert!(
                text.contains(expected),
                "missing {expected} at {cols}x{rows}"
            );
        }
    }
}

#[test]
fn search_by_name_and_edit_optional_fields() {
    let text = Preview::new(80, 24).finish(
        b"\rda_DK\rdanish\rcopen\r\r\ra5fixture\t\t\tMira West\rtestbox\rsecret-dummy\rsecret-dummy\rwrong\r\x1b[21~",
        "preview complete");
    assert!(text.contains("Finish preview"));
    assert!(text.contains("Mira West"));
    assert!(text.contains("testbox"));
    assert!(text.contains("Danish (Denmark)"));
    assert!(text.contains("Europe/Copenhagen"));
    assert!(!text.contains("secret-dummy"));
}

#[test]
fn compact_preview_recovers_from_typos_blank_and_mismatched_passwords() {
    let text = Preview::new(60, 18).finish(
        b"\rda_XK\r\x1b[D\x7fD\rxxinvalid\r\x15us\rUTC\r\r\ra5fixture\r\r   \r\x15first-sample\rother-sample\rfirst-sample\r\x1b[21~",
        "preview complete");
    assert!(text.contains("No matches"));
    assert!(text.contains("Spaces alone"));
    assert!(text.contains("Passwords did not match"));
    assert!(!text.contains("sample"));
    assert!(text.contains("Danish (Denmark)"));
    assert!(text.contains("F10"));
}

#[test]
fn resize_preserves_answers_masks_and_confirmation() {
    let mut p = Preview::new(80, 24);
    p.send(b"\r\r\ra5fixture\rxmarkx");
    p.expect("******");
    resize(&p.tty, 45, 16);
    p.expect("Resize to 60 x 18");
    p.send(b"z");
    // All keys while undersized must be consumed before enlarging the tty.
    p.expect("\x1b[?25l");
    resize(&p.tty, 60, 18);
    p.expect("Your password stays hidden");
    p.send(b"\rxmarkx\r");
    p.expect("Finish preview");
    resize(&p.tty, 192, 60);
    p.expect("Finish preview");
    let text = p.finish(b"\x1b[21~", "preview complete");
    assert!(!text.contains("xmarkx"));
    assert!(!text.contains("*******"));
    assert!(text.contains("a5fixture"));
}

#[test]
fn undersized_terminal_blocks_input_and_allows_cancellation() {
    let text = Preview::new(59, 17).finish(b"\r\r\x03", "Cancelled");
    assert!(text.contains("Resize to 60 x 18"));
    assert!(!text.contains("Install A5OS"));
}

#[test]
fn enter_never_confirms_and_f10_is_ignored_before_review() {
    let mut p = Preview::new(80, 24);
    p.send(b"\x1b[21~\r\r\ra5fixture\rx\rx\r\r\r");
    p.expect("Finish preview");
    let text = p.finish(b"\x03", "Cancelled");
    assert!(!text.contains("preview complete"));
}

#[test]
fn escape_cancels() {
    Preview::new(80, 24).finish(b"\x1b", "Cancelled");
}

#[test]
fn shortcuts_edit_settings_and_require_fresh_passwords_before_confirmation() {
    // Change only the city. On review, jump back to region without
    // carrying either secret into the new account form.
    let mut p = Preview::new(60, 18);
    p.send(b"\r3copen\r\r\ra5fixture\r123\r123\r");
    p.expect("Finish preview");
    p.send(b"2\x1b[21~3utc\r\r\r\r\r");
    p.expect("Enter a password.");
    let text = p.finish(b"2\r2\r\x1b[21~", "preview complete");
    assert!(text.contains("Europe/Copenhagen"));
    assert!(text.contains("Coordinated Universal Time"));
    assert_eq!(text.matches("Finish preview").count(), 2);
}

#[test]
fn a_mismatch_only_requires_repeating_the_second_entry() {
    let text = Preview::new(80, 25).finish(
        b"\r\r\ra5fixture\rtestsecret\rwrongsecret\rtestsecret\r\x1b[21~",
        "preview complete",
    );
    assert!(text.contains("Passwords did not match"));
    assert!(!text.contains("secret"));
}

#[test]
fn encryption_asks_twice_and_never_prints_the_passphrase() {
    let mut p = Preview::new(80, 24);
    p.send(b"\r\r \rshort\r");
    p.expect("Use at least 8 characters");
    p.send(b"\x15fixture phrase\rfixture phrasx\r");
    p.expect("Passphrases did not match");
    p.send(b"fixture phrase\r");
    let key = p.note_key();
    p.send(b"a5fixture\rx\rx\r");
    p.expect("On, asks at startup");
    // Back to the switch and off again. The account form starts afresh.
    p.send(b"5 \r\rx\rx\r");
    p.expect("Whole disk  /  Unencrypted");
    let text = p.finish(b"\x1b[21~", "preview complete");
    assert!(text.contains("Whole disk  /  Encrypted"));
    assert!(text.contains("your data is gone"));
    assert!(!text.contains("fixture phras"));
    assert_eq!(text.matches(&key).count(), 1);
}

#[test]
fn a_refused_character_never_shortens_a_hidden_secret() {
    for (cols, rows) in [(60, 18), (106, 33)] {
        let mut preview = Preview::new(cols, rows);
        // Switch encryption on, then type an accented passphrase twice without looking.
        preview.send(b"\r\r");
        preview.expect("Encrypt");
        preview.send(b" \r");
        let typed = "bl\u{e5}b\u{e6}rgr\u{f8}d\r";
        preview.send(typed.as_bytes());
        preview.expect("No accented letters. Press Ctrl+U and start again.");
        preview.send(typed.as_bytes());
        // Start again as the message says. Setup continues only with the full text.
        preview.send(b"\x15battery horse 7\rbattery horse 7\r");
        preview.note_key();
        preview.send(b"a5fixture\rx\rx\r");
        preview.expect("asks at startup");
        let text = preview.finish(b"\x1b[21~", "preview complete");
        assert!(!text.contains("battery horse"));
    }
}

#[test]
fn enter_alone_goes_back_from_a_disk_in_use() {
    for (cols, rows) in [(60, 18), (106, 33)] {
        let mut preview = Preview::with(cols, rows, "A5OS_PREVIEW_HELD");
        for _ in 0..12 {
            preview.send(b"\r");
            preview.expect("Keep everything and go back");
            preview.send(b"\r");
            preview.expect("see why A5OS cannot");
        }
        let text = preview.finish(b"\x03", "Cancelled");
        for needle in ["was interrupted", "EFI/debian", "4 partitions"] {
            assert!(text.contains(needle), "{needle}");
        }
        for needle in ["type the word", "Set your region", "Review installation"] {
            assert!(!text.contains(needle), "{needle}");
        }
    }
}

#[test]
fn erasing_takes_the_word_from_every_direction() {
    for (disk, page) in [
        ("A5OS_PREVIEW_HELD", "Keep everything and go back"),
        ("A5OS_PREVIEW_SHARED", "Keep or erase?"),
    ] {
        let mut preview = Preview::with(80, 24, disk);
        preview.send(b"\r");
        preview.expect(page);
        preview.send(b"\x1b[B\r");
        preview.expect("type the word ERASE");
        preview.send(b"\r\r\r");
        preview.expect("or press Esc to keep everything");
        preview.send(b"erase\r");
        preview.expect("Set your region");
        preview.send(b"\r\ra5fixture\rx\rx\r");
        preview.expect("Whole disk  /  Unencrypted");
        // Back at the disk the word counts no longer.
        preview.send(b"1\r");
        preview.expect(page);
        preview.send(b"\x1b[B\r\r");
        preview.expect("or press Esc to keep everything");
        preview.finish(b"\x03", "Cancelled");
    }
}
