# A5OS Dock

![A5OS Dock with the Text Editor context menu open](../../../artwork/previews/dock.png)

The dock runs as a native Rust and GTK4 application on the primary display.
Click an icon to open the app, switch back to its most recent window or minimize
the focused window. Middle-click to request a new window. Right-click for
**New Window**, **Pin to Dock** or **Unpin from Dock** and, for running apps,
**Quit**.

A dot means the app is running. A longer orange mark shows focus. A divider
separates favorites from other open apps. Their icons stay in place as you
switch windows. Hover over an icon to check its name and status.

Drag an installed app from Lumen or drag a dock icon to the insertion line.
Dropping over the running apps adds the pin at the end of your favorites.
The updated tile briefly lights up. Escape and off-dock drops cancel it. A small
plus sign marks the drop target when the dock is empty. Long lists shrink the
icons down to 16 px and then scroll. Lumen, the dock itself, Show Apps,
mounted volumes and Trash stay out of the list.

## How it runs

- [main.rs](src/main.rs) owns rendering, application lookup, menus, GTK drag
  and drop, GSettings and asynchronous D-Bus calls. [model.rs](src/model.rs)
  handles sizing, desktop IDs and ordering. The dock preserves unavailable
  favorites in the saved list. Only visible installed apps can become tiles.
- The [GNOME 51 bridge](../../../packages/a5os-desktop/usr/share/gnome-shell/extensions/dock@a5os/extension.js)
  starts the client through Mutter. GNOME Wayland requires Shell integration to
  place a non-focusable dock above windows and to control windows across
  workspaces. Only the supervised client gets dock placement. Shell hides the
  built-in overview dash while the native dock is mapped and restores it
  if the client exits. It retries short-lived failures up to three times.
- The bridge exports `org.a5os.Dock` at `/org/a5os/Dock` on
  `org.gnome.Shell`. `Snapshot` supplies running desktop IDs, the focused
  desktop ID and available space. `Changed` triggers a refresh. The dock
  coalesces pending requests. `Action` toggles or quits a running app.
  `Hold` keeps the dock available for its menu and drag. `Dragging` reveals
  the dock for Lumen. These requests check the corresponding application’s
  session bus owner. Drag data passes directly between GTK clients.
- GNOME stores pins in `org.gnome.shell favorite-apps`. The bridge and dock
  read Ubuntu’s existing `org.gnome.shell.extensions.dash-to-dock` settings
  for position, maximum icon size, opacity, fixed visibility, automatic
  hiding and intelligent hiding. No Dash to Dock extension is required.
  Welcome can change the edge at runtime. The 44 px cap, click behavior and
  running indicators are A5OS choices. Fixed visibility overlays windows
  without reserving space. Fullscreen and the window picker hide the dock.

## Development

From the [A5OS root](../../../README.md), run these commands in a dedicated checkout.

```sh
cargo test --manifest-path lumen/Cargo.toml --release --locked -p a5os-dock
./a5os build
bash tests/lumen-default.sh
```

The [packaged session test](../../../tests/lumen-default.sh) extracts the
Debian packages, starts a private GNOME session and uses a virtual pointer
and keyboard. Inspect the captures in `dist/dock/`. A standalone GTK launch
cannot exercise Mutter placement or window actions. Also check real display
scaling, edge reveal on a multi-monitor layout and lock and unlock in a VM
or on an authorized test machine.

Upgrade `a5os-desktop` and `a5os-lumen` together and sign out and back in.
Check `gnome-extensions info dock@a5os` from the Ubuntu session. If a
separate Dash to Dock was enabled in your profile, disable that copy in
Extensions. Avoid launching a second dock from a terminal.
