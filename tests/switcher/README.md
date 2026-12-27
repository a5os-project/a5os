# Horizon window switcher

Hold **Alt** and tap **Tab** to move through windows in recent-use order.
**Shift+Tab** reverses direction while Alt is down. The left and right
arrows also move the selection. Release Alt to focus the selected window,
including a minimized one. **Escape** cancels. A quick tap switches without
waiting for the preview strip to appear.

The strip follows the focused display and includes windows on every
display that belong to the current workspace. Shell controls the modal
grab, delayed reveal, scrolling, pointer selection and dismissal. Live
previews clone existing Mutter actors. No screenshots are saved by the
extension. Labels expose their full titles and selected state to ATK.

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
and workspace membership. The test removes the second display while the
switcher is open, moves and closes windows, and checks both stock handlers
after disabling during a grab. Full captures are saved in
`dist/switcher/switcher.png` and `dist/switcher/narrow.png`.

Check screen reader announcements, fractional scaling and GPU performance
separately on a suitable test desktop.
