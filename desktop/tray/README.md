# A5OS Tray

The Rust host in `a5os-apps` owns `org.kde.StatusNotifierWatcher` on the
session bus. It tracks application lifetimes, converts ARGB images, resolves
icon paths, reads DBusMenu layouts and forwards input to the owning client.
It accepts a service name, an object path or a combined address.

The [GNOME Shell extension](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/tray@a5os/)
starts the host and communicates over private pipes. Shell draws individual
panel buttons beside Control Center and provides menu focus and input.
Mutter supplies the actors for legacy XEmbed icons. Disabling the extension
removes its buttons and stops the host.

Hold **Alt** over the top bar to see hidden icons. **Alt+drag** sideways
to reorder or down past the bar to hide. Press **Escape** to cancel.
**Alt+click** to hide or restore and **Alt+right-click** to collapse a tray
app behind the chevron or bring it back. Order and visibility are saved
per account by StatusNotifier Id or legacy XEmbed window class. Instances
sharing an identifier share a preference. Apps without a stable identifier
keep their default behavior. Collapsed apps appear when they request
attention. Passive apps remain hidden. Turning off Top Bar restores the
standard tray layout without clearing preferences. When the tray runs out
of room, the chevron cycles through the remaining icons. Temporary overflow
never changes the saved layout.

The top bar runs the same executable with `--camera-clients` or
`--microphone-clients` when you open a recording indicator. Each invocation
reads one local PipeWire graph snapshot, follows active device links and
returns a JSON list of application names. It does not start the tray watcher
or save the graph. The names come from client metadata and may be incomplete.

With keyboard focus on a tray icon, hold **Alt** and press **Left** or
**Right** to move it, **H** to hide or show it, or **C** to collapse or
expand it. With focus on Control Center, use **Alt+Up** or **Alt+Down**
to select a system indicator, then move it or toggle visibility.

Debian's `gnome-shell-extension-appindicator` does the same job. Install only
one of them. Only one program can own the bus name that apps register with.

Run from the repository root with GNOME Shell 51, XWayland, Python D-Bus,
PyGObject, GTK 3 and libayatana-appindicator3 installed.

```sh
cargo test --locked --manifest-path desktop/tray/Cargo.toml
cargo build --locked --release --manifest-path desktop/tray/Cargo.toml
bash tests/tray/check.sh
```

The test uses temporary homes and a private bus. Captures go to `dist/tray`.
Set `A5OS_TRAY` to test an extracted package binary.
