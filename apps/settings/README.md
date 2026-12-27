# A5OS Settings

Launch **Settings** or run `a5os-settings`. Press **Ctrl+F** to filter
sections and **Enter** to open the first match. In a narrow window, the
back button returns to the list. The application ID is `org.a5os.Settings`.

- **Appearance** controls the preferred style, accent color and animations.
  To replace both wallpaper variants with Horizon, choose **Apply**.
  Changing the style alone preserves your own backgrounds.
- **Dock** supports all four edges, the dock’s 16–44 px icon range,
  opacity and three hiding behaviors. Smart hiding follows overlapping
  windows. With automatic hiding, point at the screen edge to reveal the dock.
- **Workspaces** switches between fixed and dynamic layouts and sets which
  displays participate. **Shortcuts** reads the current workspace and screen
  capture bindings. Its two terminal switches add or remove only Super+Enter
  and F12 in the A5OS terminal bindings. Other assignments stay in place.
- Battery percentage, notification visibility and clock options use the
  current user’s GNOME settings. Rows marked **Open in GNOME Settings**
  start the corresponding panel through `/usr/bin/gnome-control-center`
  with fixed arguments. Keep that executable available for these handoffs.
- **Updates** reads the managed APT suite and opens Ubuntu Software Updater
  on request. **Developer** lists installed system tools and lets you copy
  workspace commands. **About** shows A5OS Horizon and local system details.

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
target path for your build and inspect the private display. Verify the
GNOME panel handoffs and dock behavior in a disposable Ubuntu session
before shipping. The isolated test does not run GNOME Shell.
