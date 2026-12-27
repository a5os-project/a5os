# A5OS Tiling

[tiling@a5os](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/tiling@a5os/)
uses GNOME Shell 51 and Mutter directly. Ordinary windows start floating.
Drag a titlebar or use Super + left drag to see a labelled outline with the
destination size in logical pixels. Release at a side for half the work area,
at a corner for a quarter, at the top to fill the work area, or at the bottom
for the lower half. Facing tiles can change the split point. Escape cancels.
Dragging a tile away from the edges restores its floating size. Resizing by
hand makes the result a floating window.

| Shortcut | Action |
| --- | --- |
| Super + arrow | Focus the closest window in that direction, including across monitors |
| Super + Shift + arrow | Exchange positions and sizes while keeping focus |
| Super + J | Split the active window and its most recent neighbor, then rotate their split |
| Super + L | Switch between columns and nested splits on the current workspace, separately on each display |
| Super + T | Tile the active window or restore its saved floating rectangle |
| Super + P | Center the window at its floating size within a tile, or fill that tile again |
| Super + O | Center a floating pop-out on all workspaces, or return it to its previous position |
| Super + − or = | Shrink or grow width by 100 logical pixels |
| Super + Shift + − or = | Shrink or grow height by 100 logical pixels |
| Super + Shift + Backspace | Toggle gaps while retaining their configured size |

These bindings follow Omarchy's [tiling-v2.conf](https://github.com/basecamp/omarchy/blob/f4378f0de5b44d331ee943746a97872b718a6c18/default/hypr/bindings/tiling-v2.conf)
and [utilities.conf](https://github.com/basecamp/omarchy/blob/f4378f0de5b44d331ee943746a97872b718a6c18/default/hypr/bindings/utilities.conf).
Resize uses physical keycodes 20 and 21, the US minus and equals positions.
Columns fit inside Mutter's work area. Hyprland's scrolling viewport is
unavailable here. Super + L arranges the current windows on demand. Newly
opened windows stay floating until tiled. A split that would violate a
client's minimum size leaves the existing arrangement in place.

## Session integration

Enable `tiling@a5os` in the Ubuntu user session, omit Ubuntu Tiling Assistant
and set Mutter's edge tiling default to false. Release the corresponding
stock shortcuts, including the lock, monitor and rotation bindings.
The extension leaves the user's own GNOME bindings and extension list alone.
It skips dialogs, the dock, Lumen and Quick Terminal. A per-window record
stores the floating frame and monitor, plus fractional tile edges. Work area
and gap changes recompute frames without polling. Disabling releases the
shortcuts, removes the preview and restores tracked floating frames where
the window is still movable. Pop-out removes only pins it added.

The [schema](../../packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.tiling.gschema.xml)
stores `gap-size` (integer, 0 to 48, default 12) and `gaps-enabled` (boolean,
default true). For example, to set 16 logical pixels for your account, run
`gsettings set org.a5os.tiling gap-size 16`. These settings persist. Tile
geometry and the per-workspace layout selection live in the Shell process.

## Verification

Run from the repository root on Ubuntu Desktop 26.10.

```sh
gjs -m tests/tiling/layout.js
agent-job bash tests/tiling/session.sh
```

The second command also runs the geometry checks. Supply an optional output
directory to retain primary-monitor PNGs. The script stages the extension,
a test-only observer and its own schema in a temporary home. It runs a
private D-Bus session, headless GNOME Shell and two virtual Wayland monitors.
GTK test windows receive real Mutter keyboard and pointer input through the
repository's Lumen test helpers. Assertions compare actual frame rectangles,
focus, pin state and preview text. The harness releases conflicting stock
shortcuts only inside its temporary profile. Test the generated Ubuntu mode
and real hardware separately.
