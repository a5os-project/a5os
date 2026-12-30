# Developing A5OS Horizon

An everyday desktop change goes from a feature branch to a package, an isolated
session and then a disposable machine. Build installation media only when the
installer or release needs it. Keep the workstation you're using to edit the
project available throughout.

Run `make sources` before using individual test scripts. See the
[repository guide](repositories.md) for standalone app development and pin updates.

## Choose the shortest useful test

Any Linux host with rootless Podman can run the checks in
[disposable Debian roots](../tests/debian/README.md). To run a tool directly, use
Debian 14 with GNOME 51 and the [build dependencies](../README.md). Install QEMU,
OVMF and KVM support for VM tests. Run `make help` to see the targets. If the workstation has
`agent-job`, prefix intensive commands with it.

| Command | What it does |
| --- | --- |
| `make quick` | Tests driver decisions, installer, Rust apps and the Lumen and dock workspace |
| `make greeter` | Exercises the Rust sign-in with fictional accounts at three sizes. See `display-manager/target/preview/` for the captures |
| `make installer-preview` | Runs the Rust wizard using a fictional disk in your terminal. Use fake answers and press Ctrl+C to cancel |
| `make build` | Builds the thirteen packages and checks their manifest |
| `make remote-build` | Send committed HEAD to a [private builder](../builder/README.md) and verify the returned packages under `dist/remote/` |
| `bash tests/launch.sh dist 3` | [Measure packaged app startup](performance.md) and collect memory, idle CPU and close times in a private display |
| `make windows` | Exercises overview, tiling, Alt+Tab, media overlays, power and lock in separate private Wayland sessions |
| `make snapshots` | Takes snapshots, breaks and restores a small guest with and without encryption, and cuts its power. Needs KVM and QEMU |
| `make desktop` | Builds and tests sign-in, Super search, quick actions, the dock, Files, a5snap, Flow, Shell menus, the desktop applications and display rollback |
| `make check` | Adds repeatability checks, a disposable signing key, signed upgrades, offline installation and removal |
| `make candidate` | Runs the checks and saves the matching package set to `dist/$(./a5os version --public)/`. Rejects a different existing set |
| `make release MEDIA=/path/to/prepared-media` | Assembles the [ISO](updates.md#standard-release-downloads) in `dist/releases/<public-version>/` |
| `make vm BASE=/absolute/path/debian.qcow2` | Boots a disposable UEFI guest with the candidate mounted as a read-only 9p share |
| `tests/debian/run COMMAND` | Runs one test in a disposable Debian root with this checkout read-only |
| `bash tests/packages.sh dist` | Installs, upgrades and removes built packages offline and compares the root with its start |
| `bash tests/session-vm.sh dist` | Boots the installed desktop, starts the session as sign-in does and boots again after removing the desktop |
| `bash installer/tests/preview-iso.sh OUT` | Builds the [diskless UEFI preview](../installer/README.md#diskless-uefi-preview) with a fictional disk and no desktop payload |
| `bash installer/tests/vm.sh OUT`, also with `--encrypted` or `--no-discard` before `OUT` | With a finished [image build](../installer/README.md#build-the-image), tests cancellation, corrupted media, deployment to one of two disposable disks and Secure Boot through GRUB using a small test image |

For a single component, run its locked Cargo tests and the matching test under
`tests/`. Rebuild before a packaged test. The greeter preview never connects
to greetd or PAM.
The installer preview does not enumerate hardware.

### Embedded Chromium title bars

The A5OS session looks for Flatpaks with the Chromium Embedded Framework
(CEF) library and both scale packs beside it. At sign-in and after Flatpak
changes, `a5os-frames.service` generates launchers under
`$XDG_RUNTIME_DIR/a5os-frames/applications`. Personal launchers take precedence.

On Wayland, primary launches with a compatible amd64 CEF interface and
matching legacy images get the [A5OS title bar](../desktop/frames/README.md).
The launcher checks each updated deployment for the platform API hash.
The adapter verifies the active interface inside the application sandbox.
Clients that supply their own frameless window keep it.

Flatpak's `--app-path` mounts the session copy at `/app` and exposes the
original deployment at `/run/parent/app`. When the platform hash is absent
but the images still match, the fallback copies the executable and styles both
resource packs in the session directory. This uses about 59 MiB for Spotify 1.2.95.
Unknown artwork stays unchanged. Quit Spotify and run
`flatpak run com.spotify.Client` to compare with the stock window.

Run `python3 -I tests/frames.py` for resource matching, argument forwarding,
fallback and launcher removal. In an isolated Wayland session with X11
disabled, launch Spotify from its desktop entry. Check the caption, minimize,
maximize, restore and close controls. No sign-in is necessary.

### Browser checks

`tests/packages.sh` exercises the browser helper without Chromium and with a
Flatpak fixture. It checks the offline remote, the Chromium origin, both launchers
and new-account defaults. `tests/welcome.py` covers the installation with a fake
Flatpak. `tests/debian/run --root bash tests/browser.sh` follows links and
presses the shortcut on a private display, for accounts without a browser, with
another one and with their own choice. Test the real download in a disposable VM.

With the system Chromium Flatpak installed, build the packages and run
`bash tests/chromium-theme.sh`. The test stages the packaged GTK 3 theme
as a local Flatpak extension and launches Chromium offline with a fresh
profile on a private Wayland display. It checks the tab strip and toolbar
through a dark → light → dark cycle. Inspect `dist/chromium/` and check
that a profile switched to **Use Classic** keeps that choice on restart.

In a disposable desktop VM, complete the [migration](../README.md#moving-from-snap)
and reboot. Verify the [system Flatpak origin](updates.md#choose-the-right-updater),
the Chromium dock pin, **Super+Shift+B** and the default handler for an
HTML file. Check **Software**, **Firmware** and **Settings → Updates**
separately. Exercise the [browser helpers](../packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md)
on a loopback page with a fresh profile. Test a second account with custom
handlers before drawing conclusions about multi-user upgrades.

For [dock](https://github.com/a5os-project/lumen/blob/main/crates/dock/README.md) or launcher changes, run
`make build` followed by `bash tests/lumen-default.sh`. Inspect the private
Wayland captures in `dist/dock/`. Check pinning from Super search, cancellation,
focus, app launch, minimize and restore, every edge and intelligent hiding.
The dock and Lumen share a Cargo workspace, favorite IDs and a native Debian
package. Run [Lumen’s focused checks](https://github.com/a5os-project/lumen/blob/main/README.md#verification) for
Home, large text, history privacy, result actions, file providers and startup
input. Use the private policy fixture for power requests. The packaged
session saves Start captures in `dist/lumen/`. Inspect `start-home.png`
before copying it to `artwork/previews/lumen-start.png`. Check the Apps
submenu and its Pinned list in `start-categories.png` and `start-pinned.png`.
The mock desktop entries launch only recording fixtures.

### Shell integration

[A5OS Session](../desktop/session/README.md) ships its own login entry, session
definition and Shell mode. Edit [the mode](../packages/a5os-session/a5os.json)
to add or remove a component. Its verifier and the session tests read that file.

The [top bar](../packages/a5os-desktop/usr/share/gnome-shell/extensions/panel@a5os/),
[Control Center](../packages/a5os-desktop/usr/share/gnome-shell/extensions/controls@a5os/)
and [notifications](../packages/a5os-desktop/usr/share/gnome-shell/extensions/calendar@a5os/)
run inside GNOME Shell 51. Mutter owns the panel's reserved work area.
The extensions use the existing GNOME status buttons, so accessibility,
keyboard shortcuts and notification policy stay with Shell. The A5OS
session mode supplies the defaults. A5OS Settings writes only the selected
component's entry in the current user's disabled extension list.

Run `agent-job make windows` after changing desktop interactions. The
[overview](../tests/overview/README.md), [tiling](../tests/tiling/README.md)
and [switcher](../tests/switcher/README.md) tests use real GTK windows and
virtual monitors. [System overlays](../tests/osd/README.md) use simulated
device levels. [Power](../tests/power/README.md) records menu actions and
tests GNOME’s prompt policy in Bubblewrap with the null power backend.
The [screensaver check](../tests/screensaver/check.sh) exercises preview,
playback, reduced motion and idle inhibitors on landscape, portrait and dual
virtual monitors. Review the captures under `dist/screensaver/`.
The [live wallpaper check](../tests/backdrop/README.md) draws every background and
tests when the motion pauses. [Lock](../tests/lock/README.md) uses a simulated
verifier. Check the wordmark, prompt, stock restoration and high contrast
under `dist/lock/`. Changing high contrast during the simulated lock can
trigger a GNOME 51 stylesheet error even with the extension absent. Test
real unlock, suspend, accessibility and device keys on a disposable target.

Run these checks as a regular user from the repository root. The menu
fixtures use `jq`, `python3-dbus`, Evolution Data Server, PipeWire with
WirePlumber and `pipewire-pulse`, and GStreamer's `gst-launch-1.0` with
the PulseAudio plugin. The display test requires `gdctl` from
`mutter-common-bin`.

```sh
python3 -I tests/identity.py packages/a5os-desktop/usr/share/a5os/dock.py
bash tests/panel/check.sh dist/panel
cargo build --locked --release --manifest-path desktop/tray/Cargo.toml
bash tests/tray/check.sh
bash tests/dictation/check.sh dist/dictation
cargo build --locked --manifest-path desktop/Cargo.toml -p a5os-broker
bash tests/agents/check.sh
make build
CONTROLS_SETTINGS="$PWD/apps/target/release/a5os-settings" bash tests/controls/check.sh
bash tests/calendar/check.sh dist/calendar
bash tests/prompts/check.sh
bash tests/drives/check.sh
bash tests/errors/check.sh dist/errors
A5OS_SHELL_BENCH=1 bash tests/apps-wayland.sh
```

The [tray test](../desktop/tray/README.md) runs native Ayatana clients, a
StatusNotifierItem fixture and an XEmbed client on a private display.
It checks spacing, menu input, passive icons and recovery after disable.
The [dictation test](../desktop/dictation/README.md) simulates status changes
without recording audio. The [agent checks](../tests/agents/README.md) use a
mock systemd manager and a stand-in for the action broker. The Control Center check uses a private Wayland clipboard, a private audio
server, silent streams and a simulated media player. Private D-Bus fixtures
check that Keep Awake releases its idle inhibitor and Power Mode lists only
the profiles the service provides. The device capture uses simulated Wi-Fi and
Bluetooth rows. The notification check opens the clock without starting
the calendar service, expands stacks, invokes actions and scrolls a long
history. It also checks lock privacy, extension restoration and right-click
launch of GNOME Calendar with a temporary local agenda. Both checks load
the three Shell components together. Use `CONTROLS_MONITOR=800x600` or
`MONITOR=360x640` respectively to exercise smaller screens.
Save any captures you want to keep before rerunning.

The [packaged session test](../tests/apps-wayland.sh) stages the new
packages and a test-only [observer](../tests/shell/observer.js). It uses
a private bus for both system and desktop requests, a temporary home and
a 1440 × 900 virtual Wayland output at 60 Hz. It sends Super+3, Super+S,
Super+M and Escape through Mutter, checks the active menu styles, disables
Control Center alone, restores all three original components and then
reactivates the A5OS components. It checks the [shortcut map](shortcuts.md)
against staged schema defaults, splits two GTK windows, switches with Alt+Tab,
restores floating size, moves a window with and without following
it, cycles workspaces, opens Lumen, toggles fullscreen and exercises the
Shortcuts page, overview and power menu. The Control Center test checks
that disabling the extension restores GNOME’s original header buttons.
The packaged test checks app activation
and Player rendering. Inspect the screenshots under `dist/shell/`. The
last step drives the packaged Settings window through AT-SPI on two
virtual outputs and waits for Mutter to restore the previous layout.
To repeat just that step against a release build, run
`bash tests/shell/displays.sh apps/target/release/a5os-settings`.

For pixel checks in headless GNOME 51, use
[`Shell.Screenshot.screenshot_area()`](../tests/terminal/observer.js)
and close the output stream after the asynchronous capture completes.
Calling `global.stage.read_pixels()` from GJS aborts Shell while converting
Clutter’s unsized byte array. Run GTK symbolic icon probes on a private
display, as in [the icon test](../tests/shell/icons.py), so GTK can resolve
the default CSS style when it renders SVG files.

The optional benchmark adds three warm openings per menu after the initial
pair. In `dist/shell/frames.txt` each interval starts before sending Super
and ends at Shell's first after-paint event with the menu mapped and visible.
The two flags record whether the panel and menu carry A5OS styles.
These software-rendered timings exclude physical display presentation.
Run a separate trial for physical devices, screen readers and real lock and
unlock behavior before deploying a desktop change.

In one local run of `0.11.0+ubuntu26.10.1` on an Intel Core i7-14700 at 1×,
Control Center first appeared in 63.7 ms and the calendar in 123.1 ms.
The medians of the next three openings were 38.8 ms and 41.9 ms respectively.
This measures the first visible frame in an already running GNOME 51 session.
The test leaves filesystem caches intact and uses a private bus without
physical devices. Repeat on the target hardware before drawing conclusions
about responsiveness.

### Desktop application checks

Use the [Rust workspace](https://github.com/a5os-project/a5os-apps/blob/main/README.md) for the native apps and [a5os-ui](https://github.com/a5os-project/a5os-ui) for shared GTK controls. Run the package tests from the project root. They use isolated
displays, test files, private settings and temporary bus sessions.

```sh
cargo fmt --manifest-path apps/Cargo.toml --all --check
cargo clippy --manifest-path apps/Cargo.toml --locked --workspace --all-targets -- -D warnings
cargo test --manifest-path apps/Cargo.toml --locked --release --workspace
bash a5os-ui/tests/gallery.sh
bash apps/calculator/tests/ui.sh
bash apps/software/tests/activation.sh
bash apps/software/tests/ui.sh
bash apps/software/tests/wayland.sh
bash apps/software/tests/repository.sh
bash apps/software/tests/transactions.sh
bash apps/disks/tests/ui.sh
bash apps/monitor/tests/ui.sh
bash apps/monitor/tests/extended.sh
make build
bash tests/apps-default.sh
```

The packaged run includes [compact layouts](../tests/apps-compact.sh) with
real text, image and video fixtures. Inspect the 380 px captures under
`dist/compact`. Exercise [Calculator](https://github.com/a5os-project/a5os-apps/blob/main/calculator/README.md) with a
private clipboard and [Disks](https://github.com/a5os-project/a5os-apps/blob/main/disks/README.md) with a private UDisks
service. Keep physical devices out of automated tests.

The [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/README.md), [Editor](https://github.com/a5os-project/a5os-apps/blob/main/editor/README.md)
and [Player](https://github.com/a5os-project/a5os-apps/blob/main/player/README.md) guides cover interactive tests for
those binaries. Check [Preview](https://github.com/a5os-project/a5os-apps/blob/main/preview/README.md) with a large photo
and a multi-page PDF. Test cancellation, file and clipboard integrity, and
existing default handlers alongside successful actions. For hardware changes
use mock services before testing a disposable desktop with physical devices.

## Refresh screenshots

The [gallery](../artwork/previews/README.md) links to the images used by the
installation guide. Build once from the revision you want to show. Use an
isolated display, temporary home, private D-Bus and disposable XDG state.
Keep real notifications, credentials, process names and personal paths out
of the captures. Use the same light and dark wallpapers as a new account.

| What to capture | How to reproduce it |
| --- | --- |
| Desktop, dock and app menus | Run `bash tests/apps-wayland.sh` and inspect `dist/shell/`. A desktop with Chromium pinned needs the Flatpak's exported launcher on the test session's XDG data path. |
| Control Center and notifications | Run `bash tests/controls/check.sh` and `bash tests/calendar/check.sh dist/calendar`. Use the fixture with sample notifications. |
| Workspaces, switching, overlays and lock | Run `make windows`. Crop a multiple-output capture to the relevant display. Check focus, selected workspace and cancellation. |
| Welcome | Follow the [isolated Welcome test](../tests/welcome.py). Capture all five pages after the wallpaper loads, with Accounts before Chromium is installed. Use the default launchers for Accounts. |
| Files, Open and Save | Run `bash tests/harbor-default.sh` and `bash tests/file-portal.sh`. Check the private chooser outputs under `dist/portal/`. |
| Software | Run the [A5OS Software checks](https://github.com/a5os-project/a5os-apps/blob/main/software/README.md) with the packaged binary. The fixture uses a private Flatpak command to exercise personal and system app changes. |
| System Monitor | Use `bash apps/monitor/tests/ui.sh` and the [Monitor checks](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md). Use a disposable process for thread history. Review every row before publishing. |
| Console installer | Boot the [diskless preview](../installer/README.md#diskless-uefi-preview) in QEMU. Capture each step with fictional details and empty password fields. Check for **PREVIEW** and **F10 Finish preview** on Review. |

Review the full-size PNGs, remove metadata and check the relative links
from both the gallery and the affected guide. Keep temporary captures in
`dist/`. Preserve the original pixels when cropping a panel or window.

## Work in parallel

1. Inspect both Git roots and your current changes. Start a dedicated branch
   with `agent-worktree NAME` and use the printed directory. A new worktree
   starts at HEAD. Explicitly integrate and review the needed commits from other
   branches before building. Keep the public Harbor snapshot buildable.
   Give each checkout its own Cargo target directories. Concurrent builds
   sharing a release directory can replace a binary between compilation and
   packaging, causing repeat builds to produce different checksums.
2. Use Rust for new applications, services and performance-sensitive logic.
   Prefer C or C++ when Rust cannot meet a platform requirement. Keep mandatory
   GNOME Shell JavaScript, systemd units and packaging glue small. Use release
   builds for measurements. Record launch-to-first-frame latency, input response,
   memory and CPU with hardware, display scale, sample count and cold/warm state.
3. Test the smallest affected interaction. Inspect the captured result and
   add a regression check. Keep personal sessions, browser profiles and
   credentials out of fixtures. A focused test is appropriate for a draft.
4. Before a release, integrate the reviewed changes into one clean checkout.
   Increase `VERSION` with `./a5os version NEW_VERSION` before rebuilding
   changed packages. Run `make candidate` there and record the commit and
   manifest. Local checksums detect accidental changes. They do not authenticate
   an externally supplied package.

## Verify the candidate in a VM

Supply a powered-off Debian 14 amd64 UEFI qcow2 disk prepared for testing, with a
fallback EFI boot path, 20 GB of free space and a disposable account. Debian's
own `nocloud` image is a suitable start. Enable `contrib`, `non-free` and
`non-free-firmware` in its package sources. Leave out GDM, which conflicts with
A5OS sign-in. The VM target uses a
temporary copy of EFI variables and QEMU snapshot mode. It exposes no host
devices or personal home and enables user-mode networking. Guest changes survive
guest reboots until the QEMU process exits. Keep the base disk offline.

In the guest, mount the read-only share and verify all thirteen packages.
Install all but `a5os-nvidia`, which needs NVIDIA's own files and a matching card.

```sh
sudo mkdir -p /mnt/a5os
sudo mount -t 9p -o trans=virtio,version=9p2000.L,ro a5os /mnt/a5os
cd /mnt/a5os
sha256sum --check SHA256SUMS
sudo apt-get --no-remove install $(ls ./*.deb | grep -v a5os-nvidia)
/usr/lib/a5os-greeter/select --verify
```

Reboot, sign in, lock and unlock, then check `gnome-extensions list --active`.
Verify Control Center, the tray, Harbor file dialogs and Show in Folder. Run
`./a5os verify` in the matching checkout. Use the signed testing archive for
final testing of the exact promoted bytes. Verify startup, password entry, Escape,
a second account, workspace switching, network, update and removal. Reboot for
bootloader and greeter changes. Validate NVIDIA and Secure Boot on test hardware.

## Try the Rust sign-in frontend

Run `display-manager/scripts/preview` from the repository root to exercise the
[Rust greeter](../display-manager/README.md) with fictional
accounts. It writes captures to `display-manager/target/preview/` and leaves
the host display manager and its PAM configuration untouched.

## Inspect Plymouth in isolation

Run `bash tests/boot-preview.sh /path/to/vmlinuz /path/to/initrd.img` as an
ordinary user with private readable copies of a trusted Debian kernel and its
matching initrd. Build the initrd with `dracut --no-hostonly`, because the
virtual display is not the one in your computer. Keep both out of source control. The script uses QEMU,
KVM, OVMF, 3cpio and ImageMagick. A diskless guest receives a temporary
service for a simulated password prompt. It has no network and needs no input.

Inspect `dist/boot/boot.png` for the centered mark on black, `unlock.png` for
the empty unlock field and layout name, and `capslock.png` for the hint. The captures use fixed
delays. Confirm both states before updating the previews. This checks rendering
only. A physical GPU handoff and a real encrypted disk require separate tests.

## Promote and recover

Use the [signed archive procedure](updates.md) to publish to testing, verify the
candidate, and promote the same package bytes to stable. For a standard release, stage and test
both downloads with `make release` before promotion. No Make target publishes
or installs on the host. Stop a rollout on a failed check. Retain the
previous package set and VM base. Exiting QEMU discards its temporary disk changes.
For an already published regression, ship the correction with a higher version.

Real deployment with the [Rust installer](../installer/README.md) requires
dedicated UEFI media. The console root and complete desktop filesystem must
both pass the [Ubuntu and Snap exclusion checks](../installer/foreign-paths). The two-disk
test substitutes a small desktop image and selected services. Validate a full
ISO separately with no host disks attached, including an offline install,
boot after removing the ISO, sign-in and application updates.
