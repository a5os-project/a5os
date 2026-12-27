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

/// Shell orders windows by recent use. Keep the same targets under the
/// pointer as focus changes, appending only newly opened applications.
pub fn stabilize(running: &mut [String], previous: &[String]) {
    if running == previous {
        return;
    }
    let positions: std::collections::HashMap<_, _> =
        previous.iter().enumerate().map(|(i, id)| (id, i)).collect();
    running.sort_by_key(|id| positions.get(id).copied().unwrap_or(usize::MAX));
}

pub const PAD: i32 = 6;
pub const FRAME: i32 = 12;
pub const GAP: i32 = 2;
/// One hairline, 3 px of margin on each side, and one extra box gap.
pub const DIVIDER: i32 = 7 + GAP;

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
    fn focus_does_not_move_targets() {
        let previous = ["terminal", "files", "editor"].map(String::from);
        let mut running = ["editor", "files", "terminal"].map(String::from);
        stabilize(&mut running, &previous);
        assert_eq!(running, previous);
        let mut changed = ["browser", "editor", "player", "terminal"].map(String::from);
        stabilize(&mut changed, &previous);
        assert_eq!(changed, ["terminal", "editor", "browser", "player"]);
    }

    #[test]
    fn adapt_to_short_screens() {
        assert_eq!(icon_size(0, 800, 128), 44);
        assert_eq!(icon_size(6, 800, 32), 32);
        assert_eq!(icon_size(10, 512, 44), 36);
        assert_eq!(icon_size(80, 480, 44), 16);
    }
}
