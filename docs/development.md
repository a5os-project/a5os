# Developing A5OS Horizon

An everyday desktop change goes from a feature branch to a package, an isolated
session and then a disposable machine. Build installation media only when the
installer or release needs it. Keep the workstation you're using to edit the
project available throughout.

## Choose the shortest useful test

Use Ubuntu Desktop 26.10, GNOME 51 and the [build dependencies](../README.md).
The session tests also use GJS, Xvfb, PyGObject, AT-SPI and a private D-Bus.
The integration suite uses rootless Podman. Install QEMU, OVMF and KVM support
for VM tests. Run `make help` to see the targets. If the workstation has
`agent-job`, prefix intensive commands with it.

| Command | What it does |
| --- | --- |
| `make quick` | Tests the account selector, driver decisions, installer, Rust apps and the Lumen and dock workspace |
| `make greeter` | Exercises the Rust sign-in and opens isolated fallback GDM sessions with mock accounts at three sizes. See `dist/greeter/` for the captures |
| `make installer-preview` | Runs the Rust wizard using a fictional disk in your terminal. Use fake answers and press Ctrl+C to cancel |
| `make build` | Builds the ten packages and checks their manifest |
| `bash tests/launch.sh dist 3` | [Measure packaged app startup](performance.md) and collect memory, idle CPU and close times in a private display |
| `make windows` | Exercises overview, tiling, Alt+Tab, media overlays, power and lock in separate private Wayland sessions |
| `make desktop` | Builds and tests sign-in, Super search, quick actions, the dock, Files, Screen Capture, Flow, Shell menus, the six desktop applications and display rollback |
| `make check` | Adds repeatability checks, a disposable signing key, signed upgrades, offline installation and removal |
| `make candidate` | Runs the checks and saves the matching package set to `dist/<version>/`. Rejects a different existing set |
| `make vm BASE=/absolute/path/ubuntu.qcow2` | Boots a disposable UEFI guest with the candidate mounted as a read-only 9p share |

For a single component, run its locked Cargo tests and the matching test under
`tests/`. Rebuild before a packaged test. The greeter fixture never sends a
password to GDM. Its service and accounts exist only on a private bus.
The installer preview does not enumerate hardware.

For [dock](../lumen/crates/dock/README.md) or launcher changes, run
`make build` followed by `bash tests/lumen-default.sh`. Inspect the private
Wayland captures in `dist/dock/`. Check pinning from Super search, cancellation,
focus, app launch, minimize and restore, every edge and intelligent hiding.
The dock and Lumen share a Cargo workspace and a native Debian package.

### Shell integration

The [top bar](../packages/a5os-desktop/usr/share/gnome-shell/extensions/panel@a5os/),
[Control Center](../packages/a5os-desktop/usr/share/gnome-shell/extensions/controls@a5os/)
and [notification calendar](../packages/a5os-desktop/usr/share/gnome-shell/extensions/calendar@a5os/)
run inside GNOME Shell 51. Mutter owns the panel's reserved work area.
The extensions use the existing GNOME status buttons, so accessibility,
keyboard shortcuts and notification policy stay with Shell. The Ubuntu
session mode supplies the defaults. A5OS Settings writes only the selected
component's entry in the current user's disabled extension list.

Run `agent-job make windows` after changing desktop interactions. The
[overview](../tests/overview/README.md), [tiling](../tests/tiling/README.md)
and [switcher](../tests/switcher/README.md) tests use real GTK windows and
virtual monitors. [System overlays](../tests/osd/README.md) use simulated
device levels. [Power](../tests/power/README.md) records actions without
sending a power request. [Lock](../tests/lock/README.md) uses a simulated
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
make build
CONTROLS_SETTINGS="$PWD/apps/target/release/a5os-settings" bash tests/controls/check.sh
bash tests/calendar/check.sh dist/calendar
bash tests/prompts/check.sh
bash tests/drives/check.sh
bash tests/errors/check.sh dist/errors
A5OS_SHELL_BENCH=1 bash tests/apps-wayland.sh
```

The Control Center check uses a private audio server, silent streams and
a simulated media player. The calendar check uses a temporary local agenda
and test notifications. Both load the three Shell components together.
Use `CONTROLS_MONITOR=800x600` or `MONITOR=800x600` respectively to
exercise smaller screens. Save any captures you want to keep before rerunning.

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
Shortcuts page, overview and power menu. The power button in Control Center
is exercised separately by `tests/controls/check.sh`, including fallback
when the power extension is disabled. The packaged test checks app activation
and Player rendering. Inspect the screenshots under `dist/shell/`. The
last step drives the packaged Settings window through AT-SPI on two
virtual outputs and waits for Mutter to restore the previous layout.
To repeat just that step against a release build, run
`bash tests/shell/displays.sh apps/target/release/a5os-settings`.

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

Use the [Rust workspace](../apps/README.md) for the seven apps and the shared
GTK library. Run the package tests from the project root. They use isolated
displays, test files, private settings and temporary bus sessions.

```sh
cargo fmt --manifest-path apps/Cargo.toml --all --check
cargo clippy --manifest-path apps/Cargo.toml --locked --workspace --all-targets -- -D warnings
cargo test --manifest-path apps/Cargo.toml --locked --release --workspace
bash apps/ui/tests/gallery.sh
bash apps/calculator/tests/ui.sh
bash apps/disks/tests/ui.sh
bash apps/monitor/tests/ui.sh
make build
bash tests/apps-default.sh
```

The packaged run includes [compact layouts](../tests/apps-compact.sh) with
real text, image and video fixtures. Inspect the 380 px captures under
`dist/compact`. Exercise [Calculator](../apps/calculator/README.md) with a
private clipboard and [Disks](../apps/disks/README.md) with a private UDisks
service. Keep physical devices out of automated tests.

The [Settings](../apps/settings/README.md), [Editor](../apps/editor/README.md)
and [Player](../apps/player/README.md) guides cover interactive tests for
those binaries. Check [Preview](../apps/preview/README.md) with a large photo
and a multi-page PDF. Test cancellation, file and clipboard integrity, and
existing default handlers alongside successful actions. For hardware changes
use mock services before testing a disposable desktop with physical devices.

## Work in parallel

1. Inspect both Git roots and your current changes. Start a dedicated branch
   with `agent-worktree NAME` and use the printed directory. A new worktree
   starts at HEAD. Explicitly integrate and review the needed commits from other
   branches before building. Keep the public Harbor snapshot buildable.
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

Supply a powered-off Ubuntu 26.10 amd64 UEFI qcow2 disk prepared for testing,
with a fallback EFI boot path and a disposable account. The VM target uses a
temporary copy of EFI variables and QEMU snapshot mode. It exposes no host
devices or personal home and enables user-mode networking. Guest changes survive
guest reboots until the QEMU process exits. Keep the base disk offline.

In the guest, mount the read-only share and verify all ten packages.

```sh
sudo mkdir -p /mnt/a5os
sudo mount -t 9p -o trans=virtio,version=9p2000.L,ro a5os /mnt/a5os
cd /mnt/a5os
sha256sum --check SHA256SUMS
sudo apt-get --no-remove install ./*.deb
sudo /usr/lib/a5os-greeter/select --apply
/usr/lib/a5os-greeter/select --verify
```

The package transaction leaves Nautilus installed on a stock VM. Run
`/usr/bin/python3 -I /usr/share/a5os/cleanup.py plan` and review all removals
before running the same command with `apply`. Check Harbor file dialogs,
Show in Folder and the Desktop folder of an existing account after reboot.
For a full browser migration, run
`./a5os plan` and `./a5os apply` as the disposable desktop user in the
matching checkout with the candidate in `dist/`. The transformer rebuilds
the desktop defaults from source. Use the signed testing archive for final
testing of the exact promoted bytes. Verify startup, password entry, Escape,
a second account, workspace switching, network, update and removal. Reboot for
bootloader and greeter changes. Validate NVIDIA and Secure Boot on test hardware.

## Try the Rust sign-in frontend

Run `display-manager/scripts/preview` from the repository root to exercise the
[Rust greeter](../display-manager/README.md) with fictional
accounts. It writes captures to `display-manager/target/preview/`. The
`make greeter` target also exercises the fallback GDM integration. Both
paths leave the host display manager and its PAM configuration untouched.

## Inspect Plymouth in isolation

Run `bash tests/boot-preview.sh /path/to/vmlinuz /path/to/initrd.img` as an
ordinary user with private readable copies of a trusted Ubuntu kernel and its
matching initramfs. Keep both out of source control. The script uses QEMU,
KVM, OVMF, 3cpio and ImageMagick. A diskless guest receives a temporary
service for a simulated password prompt. It has no network and needs no input.

Inspect `dist/boot/boot.png` for the centered text on black and
`dist/boot/unlock.png` for the empty unlock field. The captures use fixed
delays. Confirm both states before updating the previews. This checks rendering
only. A physical GPU handoff and a real encrypted disk require separate tests.

## Promote and recover

Use the [signed archive procedure](updates.md) to publish to testing, verify the
candidate, and promote the same package bytes to stable. No Make target publishes,
installs on the host or builds an ISO. Stop a rollout on a failed check. Retain the
previous package set and VM base. Exiting QEMU discards its temporary disk changes.
For an already published regression, ship the correction with a higher version.

The [Rust installer](../installer/README.md) runs only on installer media. Its
boot target has no desktop session. Test any destructive path on disposable
virtual disks with no host disks attached before releasing media.
