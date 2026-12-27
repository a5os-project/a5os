# A5OS Settings

Launch **Settings** or run `a5os-settings`. Press **Ctrl+F** to filter
sections and **Enter** to open the first match. In a narrow window, the
back button returns to the list. The application ID is `org.a5os.Settings`.

- **Appearance** controls style, accent color and animations. Open the wallpaper
  editor to choose separate light and dark images or restore the Horizon pair.
  Preview the crop or fit and choose Apply. Cancel leaves the wallpaper unchanged.
  Choose local JPEG, PNG or WebP images up to 64 MiB and 64 megapixels.
  Leave the selected file in place so the desktop can load it at login.
- **Dock** sets the edge, 16–44 px icon limit, opacity and hiding behavior.
  **Workspaces** switches between fixed and dynamic layouts and sets which
  displays participate. **Shortcuts** shows the workspace and capture bindings.
  Its terminal switches add or remove only Super+Enter and F12.
- **Connections** talks to NetworkManager and BlueZ for Ethernet, Wi-Fi and
  paired Bluetooth devices. Authentication stays with the desktop secret agent.
- **Hardware** includes sound, Night Light, text size, power and input controls.
  Volume changes use WirePlumber. Change resolution, refresh rate and scale
  on a single display. Mutter handles confirmation and rollback. Multi-monitor
  layouts are read-only.
- **Default Apps** lists installed handlers for individual document, media and
  link types. A selection updates that type for the current account only.
- **Privacy** controls history, notifications, camera, microphone, location
  and locking. **System** includes the clock, accessibility, password changes
  through the system prompt and a separate Online Accounts sign-in tool.
- **Updates** reads the managed APT suite and opens Software Updater on request.
  **Developer** lists installed tools and lets you copy workspace commands.
  **About** shows A5OS Horizon and local system details.

## Desktop integration

Ubuntu 26.10 requires `gnome-control-center` for GNOME Shell and the Ubuntu
desktop. The desktop package diverts its executable to a rollback copy, routes
the command and Shell panel activation to A5OS Settings and suppresses the
duplicate launcher. Package removal restores the original executable.
The settings daemon and GNOME Shell continue to apply desktop preferences.

Use `a5os-settings background`, `a5os-settings dock`, `a5os-settings network`,
`a5os-settings applications` or `a5os-settings system about` to open a section.
A second invocation switches the existing window. The [route table](src/activation.rs)
maps related Shell requests to the nearest supported section. Some advanced
panels, including printers, color profiles, tablets, account administration,
regional formats, Bluetooth pairing and VPN configuration, do not have
a dedicated A5OS editor yet.

## Development

From the repository’s `apps` directory on Ubuntu Desktop 26.10, run

```sh
cargo fmt -p a5os-settings --check
cargo clippy --locked -p a5os-settings --all-targets -- -D warnings
cargo build --locked -p a5os-settings
desktop-file-validate settings/data/org.a5os.Settings.desktop
cargo test --locked -p a5os-settings \
  --config "target.'cfg(unix)'.runner = '$PWD/settings/tests/session.sh'" \
  -- --include-ignored
```

The test runner uses Xvfb, a private D-Bus session, a temporary home,
in-memory GSettings and the checkout’s terminal schema. It requires the
Ubuntu GNOME and Dash to Dock schemas. The GTK test checks live bindings,
all dock edges, hiding, workspace count, custom shortcut preservation and
missing schema handling. Plain `cargo test` skips the graphical test.

For an isolated manual check, run
`settings/tests/session.sh target/debug/a5os-settings` with the correct
target path for your build and inspect the private display. Verify Shell
activation and dock behavior in a disposable Ubuntu session
before shipping. The isolated test does not run GNOME Shell.
