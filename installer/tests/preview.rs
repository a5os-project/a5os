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
fn five_enters_and_f10_finish_with_a_one_character_password() {
    for (cols, rows) in [(60, 18), (80, 24), (106, 33), (240, 68)] {
        let text =
            Preview::new(cols, rows).finish(b"\r\ra5fixture\rx\rx\r\x1b[21~", "preview complete");
        for expected in [
            "PREVIEW",
            "Install A5OS",
            "Set your region",
            "Create your account",
            "Review installation",
            "en_US.UTF-8   us keyboard",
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
        b"\rda_DK\rdanish\rcopen\r\ra5fixture\t\t\tMira West\rtestbox\rsecret-dummy\rsecret-dummy\rwrong\r\x1b[21~",
        "preview complete");
    assert!(text.contains("Finish preview"));
    assert!(text.contains("Mira West"));
    assert!(text.contains("testbox"));
    assert!(text.contains("da_DK.UTF-8   dk keyboard"));
    assert!(text.contains("Europe/Copenhagen"));
    assert!(!text.contains("secret-dummy"));
}

#[test]
fn compact_preview_recovers_from_typos_blank_and_mismatched_passwords() {
    let text = Preview::new(60, 18).finish(
        b"\rda_XK\r\x1b[D\x7fD\rxxinvalid\r\x15us\rUTC\r\ra5fixture\r\r   \r\x15first-sample\rother-sample\rfirst-sample\rfirst-sample\r\x1b[21~",
        "preview complete");
    assert!(text.contains("No matches"));
    assert!(text.contains("Spaces alone"));
    assert!(text.contains("Passwords did not match"));
    assert!(!text.contains("sample"));
    assert!(text.contains("da_DK.UTF-8   us keyboard"));
    assert!(text.contains("F10"));
}

#[test]
fn resize_preserves_answers_masks_and_confirmation() {
    let mut p = Preview::new(80, 24);
    p.send(b"\r\ra5fixture\rxmarkx");
    p.expect("******");
    resize(&p.tty, 45, 16);
    p.expect("Resize to 60 x 18");
    p.send(b"z");
    // All keys while undersized must be consumed before enlarging the tty.
    p.expect("\x1b[?25l");
    resize(&p.tty, 60, 18);
    p.expect("US keyboard. Your password");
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
    p.send(b"\x1b[21~\r\ra5fixture\rx\rx\r\r\r");
    p.expect("Finish preview");
    let text = p.finish(b"\x03", "Cancelled");
    assert!(!text.contains("preview complete"));
}

#[test]
fn escape_cancels() {
    Preview::new(80, 24).finish(b"\x1b", "Cancelled");
}
