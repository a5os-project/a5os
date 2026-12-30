# Horizon window switcher

Hold **Alt** and tap **Tab** to move through windows in recent-use order.
**Shift+Tab** reverses direction while Alt is down. Use **Left** and **Right**
to step through cards or **Up** and **Down** to move between rows. **Page Up**
and **Page Down** jump by a screenful. **Home** and **End** jump to the first
and last windows. The keypad navigation keys and vertical mouse wheel
also work. Release Alt or click a preview to focus that window. If every
window is minimized, Alt+Tab restores the most recently used one.
**Escape** cancels. A quick tap skips the grid.

The [live grid](../../artwork/previews/switcher.png) follows the focused
display and includes windows on every display that belong to the current
workspace. Each preview has a single line for its icon and title. Long
titles keep both ends visible. An accent outline and check mark identify
the selection. High contrast uses a solid backdrop and reverses the selected
card's colors. ATK exposes the full title, application name and selection.

The grid fits whole rows to the screen. If more windows are open, a counter
shows the current position and the grid scrolls with the selection. Only
visible rows hold icons and live Mutter clones, up to eight columns by five
rows. Shell manages the modal grab, delayed reveal and dismissal. Quick taps
skip card creation. The extension saves no screenshots.

## Integration

The [Rust library](../../desktop/switcher/src/lib.rs) runs inside GNOME Shell.
It orders windows by recent use, collapses duplicate parent windows, chooses
the initial selection and handles cycling, keypad navigation, right-to-left
arrows and paging. It also sizes the grid, fits live previews and chooses
the range of rows to display.

The [GJS extension](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/switcher@a5os/extension.js)
resolves attached dialogs and filters windows on the current workspace.
It passes window sequence numbers, dimensions and input values through
GObject Introspection. Window objects, titles and textures stay in Shell.
Shell owns the input grab, accessibility and actor lifetimes. When windows
close, Shell updates the selection immediately and rebuilds the visible
rows once before the next frame.

The `a5os-apps` package supplies `liba5os_switcher.so` and
`A5Switcher-1.0.typelib`. The [staging helper](../../desktop/switcher/stage.sh)
compiles the [introspection declarations](../../desktop/switcher/A5Switcher-1.0.gir)
with `gi-compile-repository`. Keep them in sync with the
[Rust exports](../../desktop/switcher/src/ffi.rs).

Enable `switcher@a5os` in the desktop session. On GNOME Shell 51 it
handles `switch-windows` and `switch-windows-backward` in normal mode.
The session supplies the actual accelerators. The extension leaves the
application switcher and workspace bindings alone. It never writes
preferences. Disabling restores both GNOME window handlers, which follow
the account's GNOME window switcher preferences.

## Check the interaction

Run from the root of the source tree on Debian 14 with GNOME.

```sh
agent-job cargo test --locked --manifest-path desktop/Cargo.toml -p a5os-switcher
agent-job bash tests/switcher/session.sh
```

The session test builds and stages the release library and typelib, checks
the GJS bindings, then loads the extension and a test-only observer in
temporary XDG directories. It runs headless GNOME Shell with private
D-Bus and AT-SPI, a keyfile settings backend and software rendering. The
Lumen input helper drives GTK fixtures on 1440 × 900 and 800 × 600 virtual
displays.
The test checks keyboard, keypad, wheel and pointer input, including a
click during dismissal. It exercises accessible names, live theme changes,
a window changing size and title, minimized windows, workspace changes,
display removal and restoration of both stock handlers. It also checks
20 windows at once on the larger display, 200% text and paging on the
smaller one, and closing 16 windows together. Captures in `dist/switcher/`
include `grid.png`, `twenty.png`, `large-text.png` and `overflow.png`.

The quick-tap check counts card creation and times the interval from sending
Alt to the Shell focus change. The interval includes synthetic D-Bus input
and excludes display latency.

Check screen reader announcements, fractional scaling and GPU performance
separately on a suitable test desktop.
