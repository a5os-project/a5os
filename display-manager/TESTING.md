# A5OS desktop with greetd

The standard A5OS build targets Ubuntu Desktop 26.10 amd64 and the Ubuntu
GNOME 51 Wayland session. Start with a snapshot of a disposable VM and a
working recovery console. Use local accounts with ordinary passwords. Test
any other authentication policy separately before switching. The optional
archive test signs a temporary fixture with a disposable key.

## Build and inspect

Run from the display-manager directory on Ubuntu 26.10 with the dependencies
from the project and greeter READMEs, python3-apt and current Ubuntu indexes.

```sh
bash tests/check.sh
bash tests/startup.sh
bash tests/vm.sh
bash tests/power.sh
bash tests/displays.sh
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

The standard ten-package manifest is in `../dist/SHA256SUMS`. Use only the
files named in that manifest from a trusted build. Never force a downgrade.
The desktop depends on the matching session base, which installs greetd and
the matching greeter. The base preserves the hard dependencies of Ubuntu
Desktop and Desktop Minimal except gdm3, Nautilus and the replaced
metapackage. It keeps Ubuntu's `packagekit-installer` provision. The desktop
installs GNOME Software with Flatpak support. Verify that neither snapd nor
an alternative desktop appears in the clean APT transaction.
Recommendations follow Desktop Minimal, excluding packages A5OS deliberately
replaces or removes. The package supplies a systemd override pointing at
`/usr/share/a5os-greeter/greetd.toml`. It keeps `/etc/greetd/config.toml`
intact. Review any existing local greetd configuration before switching.

## Activation

The transformation runs the selector after verification. The installer
wizard runs it inside the target. During a package-only migration, keep
GDM selected in Ubuntu's package prompt until the installation succeeds.
Run these commands after installing the signed packages to switch explicitly.

```sh
sudo /usr/lib/a5os-greeter/select --apply
/usr/lib/a5os-greeter/select --verify
```

The selector checks the lock adapter, service account, binaries and unit
files, then writes the shared debconf choice, default manager file and systemd
alias. It refuses masked or unrelated managers. It never restarts the running
desktop. Reboot when ready. An ordinary package update leaves an existing
selection alone. Do not remove the greeter packages while greetd is selected.

## Firmware and power

For KVM use Q35 with UEFI (OVMF and a separate writable copy of its
variable store), or the pc machine with SeaBIOS. Avoid Q35 with SeaBIOS
on QEMU 11.0.3 with Ubuntu kernel 7.3.0-23. Power-off after deep sleep can
hang or panic even without a desktop. The power test requires ovmf,
qemu-system-x86, busybox, KVM and an available Ubuntu kernel package.
It uses disposable RAM filesystems on both supported test configurations,
observes actual suspension over QMP and requires wake and clean power-off.
It changes no host or installed power settings.

## Trial in a guest

1. Start with GDM working. Take a snapshot, verify Ctrl+Alt+F3 and an
   administrator login, and keep the hypervisor console open. Check VT7
   is free. Sign out of graphical sessions. Transfer the reviewed build
   and run these commands from its directory in the guest. Keep gdm3
   selected until the separate switch. Stop on proposed removals,
   downgrades, broken dependencies or unexpected packages.

   ```sh
   sha256sum -c SHA256SUMS
   sudo apt-get -s --no-install-recommends --no-remove install ./*.deb
   sudo apt-get --no-install-recommends --no-remove install ./*.deb
   /usr/lib/a5os-greeter/session --health
   systemctl cat greetd
   cat /etc/X11/default-display-manager
   readlink -f /etc/systemd/system/display-manager.service
   ```

2. Check that the greetd command uses /usr/share/a5os-greeter/greetd.toml.
   Inspect both A5OS PAM services. Run the activation commands above. Repeat the last two checks. Require /usr/sbin/greetd
   and greetd.service before rebooting. Do not restart a live display manager.
   Verify the sign-in, session, keyring and locking checks in the README.
3. Snapshot again. Back in the separate console, after sign-out, simulate
   `sudo apt-get -s remove gdm3`. On Ubuntu Desktop 1.577 removal should
   affect only gdm3, ubuntu-desktop and ubuntu-desktop-minimal. If the
   plan agrees, run `sudo apt-get remove gdm3`. Keep the GNOME-required
   libgdm1 and gir1.2-gdm-1.0 packages. Check `dpkg --audit`,
   `apt-get check` as root and `apt-get -s autoremove`. Do not autoremove.
   Reboot and repeat the session checks. Validate a newer ten-package
   revision using the same install procedure. Check service selection
   again. Exercise a clean reboot and rollback.
4. This package-only trial does not run the transformation's browser or
   hardware steps. Use the same packages for both signed channels. Rebuild and compare the two desktop
   dependency lists whenever Ubuntu changes either seed. Follow [the Ubuntu recovery procedure](../docs/updates.md#returning-to-ubuntu)
   before an Ubuntu release upgrade.

## Recovery

Restore the snapshot for exact rollback. To restore graphical access while
keeping the A5OS packages, boot with systemd.unit=multi-user.target or use
the recovery console. Simulate first and review the plan.

```sh
sudo apt-get -s --no-install-recommends --no-remove install gdm3
sudo apt-get --no-install-recommends --no-remove install gdm3
sudo dpkg-reconfigure gdm3
cat /etc/X11/default-display-manager
readlink -f /etc/systemd/system/display-manager.service
```

Select gdm3. Require /usr/sbin/gdm3 and gdm.service or gdm3.service, reboot,
and verify GDM login. Removing the session base also removes its dependent
A5OS desktop. For complete restoration use the snapshot. Review the removal simulation and
preserve administrator configuration. No package script chooses a manager.

## Update and acceptance policy

Run `scripts/check-shell-update` before a Shell upgrade, or supply a trusted
gnome-shell deb as its only argument. It extracts the candidate privately
and exercises every reviewed resource and replacement. The installed
launcher checks these resources on each login. A mismatch in the wallpaper
or date menu modules skips only that optimization. Run
`bash tests/calendar/check.sh` from the project root to verify first open,
event loading and locking. Unknown content in a required lock module blocks
session launch. Return to GDM before applying an incompatible update.
Do not freeze security updates or accept new hashes automatically. Review
changed modules and authentication behavior, adapt the overlays, rerun
the tests and repeat the VM checks before accepting a new revision.
The session base also starts `a5os-shell-check.path` with greetd. It
runs the same installed-file check as an isolated, unprivileged service
when monitored files change. This leaves APT and security upgrades alone.
After an upgrade check `systemctl status a5os-shell-check.path` and
`journalctl -u a5os-shell-check.service`. Run
`/usr/lib/a5os-greeter/session --health` for the current result. The
greeter checks before opening each conversation and the session checks
again before GNOME starts. If either fails, repair the package set on
Ctrl+Alt+F3, return on Ctrl+Alt+F7 and try again. A new unsupported
interface requires a reviewed adapter build or the rollback above.
Private GNOME interfaces remain a maintenance risk. Successful static
checks alone cannot prove runtime compatibility.

Before release, require an independent review of PAM, Shell cancellation,
process isolation and guest recovery. Verify local and locked accounts,
expiry, failed and interrupted attempts, multiple users, session logout,
idle lock, suspend, keyring, power policy and console recovery. Test the
signed update and rollback path on fresh and upgraded machines. Exercise
Intel, AMD, NVIDIA and hybrid graphics, hotplug, docks, lid changes,
HiDPI, input methods, actual audio, touch and assistive devices on authorized
hardware. Confirm the lock covers every monitor during these transitions.
No physical machine is approved by a virtual test.
