# A5OS desktop with greetd

The standard A5OS build targets Debian 14 amd64 and the
[A5OS GNOME 51 Wayland session](../desktop/session/README.md). It is installed from
the A5OS ISO. Test changes in a disposable guest with local accounts and
ordinary passwords. The optional archive test signs a temporary fixture with a
disposable key.

## Build and inspect

Run from the display-manager directory on Debian 14, or in a `debian:forky`
container, with the dependencies from the project and greeter READMEs,
python3-apt and current Debian indexes.

```sh
bash tests/check.sh
bash tests/startup.sh
bash tests/vm.sh
bash tests/power.sh
bash tests/displays.sh
bash tests/selection.sh
bash tests/desktop-vm.sh
scripts/check-shell-update
../a5os build
bash tests/testing.sh
bash tests/archive.sh
```

The startup test needs Cage, python3-gi and AT-SPI. It runs the packaged preview
twice on a headless Wayland display and private D-Bus. The first run uses a
fresh session and requests eviction of only the extracted greeter executable.
Both runs check that GTK registered the preview with AT-SPI and the
desktop portal stays inactive. Timings exclude Cage startup, authentication
and GNOME.

The manifest of the standard package set is in `../dist/SHA256SUMS`. Use only the
files named in that manifest from a trusted build. Never force a downgrade.
The desktop depends on the matching session base, which installs greetd,
`a5os-greeter` and `a5os-session`. The base derives its dependencies from
Debian's `gnome-core`. It leaves out GDM, the stock session, Nautilus and the
applications that A5OS replaces, and adds the services that sign-in and locking
need. The build stops when `gnome-core` no longer lists something the base
leaves out, so that a renamed package gets a review.

## Display manager

A5OS sign-in is the only display manager. Debian's greetd package selects
itself, and a systemd override points it at `/usr/share/a5os-greeter/greetd.toml`.
`/etc/greetd/config.toml` stays intact. `a5os-greeter` conflicts with `gdm3`,
which GNOME Shell recommends. No package provides or depends on `gdm3`.

```sh
/usr/lib/a5os-greeter/select --verify
```

This checks that the next boot opens A5OS sign-in, the service account, binaries
and unit files, and the lock. It changes nothing.

## Firmware and power

For KVM use Q35 with UEFI (OVMF and a separate writable copy of its
variable store), or the pc machine with SeaBIOS. Avoid Q35 with SeaBIOS
on QEMU 11.0.3. Power-off after deep sleep can
hang or panic even without a desktop. The power test requires ovmf,
qemu-system-x86, busybox, KVM and an available Debian kernel package.
It uses disposable RAM filesystems on both supported test configurations,
observes actual suspension over QMP and requires wake and clean power-off.
It changes no host or installed power settings.

## Try it in a guest

`bash tests/desktop-vm.sh` runs every scenario in [the README](README.md#desktop-guest).
Its screens are in `target/desktop-vm/screens`. For a trial by hand, install the
A5OS ISO in a guest, or start the same image yourself:

```sh
bash tests/desktop-vm.sh --image
cd target/desktop-vm
qemu-system-x86_64 -machine pc,accel=kvm -m 4096 -smp 4 -vga std -nic none \
    -kernel vmlinuz -initrd initrd.img -append 'root=/dev/vda rw' \
    -drive file=disk.raw,if=virtio,format=raw,snapshot=on
```

The account is `mira`. Its password is in `tests/desktop-vm.sh`.

## Recovery

There is no other display manager to fall back to. These are the ways back, in
the order to try them.

- **A changed GNOME Shell** needs nothing. The session loads the complete
  reviewed set and a notification says so.
- **A desktop that cannot lock** is stopped with an explanation. Press Enter and
  sign in again.
- **Desktop lock check failed** at sign-in means that an A5OS file is damaged.
  Press Ctrl+Alt+F3, sign in, repair the packages, return with Ctrl+Alt+F7 and
  press Enter.
- **Sign-in cannot start.** After five attempts a text sign-in opens in its place
  with the commands below. It closes when greetd starts again. If the screen
  stays black, press Ctrl+Alt+F3, or choose
  [recovery mode](../README.md#recovery) in the boot menu.

```sh
/usr/lib/a5os-greeter/session --health
sudo dpkg --configure -a
sudo apt update
sudo apt install --reinstall a5os-greeter a5os-session-base a5os-session
sudo systemctl reset-failed greetd
sudo systemctl restart greetd
```

A deleted file in `/etc/pam.d` stays deleted when a package is reinstalled. Get
it back with

```sh
sudo apt install --reinstall -o Dpkg::Options::=--force-confmiss a5os-greeter
```

## Update and acceptance policy

Run `scripts/check-shell-update` before a Shell upgrade, or supply a trusted
gnome-shell deb as its only argument. It extracts the candidate privately
and exercises every reviewed resource and replacement. The installed
launcher checks these resources on each login. A mismatch in the wallpaper,
date menu or layout modules skips only that optimization. Run
`bash tests/calendar/check.sh` from the project root to verify first open,
event loading and locking. Unknown content in a required lock module makes the
session load the complete reviewed set. The daily [health check](../tests/health.py)
reports such updates.
Do not freeze security updates or accept new hashes automatically. Review
changed modules and authentication behavior, adapt the overlays, rerun
the tests and repeat the VM checks before accepting a new revision.
The session base also starts `a5os-shell-check.path` with greetd. After every
update it runs the same installed-file check as an isolated, unprivileged
service. The check waits until APT and dpkg are done, so it never judges half an
update and never holds one up. A mismatch that stays leaves
`a5os-shell-check.service` failed, with the reason in
`journalctl -u a5os-shell-check.service`. Files that someone changes by hand do
not start it. Run `/usr/lib/a5os-greeter/session --health` for the current
result. `tests/update-check.sh` exercises updates in a container. A dpkg trigger
would not cover all of them. When plain dpkg installs GNOME Shell, it leaves the
triggers of packages that depend on it pending. The
greeter checks before opening each conversation and the session checks
again before GNOME starts. If either fails, repair the package set on
Ctrl+Alt+F3, return on Ctrl+Alt+F7 and try again.

Before Debian ships a newer GNOME Shell, unpack its release and run the reviewed
set inside it. This shows whether machines that update first can still lock.

```sh
bash ../tests/lock/preview.sh --desktop /path/to/gnome-shell-51.2/js
```

Private GNOME interfaces remain a maintenance risk. Successful static
checks alone cannot prove runtime compatibility.

Before release, require an independent review of PAM, Shell cancellation,
process isolation and guest recovery. Verify local and locked accounts,
expiry, failed and interrupted attempts, multiple users, session logout,
idle lock, suspend, keyring, power policy and console recovery. Test the
signed update on fresh and upgraded machines. Exercise
Intel, AMD, NVIDIA and hybrid graphics, hotplug, docks, lid changes,
HiDPI, input methods, actual audio, touch and assistive devices on authorized
hardware. Confirm the lock covers every monitor during these transitions.
No physical machine is approved by a virtual test.
