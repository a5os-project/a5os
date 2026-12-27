// Exercise an actual PTY. The process receives no production mode flags.
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

fn preview(keys: &[u8]) -> String {
    let mut child = Command::new("timeout")
        .args([
            "15s",
            "script",
            "-qec",
            "stty rows 24 cols 80; exec \"$WIZARD\"",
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
    output.read_until(b'/', &mut result).unwrap();
    child.stdin.take().unwrap().write_all(keys).unwrap();
    output.read_to_end(&mut result).unwrap();
    assert!(child.wait().unwrap().success());
    String::from_utf8(result).unwrap()
}

#[test]
fn preview_requires_exact_confirmation_and_masks_input() {
    let text=preview(b"\r\rda_DK\rdk\rEurope/Copenhagen\ra5fixture\r\r\rsecret-dummy\rsecret-dummy\rwrong\rERASE /dev/vda\r");
    assert!(text.contains("PREVIEW"));
    assert!(text.contains("the exact phrase"));
    assert!(text.contains("preview complete"));
    assert!(!text.contains("secret-dummy"));
}

#[test]
fn escape_cancels() {
    assert!(preview(b"\x1b").contains("Cancelled"));
}
