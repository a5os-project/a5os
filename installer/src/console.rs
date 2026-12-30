//! Size the transient installer's tty1 only. Leave preview terminals alone.
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const TTY: &str = "/dev/tty1";
const SETFONT: &str = "/usr/bin/setfont";
const LOADKEYS: &str = "/usr/bin/loadkeys";
const KEYMAPS: &str = "/usr/lib/a5os-installer/keymaps";

const SIZES: &str = "/usr/lib/a5os-installer/fonts";

// Cell sizes that fonts.py ships, largest first.
const FONTS: &[(u16, u16)] = &[
    (64, 118),
    (48, 89),
    (40, 74),
    (32, 59),
    (28, 51),
    (24, 43),
    (20, 36),
    (16, 32),
    (14, 28),
    (12, 24),
    (11, 22),
    (10, 20),
    (10, 18),
    (8, 16),
    (6, 12),
];

// Text takes the same share of every screen, about as much as a desktop
// would. The wizard sits in the middle with room around it. Only a low
// resolution gives up that room, because smaller text is hard to read.
fn comfortable(w: u16, h: u16, width: u16, height: u16) -> bool {
    let (cols, rows) = if h > 16 { (100, 44) } else { (80, 25) };
    width / w >= cols && height / h >= rows
}

// Try smaller fonts if one is absent or fbcon rejects tall glyphs.
fn fit_framebuffer(size: &str, mut load: impl FnMut(&str) -> bool) {
    let Some((width, height)) = size.trim().split_once(',') else {
        return;
    };
    let (Ok(width), Ok(height)) = (width.parse::<u16>(), height.parse::<u16>()) else {
        return;
    };
    for &(w, h) in FONTS {
        if comfortable(w, h, width, height) && load(&format!("{w}x{h}")) {
            break;
        }
    }
}

// tty1 has 16 colors, by default the harsh ones of a PC from 1987. Use the
// warm white and the orange of the A5OS wordmark with matching greys. Tabs need
// the low intensity slot 3 as well, since backgrounds have no bright colors.
// Slots C, E, D and 1 are the lightning at the end and the metal it heats.
const PALETTE: &str = "\x1b]P3ff9566\x1b]PBff9566\x1b]PFfff5ec\x1b]P7b8aea6\x1b]P85c544e\x1b]P9ff6b6b\x1b]PA8fd694\x1b]PC6f9bff\x1b]PEcfe0ff\x1b]PDffe680\x1b]P1a8431a";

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
    let _ = write!(out, "A5OS\r\x1b%G{PALETTE}").and_then(|_| out.flush());
    fit_framebuffer(&size, |font| {
        let path = format!("{SIZES}/{font}.psf");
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
            ("640,480", "8x16"),
            ("800,600", "8x16"),
            ("1024,768", "8x16"),
            ("1280,720\n", "8x16"),
            ("1280,800", "10x18"),
            ("1600,900", "10x20"),
            ("1920,1080", "12x24"),
            ("1080,1920", "10x20"),
            ("2256,1504", "16x32"),
            ("2560,1440", "16x32"),
            ("3440,1440", "16x32"),
            ("2880,1800", "20x36"),
            ("3840,2160", "24x43"),
            ("5120,2880", "32x59"),
            ("7680,4320", "48x89"),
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
            name == "8x16"
        });
        assert_eq!(attempts, ["12x24", "11x22", "10x20", "10x18", "8x16"]);
    }

    #[test]
    fn every_size_is_built_for_the_image() {
        let source = include_str!("../fonts.py");
        for (w, h) in FONTS {
            assert!(source.contains(&format!("'{w}x{h}': '")), "{w}x{h}");
        }
    }
}
