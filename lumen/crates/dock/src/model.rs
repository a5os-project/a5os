//! Keep the shell's complete favorites list, including apps on offline media.
pub const PINS: &str = "favorite-apps";

pub fn candidate(id: &str) -> bool {
    id.len() <= 255
        && id.len() > ".desktop".len()
        && id.ends_with(".desktop")
        && !id.contains(['/', '\\', ':'])
        && !id.chars().any(char::is_control)
        && !matches!(
            id,
            "io.github.lumen.Launcher.desktop" | "org.a5os.Dock.desktop" | "a5os-dock.desktop"
        )
}

/// Insert before the visible pin at the drop position. Resolve it by ID
/// because hidden or uninstalled favorites may have no corresponding tile.
pub fn pin(pins: &mut Vec<String>, id: &str, before: Option<&str>) {
    if before == Some(id) {
        return;
    }
    pins.retain(|p| p != id);
    let at = pins
        .iter()
        .position(|p| Some(p.as_str()) == before)
        .unwrap_or(pins.len());
    pins.insert(at, id.to_owned());
}

pub const PAD: i32 = 6;
pub const FRAME: i32 = 12;
pub const GAP: i32 = 2;

pub fn icon_size(count: usize, length: i32, setting: i32) -> i32 {
    let room = (length - FRAME + GAP) / count.max(1) as i32;
    (room - GAP - 2 * PAD).clamp(16, setting.clamp(16, 44))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reorder_in_both_directions_preserves_hidden_entries() {
        let mut ids = ["hidden", "a", "b", "c"].map(String::from).to_vec();
        pin(&mut ids, "a", Some("c"));
        assert_eq!(ids, ["hidden", "b", "a", "c"]);
        pin(&mut ids, "c", Some("b"));
        pin(&mut ids, "c", Some("c"));
        assert_eq!(ids, ["hidden", "c", "b", "a"]);
        pin(&mut ids, "c", None);
        pin(&mut ids, "d", None);
        assert_eq!(ids, ["hidden", "b", "a", "c", "d"]);
    }
    #[test]
    fn reject_paths_and_shell_surfaces() {
        for id in [
            "",
            ".desktop",
            "../file.desktop",
            "file:x.desktop",
            "a\n.desktop",
            "org.a5os.Dock.desktop",
            "io.github.lumen.Launcher.desktop",
            "a5os-dock.desktop",
        ] {
            assert!(!candidate(id));
        }
        assert!(candidate("chromium_chromium.desktop"));
    }
    #[test]
    fn adapt_to_short_screens() {
        assert_eq!(icon_size(0, 800, 128), 44);
        assert_eq!(icon_size(6, 800, 32), 32);
        assert_eq!(icon_size(10, 512, 44), 36);
        assert_eq!(icon_size(80, 480, 44), 16);
    }
}
