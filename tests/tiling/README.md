# A5OS Tiling

[tiling@a5os](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/tiling@a5os/)
uses GNOME Shell 51 and Mutter directly. Ordinary windows start floating.
The focused window has a two-pixel border in the desktop accent color.
The border follows moves and resizes, disappears in fullscreen and switches
to black and white in high contrast. In **Settings → Workspaces → Focus
Border**, choose a width from 0 (off) to 4 logical pixels, show the border
when maximized, or turn off the short fade. Reduced motion and high contrast
also suppress the fade. Shell estimates rounded corners from client shadows
because Wayland clients do not report an exact corner radius.

## Arrange windows

Drag a title bar or use Super + left drag to see the destination outline.
Release at a side for half the work area, at a corner for a quarter,
at the top to fill the work area, or at the bottom
for the lower half. The outline follows the nearest facing divider, even
when several tiles share it. Enable **Show Snap Dimensions** to see sizes
in logical pixels. A narrow outline drops the shortcut hint first.

Drag a tile into the center of another and release when **Swap** appears.
Elsewhere in the interior, dropping a tile restores its floating size under
the pointer. Drag the gap between two tiles to resize them together.
Super + right drag resizes a single window and leaves it floating.
Press Escape before releasing to cancel a drag or resize.

| Shortcut | Action |
| --- | --- |
| Super + arrow | Focus the closest window in that direction, including across monitors |
| Super + Shift + arrow | Move a floating window 64 logical pixels, swap tiles or put a lone tile in that half of the display |
| Super + Ctrl + Shift + arrow | Move to the adjacent display, keeping the window tiled if possible |
| Super + J | Split the active window and its most recent neighbor, then rotate their split |
| Super + L | Switch between columns and nested splits on the current workspace, separately on each display |
| Super + Shift + L | Cycle all seven layouts |
| Super + U | Undo the previous move, resize, swap or layout change on this workspace |
| Super + R | Resize with arrows in 25-pixel steps, or 5 with Shift. Enter accepts and Escape cancels |
| Super + Z | Zoom a tile or restore it. Super + arrow changes the zoomed tile |
| Super + Shift + S | Hide or recall one scratchpad window per workspace |
| Super + Ctrl + S | Release the scratchpad slot |
| Super + T | Tile the active window or restore its saved floating rectangle |
| Super + P | Center the window at its floating size within a tile, or fill that tile again |
| Super + O | Center a floating pop-out on all workspaces, or return it to its previous position |
| Super + − or = | Shrink or grow width by 100 logical pixels |
| Super + Shift + − or = | Shrink or grow height by 100 logical pixels |
| Super + Shift + Backspace | Toggle gaps while retaining their configured size |

These bindings follow Omarchy's [tiling-v2.conf](https://github.com/basecamp/omarchy/blob/f4378f0de5b44d331ee943746a97872b718a6c18/default/hypr/bindings/tiling-v2.conf)
and [utilities.conf](https://github.com/basecamp/omarchy/blob/f4378f0de5b44d331ee943746a97872b718a6c18/default/hypr/bindings/utilities.conf).
Directional focus prefers the nearest facing edge. A tall neighbor can
have its center far away and still be the next window. When swapping a
centered window, the other app gets the whole tile.

The 100-pixel resize shortcuts use physical keycodes 20 and 21, the US
minus and equals positions. They move the shared divider and all tiles
attached to it. Minimized,
maximized and fullscreen neighbors pick up changes to gaps and dividers
when they return. In a grid, the two rows can have different column widths.
If a split, resize or swap would make a tile too small for its app, the
layout stays as it was. A pop-out that outgrows its tile returns as a
floating window.

## Layouts and automatic tiling

In **Settings → Workspaces → Window Tiling**, choose a default layout.
The preview changes with the selection, and existing tiles rearrange.
Super + Shift + L cycles through Nested Splits, Columns, Master and Stack,
Centered Master, Three Columns, Monocle and Scrolling Columns. The cycle
skips layouts that cannot fit the apps on all displays. Monocle stacks
windows in the same space. Scrolling Columns shows one to three
columns depending on the available width and application minimum sizes.
Super + Left and Right move through either layout. Scrolling temporarily
minimizes offscreen columns and restores them as they come into view.
Closing the last column keeps its neighbor in view.

Select workspace numbers under **Automatic Tiling** to arrange eligible
windows there and tile new ones. Moving a window to an automatic workspace
adds it to that layout. Moving a tile to a manual workspace restores its
floating size. Use **Floating Apps** to exempt an app by
desktop ID or window class. You can still tile it by hand. **Smart Gaps**
removes the margin from a tile occupying the entire work area.

When a tile closes, adjacent tiles expand into its space if they can cover
the vacated edge. Adding another tile can recover the old split while its
neighbors remain in place. Shell remembers up to 12 splits per display
and workspace and keeps up to 12 undo snapshots per workspace. Reconnecting
a monitor on the same connector restores its tracked tiles and recalculates
their frames at the current scale. Display changes clear undo history.

## Session integration

Enable `tiling@a5os` in the A5OS session, omit other tiling extensions
and set Mutter's edge tiling default to false. Release the corresponding
stock shortcuts, including the lock, monitor and rotation bindings.
The extension leaves the user's own GNOME bindings and extension list alone.
It skips dialogs, the dock, Lumen and Quick Terminal. A per-window record
stores the floating frame and monitor, plus fractional tile edges. Work area
and gap changes recompute frames without polling. Disabling releases the
shortcuts, removes the border and preview and restores floating frames where
the window is still movable. Pop-out removes only pins it added.

The [schema](../../packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.tiling.gschema.xml)
stores `gap-size` (integer, 0 to 48, default 12) and `gaps-enabled` (boolean,
default true). For example, to set 16 logical pixels for your account, run
`gsettings set org.a5os.tiling gap-size 16`. Settings, including the default
layout and automatic workspace list, persist across logins. Individual
splits, layout overrides, undo history and scratchpads last for this session,
including across screen locks. Moving a window between workspaces clears
undo history on both affected workspaces.

The [Rust library](../../desktop/tiling/src/lib.rs) computes layouts, split
rotation, divider moves, focus, snapping and floating frame geometry.
Shell handles grabs, window eligibility and client minimum sizes.
The [focus border and snap preview](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/tiling@a5os/indicators.js)
use the window's visible frame, excluding client shadows. The
[GJS bridge](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/tiling@a5os/layout.js)
passes numbers through GObject Introspection in process. Interior pointer
motion checks neighboring tiles only for a possible swap. Split and resize
results identify only the clients whose frames need updating.

The architecture-specific `a5os-apps` package supplies `liba5os_tiling.so`
and `A5Tiling-1.0.typelib`. The [staging helper](../../desktop/tiling/stage.sh)
uses `gi-compile-repository` from `libglib2.0-dev-bin` at build time.
Keep the [introspection declarations](../../desktop/tiling/A5Tiling-1.0.gir)
and [Rust ABI](../../desktop/tiling/src/ffi.rs) in sync.

## Verification

Run from the repository root on Debian 14 with GNOME.

```sh
agent-job cargo test --locked --manifest-path desktop/Cargo.toml -p a5os-tiling
agent-job bash tests/tiling/session.sh --geometry
agent-job bash tests/tiling/session.sh
```

The script stages the release library and typelib in a temporary tree for
the GJS geometry checks. Omit `--geometry` to continue into the session
test. Supply an optional output directory to retain primary-monitor PNGs.
The script stages the extension, a test-only observer and its own schema
in a temporary home. It runs a private D-Bus session, headless GNOME Shell
and two virtual Wayland monitors.
GTK test windows receive real Mutter keyboard and pointer input through the
repository's Lumen test helpers. Assertions compare actual frame rectangles,
focus, pin state, preview text and outline geometry. Pixel checks verify
the border width on all four sides and a live accent change. Tests also
cover drag cancellation, keyboard movement, divider changes, automatic
tiling, all seven layouts, workspace transfers, monitor reconnection and
125% scaling. A private observer switches Shell into and out of lock mode
to test extension teardown and recovery without authenticating. The harness
releases conflicting stock shortcuts only inside its temporary profile.
The Rust tests exercise 4,096 generated layouts and 32,768 edits.
See [input timing and frame pacing](performance.md) for the separate
benchmark and its limits. Test the A5OS mode and real hardware separately.
