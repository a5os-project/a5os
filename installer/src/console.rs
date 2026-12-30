//! Size the transient installer's tty1 only. Leave preview terminals alone.
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const TTY: &str = "/dev/tty1";
const SETFONT: &str = "/usr/bin/setfont";
const LOADKEYS: &str = "/usr/bin/loadkeys";
const KEYMAPS: &str = "/usr/lib/a5os-installer/keymaps";

// console-setup-linux filenames put height before width. Start with the
// largest font that fits the wizard. Fall back to smaller bitmaps if a
// font is absent or fbcon rejects tall glyphs.
const FONTS: &[(u16, u16, &str)] = &[
    (64, 118, "DejaVu118x64"),
    (48, 89, "DejaVu89x48"),
    (40, 74, "DejaVu74x40"),
    (32, 59, "DejaVu59x32"),
    (28, 51, "DejaVu51x28"),
    (24, 43, "DejaVu43x24"),
    (20, 36, "DejaVu36x20"),
    (16, 32, "TerminusBold32x16"),
    (14, 28, "TerminusBold28x14"),
    (12, 24, "TerminusBold24x12"),
    (10, 20, "TerminusBold20x10"),
    (8, 16, "TerminusBold16"),
    (6, 12, "Terminus12x6"),
];

fn fit_framebuffer(size: &str, mut load: impl FnMut(&str) -> bool) {
    let Some((width, height)) = size.trim().split_once(',') else {
        return;
    };
    let (Ok(width), Ok(height)) = (width.parse::<u16>(), height.parse::<u16>()) else {
        return;
    };
    for &(w, h, font) in FONTS {
        // Leave room for the wide layout on larger screens. On a small
        // display, keep the text readable even if it costs the margins.
        let min_columns = if w <= 12 { 80 } else { 88 };
        if width / w >= min_columns && height / h >= 25 && load(font) {
            break;
        }
    }
}

// A normal --preview in a terminal must leave the user's console alone.
pub fn preview_boot() -> bool {
    fs::read_to_string("/proc/cmdline").is_ok_and(|s| {
        s.split_ascii_whitespace()
            .any(|arg| arg == "a5os.preview=1")
    })
}

pub fn fit() {
    if !Path::new(SETFONT).is_file()
        || !["/proc/self/fd/0", "/proc/self/fd/1"]
            .iter()
            .all(|fd| fs::read_link(fd).is_ok_and(|path| path == Path::new(TTY)))
    {
        return;
    }
    let Ok(size) = fs::read_to_string("/sys/class/graphics/fb0/virtual_size") else {
        return;
    };
    // On quiet boots fbcon may defer takeover until tty1 receives text.
    let mut out = io::stdout().lock();
    // Enable UTF-8 here as we mask the live image's console-setup rule.
    // tty1 uses the 16-colour Linux palette. Set both yellow slots to
    // A5OS orange, including the low intensity background used by tabs.
    let _ = out
        .write_all(b"A5OS\r\x1b%G\x1b]P3ff8855\x1b]PBff8855")
        .and_then(|_| out.flush());
    fit_framebuffer(&size, |font| {
        let path = format!("/usr/share/consolefonts/Lat15-{font}.psf.gz");
        Path::new(&path).is_file()
            && Command::new(SETFONT)
                .args(["-C", TTY, &path])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success())
            // The virtual framebuffer can include off-screen pixels.
            && crossterm::terminal::size().is_ok_and(|(cols, rows)| cols >= 80 && rows >= 25)
    });
}

// stage.sh ships a console map for each layout that can type every login and
// password character, next to a list of those that need a dead key. Anything
// else keeps the US map the service loaded. Only the dedicated console calls
// this. A terminal preview has its own keys.
pub fn keymap(layout: &str) -> Option<String> {
    let safe = !layout.is_empty()
        && layout
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b));
    if safe
        && let Ok(dead) = fs::read_to_string(format!("{KEYMAPS}/{layout}.dead"))
        && load_map(&format!("{KEYMAPS}/{layout}.kmap"))
    {
        return Some(dead.trim().to_owned());
    }
    // Undo an earlier choice so that the screen's advice stays accurate.
    load_map(&format!("{KEYMAPS}/us.kmap"));
    None
}

fn load_map(path: &str) -> bool {
    Path::new(path).is_file()
        && Command::new(LOADKEYS)
            .args(["--quiet", path])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_to_common_framebuffers() {
        for (size, expected) in [
            ("640,480", "TerminusBold16"),
            ("800,600", "TerminusBold20x10"),
            ("1024,768", "TerminusBold24x12"),
            ("1280,720\n", "TerminusBold28x14"),
            ("1280,800", "TerminusBold28x14"),
            ("1600,900", "TerminusBold32x16"),
            ("1920,1080", "DejaVu36x20"),
            ("1080,1920", "TerminusBold24x12"),
            ("2560,1440", "DejaVu51x28"),
            ("3440,1440", "DejaVu51x28"),
            ("3840,2160", "DejaVu74x40"),
            ("5120,2880", "DejaVu89x48"),
            ("7680,4320", "DejaVu118x64"),
        ] {
            let mut selected = None;
            fit_framebuffer(size, |name| {
                selected = Some(name.to_string());
                true
            });
            assert_eq!(selected.as_deref(), Some(expected), "{size}");
        }
    }

    #[test]
    fn skip_unsafe_sizes_and_try_smaller_fonts_on_failure() {
        for size in ["", "1920x1080", "0,0", "640,200", "2560,-1440"] {
            fit_framebuffer(size, |_| panic!("unexpected font for {size}"));
        }
        let mut attempts = Vec::new();
        fit_framebuffer("1920,1080", |name| {
            attempts.push(name.to_string());
            name == "TerminusBold28x14"
        });
        assert_eq!(
            attempts,
            ["DejaVu36x20", "TerminusBold32x16", "TerminusBold28x14"]
        );
    }
}
