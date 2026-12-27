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
| `make quick` | Tests the account selector, driver decisions, installer, Rust apps, search engine and dock model |
| `make greeter` | Opens isolated GDM sessions with mock accounts at three sizes. See `dist/greeter/` for the captures |
| `make installer-preview` | Runs the Rust wizard using a fictional disk in your terminal. Use fake answers and press Ctrl+C to cancel |
| `make build` | Builds the seven packages and checks their manifest |
| `make desktop` | Builds and tests sign-in, Super search, the dock, Files, Screen Capture, Flow and the four desktop applications |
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

### Desktop application checks

Use the [Rust workspace](../apps/README.md) for the four apps and the shared
GTK library. Run the package tests from the project root. They use isolated
displays, test files, private settings and temporary bus sessions.

```sh
cargo fmt --manifest-path apps/Cargo.toml --all --check
cargo clippy --manifest-path apps/Cargo.toml --locked --workspace --all-targets -- -D warnings
cargo test --manifest-path apps/Cargo.toml --locked --release --workspace
bash apps/ui/tests/gallery.sh
make build
bash tests/apps-default.sh
```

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

In the guest, mount the read-only share and verify all seven packages.

```sh
sudo mkdir -p /mnt/a5os
sudo mount -t 9p -o trans=virtio,version=9p2000.L,ro a5os /mnt/a5os
cd /mnt/a5os
sha256sum --check SHA256SUMS
sudo apt-get --no-remove install ./*.deb
```

This tests the package transaction. For a full browser migration, run
`./a5os plan` and `./a5os apply` as the disposable desktop user in the
matching checkout with the candidate in `dist/`. The transformer rebuilds
the desktop defaults from source. Use the signed testing archive for final
testing of the exact promoted bytes. Verify startup, password entry, Escape,
a second account, workspace switching, network, update and removal. Reboot for
bootloader and greeter changes. Validate NVIDIA and Secure Boot on test hardware.

## Try the Rust sign-in frontend

Run `display-manager/scripts/preview` from the repository root to exercise the
[separate greeter prototype](../display-manager/README.md) with fictional
accounts. It writes captures to `display-manager/target/preview/`. The
`make greeter` target exercises the GDM integration shipped today. Both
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
