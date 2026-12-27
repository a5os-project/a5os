# Horizon window switcher

Hold **Alt** and tap **Tab** to move through windows in recent-use order.
**Shift+Tab** reverses direction while Alt is down. The left and right
arrows also move the selection. Release Alt to focus the selected window,
including a minimized one. **Escape** cancels. A quick tap switches without
waiting for the preview strip to appear.

The strip follows the focused display and includes windows on every
display that belong to the current workspace. A checkmark and accent outline
identify the selection. Each card pairs the window title with its application.
Long titles keep both ends visible. ATK exposes the full title, application
name and selection state.

Shell controls the modal grab, delayed reveal, pointer selection and dismissal.
Quick taps skip card creation. On reveal the strip fits whole cards and loads
icons and live Mutter clones as they enter view. Scrolling snaps to the
selection, including when you reverse direction. The extension saves no
screenshots.

## Integration

Enable `switcher@a5os` in the desktop session. On GNOME Shell 51 it
handles `switch-windows` and `switch-windows-backward` in normal mode.
The session supplies the actual accelerators. The extension leaves the
application switcher and workspace bindings alone. It never writes
preferences. Disabling restores both GNOME window handlers, which follow
the account's GNOME window switcher preferences.

## Check the interaction

Run from the root of the source tree on Ubuntu Desktop 26.10.

```sh
agent-job bash tests/switcher/session.sh
```

The test stages the extension and a test-only observer in temporary XDG
directories. It runs headless GNOME Shell with private D-Bus and AT-SPI,
a keyfile settings backend and software rendering. It uses the Lumen input
helper to drive GTK fixtures on 1440 × 900 and 800 × 600 virtual displays.
The observer reports actual focus, selection, accessible names, list bounds
and workspace membership. The test checks a live title change, rapid cycling
through eleven windows, closing a visible neighbour, moving a window to
another workspace, removing a display and restoring both stock handlers.
Captures in `dist/switcher/` include `switcher.png`, `narrow.png`,
`long-title.png` and `crowded.png`.

The quick-tap check counts card creation and times the interval from sending
Alt to the Shell focus change. The interval includes synthetic D-Bus input
and excludes display latency.

Check screen reader announcements, fractional scaling and GPU performance
separately on a suitable test desktop.
