// Exercise an actual PTY. The process receives no production mode flags.
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

fn preview(cols: u16, rows: u16, keys: &[u8]) -> String {
    let mut child = Command::new("timeout")
        .args([
            "15s",
            "script",
            "-qec",
            &format!("stty rows {rows} cols {cols}; exec \"$WIZARD\" --preview"),
            "/dev/null",
        ])
        .env("WIZARD", env!("CARGO_BIN_EXE_a5os-installer"))
        .env("TERM", "linux")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    // Wait until the wizard has taken over the terminal and disabled echo.
    let mut result = Vec::new();
    output.read_until(b'\x1b', &mut result).unwrap();
    child.stdin.take().unwrap().write_all(keys).unwrap();
    output.read_to_end(&mut result).unwrap();
    assert!(child.wait().unwrap().success());
    String::from_utf8(result).unwrap()
}

#[test]
fn preview_requires_exact_confirmation_and_masks_input() {
    let text = preview(
        80,
        24,
        b"\r\rda_DK\rdk\rEurope/Copenhagen\ra5fixture\r\r\r\
          secret-dummy\rsecret-dummy\rwrong\rERASE /dev/vda\r",
    );
    assert!(text.contains("PREVIEW"));
    assert!(text.contains("the exact phrase"));
    assert!(text.contains("preview complete"));
    assert!(!text.contains("secret-dummy"));
}

#[test]
fn compact_preview_recovers_from_typos_and_password_mismatch() {
    // Fix da_XK with Left, Backspace and insert. Clear an invalid keyboard code.
    let text = preview(
        60,
        18,
        b"\r\rda_XK\r\x1b[D\x7fD\rxxinvalid\r\x15\r\ra5fixture\r\r\r\
          first-sample\rother-sample\rfirst-sample\rfirst-sample\rERASE /dev/vda\r",
    );
    assert!(text.contains("Unknown locale"));
    assert!(text.contains("Unknown layout"));
    assert!(text.contains("Passwords did not match"));
    assert!(!text.contains("sample"));
    assert!(text.contains("da_DK.UTF-8   us keyboard"));
    assert!(text.contains("Unencrypted"));
    assert!(text.contains("Type ERASE /dev/vda to confirm"));
    assert!(text.contains("preview complete"));
}

#[test]
fn undersized_terminal_blocks_input_and_allows_cancellation() {
    let text = preview(59, 17, b"\r\r\x03");
    assert!(text.contains("Resize to 60 x 18"));
    assert!(!text.contains("Choose a disk"));
    assert!(text.contains("Cancelled"));
}

#[test]
fn escape_cancels() {
    assert!(preview(80, 24, b"\x1b").contains("Cancelled"));
}
