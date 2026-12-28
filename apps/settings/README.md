# A5OS Settings

Launch **Settings** or run `a5os-settings`. Press **Ctrl+F** to filter
sections and **Enter** to open the first match. Section names appear above
keyword matches. Press **Ctrl+F** again to replace the search. In a narrow
window, the back button returns to the list. The application ID is
`org.a5os.Settings`.

- **Appearance** controls style, accent color and animations. Open the wallpaper
  editor to browse Horizon, Ascent and Beacon. Choose Day or Dusk for the
  selected style, or use the pair to set both styles together.
  Preview the crop or fit and choose Apply. The Light and Dark cards reflect
  the chosen built-in pictures. Cancel leaves the wallpaper unchanged.
  Choose local JPEG, PNG or WebP images up to 64 MiB and 64 megapixels.
  Leave the selected file in place so the desktop can load it at login.
  Under **Desktop Controls**, switch the top bar, Control Center, calendar,
  workspace overview, tiling, window switcher, overlays and power menu
  on or off independently for your account. **Desktop and Dialogs** controls
  desktop actions, drive notifications and system prompt styling.
- **Dock** sets the edge, 16–44 px icon limit, opacity and hiding behavior.
  **Workspaces** switches between fixed and dynamic layouts and sets which
  displays participate. Set window gaps from 0 to 48 logical pixels.
  Turning gaps off preserves their size. **Super+K** opens [Shortcuts](../../docs/shortcuts.md).
  Start typing an action or key combination to filter the list. For example,
  search for **width** or **Super+Ctrl+L**. Press **Enter** to edit the first
  matching shortcut. Press the new combination, then **Enter** to set it
  or **Escape** to cancel. Clear the search to restore open groups.
  Settings checks for conflicts with other desktop shortcuts, including the
  physical keys used to resize tiles. Set replaces the first shortcut and
  preserves additional bindings.
  Disable clears the action and Reset restores the schema default. Terminal
  switches add or remove only Super+Enter and F12.
- **Connections** manages Ethernet and Wi-Fi with NetworkManager. Select
  a nearby network, confirm an open connection or enter a personal password.
  Settings sends credentials directly to NetworkManager. New profiles are
  private to the account and saved after a successful connection. Existing
  profiles use the system secret agent. Enterprise networks may require
  a preconfigured profile.
- **Bluetooth** searches for up to 30 seconds. Choose a device to see
  its status, address and reported battery level. Select **Pair** and
  compare codes before confirming. Settings registers a temporary BlueZ
  agent for the selected device and releases it after the attempt.
- **VPN & Networks** activates saved NetworkManager VPN and WireGuard profiles.
  Authentication stays with the desktop secret agent. Expand a saved profile
  to adjust automatic connection, metering, IPv4 and IPv6 default routes and
  additional DNS servers where supported. Enter addresses separated by
  commas. DNS-over-TLS and legacy DNS fields are left untouched.
- **Displays** sets resolution, refresh rate and scale. On extended desktops
  choose the primary display, arrange screens side by side or stacked, and
  move a display to the start of the row or column. The preview shows the
  pending layout. Mutter handles timed confirmation and rollback. Mirrored
  layouts are read-only.
- **Hardware** includes sound, Night Light, text size, power and input controls.
  Volume changes use WirePlumber.
- **Printers** lists configured CUPS queues, sets the current user's default
  and lets them review and cancel their own pending jobs.
- **Color** enables or disables color management for a device and sets its
  default from assigned ICC profiles.
- **Users** edits account display names. Administrators can change another
  local user's role after confirmation. AccountsService handles authorization.
- **Language & Region** chooses the current user's login language and regional
  formats from installed UTF-8 locales. Sign out and back in to apply.
- **Default Apps** lists installed handlers for individual document, media and
  link types. A selection updates that type for the current account only.
- **Privacy** controls history, notifications, camera, microphone, location
  and locking. **System** includes the clock, accessibility, password changes
  through the system prompt and a separate Online Accounts sign-in tool.
- **Updates** shows the managed A5OS channel and any pending restart.
  Choose **Check for Updates** to refresh configured APT sources through
  PackageKit. Expand a package to review its description and versions.
  **Install Updates** asks for confirmation before installing the listed
  updates and required dependencies. Held-back packages stay out of the
  request. The system handles authorization. Cancel is available when
  PackageKit can safely stop. After a failure or cancellation, check again
  to see what remains. Settings never restarts the computer automatically.
  Use **Software** for Flathub apps, including Chromium, and **Firmware**
  for supported devices. See [update paths](../../docs/updates.md#choose-the-right-updater).
- **Developer** lists installed tools and lets you copy workspace commands.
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
maps related Shell requests to the nearest supported section. Try
`display`, `bluetooth`, `vpn`, `printers`, `color`, `users`, `region` or `keyboard`.
The app does not create VPN profiles, provision printers, create or delete
users, install language packs or calibrate displays.

The new controls use NetworkManager (including `nmcli`), BlueZ, Mutter,
AccountsService, colord, `locale` from libc-bin and CUPS client tools
(`lpstat`, `lpoptions`, `cancel`). A configured print service is needed for
queue operations. Missing services leave other panels usable.

## Development

From the repository’s `apps` directory on Ubuntu Desktop 26.10, run

```sh
cargo fmt -p a5os-settings --check
cargo clippy --locked -p a5os-settings --all-targets -- -D warnings
cargo build --locked -p a5os-settings
desktop-file-validate settings/data/org.a5os.Settings.desktop
cargo test --locked -p a5os-settings \
  --config "target.'cfg(unix)'.runner = '$PWD/settings/tests/session.sh'" \
  desktop_bindings -- --ignored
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

### Mock service checks

With `python3-dbus` and `python3-gi` installed, run the following from `apps`.

```sh
cargo test --locked -p a5os-settings \
  --config "target.'cfg(unix)'.runner = '$PWD/settings/tests/services.sh'" \
  desktop_bindings -- --ignored
```

For the Wi-Fi dialog suite, run the following from the same directory.

```sh
cargo test --locked -p a5os-settings \
  --config "target.'cfg(unix)'.runner = '$PWD/settings/tests/wifi.sh'" \
  wifi_dialogs -- --ignored
```

The runner uses the private session bus for system calls and substitutes
temporary CUPS, locale and nmcli commands. It exercises display placement,
scaling and simulated rollback, pairing, VPN activation and deactivation,
metering, DNS, account edits, locale changes, ICC profile selection,
authorization failure, printer defaults and job cancellation. It does not
test real authorization agents, physical devices or Mutter's countdown.

For the compositor test, build the release executable and run
`bash tests/shell/displays.sh` from the repository root. It opens Settings on
two virtual Wayland outputs, swaps their positions through AT-SPI and verifies
that Mutter restores both positions after the confirmation timeout.
