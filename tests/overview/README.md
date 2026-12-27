# A5OS Workspace Overview

Press **Super+Alt+Up** or click the top-left Activities button. A dot
beside the workspace name marks the current workspace. A single outline
follows the selected workspace or window. The footer shows its window
count or the selected window title. In high contrast, the backdrop turns black and a yellow
outline marks a valid drop target.

- Click a workspace to switch or a window to focus it. Drag a window to
  another workspace to move it and keep the overview open. The footer
  names the destination before you release the button.
- Use the arrow keys to select a workspace and **Tab** or **Shift+Tab** to
  cycle its windows. **Enter** opens the selection. **Shift+arrow** moves a
  selected window. It stays selected after a move, so you can move it again
  or press **Enter** to focus it. Press a workspace number to go there directly.
- **Escape** cancels a drag. Dropping outside the grid or back on the
  original workspace has no effect. **Escape** outside a drag closes the view.

The GNOME Shell 51 extension uses live Clutter clones. The previews arrange
windows so overlapping windows remain selectable. They show movable windows
on up to five workspaces around the current one. Sticky windows, including
secondary-display windows when Mutter limits workspaces to the primary
monitor, stay out of the grid. A drop changes only the workspace. A change to
the displays, workspace count or session mode dismisses the view.

Enable `overview@a5os` in the Ubuntu user session, install the
`org.a5os.overview` schema and release the stock
`org.gnome.shell.keybindings shift-overview-up` accelerator in the session
defaults. The extension registers `a5os-workspace-overview` only in normal
desktop mode. Disabling it removes that binding and restores the original
Activities click. It leaves the user's settings and Lumen's Super key alone.

## Verification

Run `agent-job bash tests/overview/check.sh` from the repository root on
Ubuntu Desktop 26.10. The script stages the extension, schema, top bar and
test observer in a private home with temporary settings, private D-Bus
addresses and a headless Wayland compositor. It needs the GNOME desktop
test dependencies, including GTK 4 PyGObject, GdkPixbuf and gdctl.

The driver checks real GTK window focus, workspace and monitor identity,
live repaint, clone reuse, repeated keyboard moves, resizing another window
during a drag, cancellation, title changes, high contrast, extension disable
and restoration, and display changes. It saves captures under
`dist/overview/`. Frame times run from submitting the final key of the
shortcut to the first nontransparent overview paint. Software-rendered
virtual outputs do not measure physical input or display latency.
