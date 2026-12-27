# Lumen for A5OS

Tap **Super**, type an app name or a window title, and press **Enter**. Typing `harbor` returns to your most recent Harbor window. If Harbor is closed, Enter opens it. Each open window has its own row showing its title and workspace.

![Lumen showing windows on three workspaces in an isolated GNOME session](assets/window-switching.png)

| Shortcut | Action |
| --- | --- |
| Super | Show recent windows followed by other installed apps. Tap again to dismiss. |
| `@` or `@notes` | List open windows only, optionally filtered by title or app name. |
| Enter | Switch to a window, restoring it if minimized, or launch an app. |
| Shift+Enter | Request a new window for the selected app. |
| Up / Down | Select a result. Page Up and Page Down move six rows. |
| Escape | Clear the search, then dismiss. |
| Super+1 through Super+5 | Switch workspaces on A5OS. |
| Super+A | Open GNOME’s application grid. |
| Ctrl+Q | Quit the background process. |

Shift+Enter uses the app's new-window desktop action when available. Otherwise it launches the desktop entry, which can reuse an existing window in a single-instance app. A window with no corresponding installed app supports switching only.

Lumen targets Ubuntu 26.10, GTK 4.12 or newer and GNOME Shell 51 on Wayland. The extension sends a snapshot of eligible windows across workspaces when you open Lumen with Super. Rust searches it locally as you type. Reopen Lumen to refresh titles and workspace labels. GNOME checks the selected window again before switching. If it has closed, Lumen stays open and reports the error.

The standalone launcher and command line search installed apps only. GIO refreshes the catalog when apps change. Search matches names, initials, keywords, executable names and desktop IDs. Usage affects ties for the current catalog only. Lumen discards the window snapshot on dismissal and saves no titles, queries or usage history to disk.

## Build and try

Use the distribution Rust and Cargo toolchain, GTK4 development headers, pkg-config and Python 3 with PyGObject. For example, on Ubuntu 26.10 with the development dependencies installed, run the following from this directory.

```sh
cargo build --release --locked
target/release/lumen search --why term
target/release/lumen list
target/release/lumen
```

Use `lumen launch org.gnome.Calculator.desktop` to launch by exact ID. The launcher passes the desktop entry to GIO. It never interprets query text as a command.

## Personal installation

On A5OS, both profiles already include Lumen and the workspace defaults.
Use these scripts only for a separate, per-user installation on Ubuntu.

```sh
scripts/install --enable
scripts/workspaces
```

The first command adds the executable to `~/.local/bin`, installs a desktop entry, icon, D-Bus service and extension, and adds Lumen to GNOME’s enabled extensions. Omit `--enable` to install without changing the shortcut. GNOME 51 discovers new local extensions at login. Sign out and back in once. Check `gnome-extensions info lumen@local` for the active state.

The independent second command sets five fixed workspaces. It transfers Super+1 through Super+5 from GNOME and the dock to workspace switching. It preserves unrelated shortcuts, including Super+Home. It records previous preferences under the XDG state directory in `lumen/workspaces.json`.

To undo either change independently, run the corresponding command.

```sh
scripts/workspaces --restore
scripts/install --remove
```

To keep Lumen installed and return bare Super to GNOME, use `gnome-extensions disable lumen@local`. To stop the warm process, run `lumen quit`.

## A5OS images

Run `./a5os build` from the [A5OS root](../README.md) to build all packages. Desktop depends on `a5os-lumen`, and Workstation inherits that dependency. Desktop supplies the five workspace defaults. Lumen ships the launcher, D-Bus service and GNOME extension and enables it by default in Ubuntu sessions. Existing users with a saved extension list can run `gnome-extensions enable lumen@local` after signing in.

To build only Lumen, run `scripts/build-deb` from this directory with dpkg-dev and desktop-file-utils installed. It uses the parent A5OS version and writes a native package and checksum list under `lumen/dist/`. File search and a new grid are in the [roadmap](PLAN.md).

## Verification

After building the full distribution, run `agent-job bash tests/lumen-default.sh` from the A5OS root to test the packages in a fresh Ubuntu Wayland session. Run the following from the Lumen directory for standalone development.

```sh
cargo test --workspace --locked --release
cargo clippy --workspace --all-targets --release --locked -- -D warnings
cargo fmt --all -- --check
cargo bench -p lumen-search --bench catalog
target/release/lumen bench
GNOME_TEST_SETUP=tests/gnome/setup-selector.sh tests/gnome/session.sh /usr/bin/python3 tests/gnome/selector.py
GNOME_TEST_SETUP=tests/gnome/setup-windows.sh tests/gnome/session.sh /usr/bin/python3 tests/gnome/windows.py
```

See the [GNOME tests](tests/gnome/README.md) for the comparison with the built-in overview. The virtual session does not exercise physical displays, lock and unlock, or real input methods. The shell bridge relies on GNOME 51's overlay-key and map signals. Only enable one extension that takes over Super at a time.
