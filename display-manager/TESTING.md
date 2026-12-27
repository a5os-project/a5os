# A5OS desktop with greetd

This local testing build targets Ubuntu Desktop 26.10 amd64 and the Ubuntu
GNOME 51 Wayland session. Use a disposable VM with a working recovery
console and a snapshot. The build leaves the normal A5OS installer, archive
and installed display manager alone. No ISO or signed repository is created.

## Build and inspect

Run from the display-manager directory on Ubuntu 26.10 with the dependencies
from the project and greeter READMEs, python3-apt and current Ubuntu indexes.

```sh
bash tests/check.sh
bash tests/vm.sh
bash tests/displays.sh
scripts/build-testing
bash tests/testing.sh
```

The builder checks the signed APT candidate for GNOME Shell, derives the
session base from both signed Ubuntu desktop metapackages, then runs the
usual six package builders in a temporary source copy. It requires a Git
checkout with the tracked Harbor source present. The testing desktop depends
on a matching a5os-session-base in place of ubuntu-desktop-minimal. The
session base depends on greetd and the matching greeter. It carries Ubuntu
desktop Depends and Recommends except gdm3, the replaced metapackage and
the Firefox recommendation handled separately by the A5OS browser migration.
It ships a greetd service override and configuration under /usr. It leaves
/etc/greetd/config.toml intact. Do not mix it with the standalone config trial.

The output directory printed by the builder contains eight local packages
and SHA256SUMS. Checksums check the transfer only. Use a trusted build.
The --session-only option builds just the pair for a fresh Ubuntu guest.
An existing A5OS installation needs the complete set with a version newer
than its installed packages. Never force a downgrade. The test suffix is
local to this project. Advance it before distributing a new revision.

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
   /usr/lib/a5os-greeter/session --check
   systemctl cat greetd
   cat /etc/X11/default-display-manager
   readlink -f /etc/systemd/system/display-manager.service
   ```

2. Check that the greetd command uses /usr/share/a5os-greeter/greetd.toml.
   Inspect both A5OS PAM services. Run `sudo dpkg-reconfigure greetd`
   and select greetd. Repeat the last two checks. Require /usr/sbin/greetd
   and greetd.service before rebooting. Do not restart a live display manager.
   Verify the sign-in, session, keyring and locking checks in the README.
3. Snapshot again. Back in the separate console, after sign-out, simulate
   `sudo apt-get -s remove gdm3`. On Ubuntu Desktop 1.577 removal should
   affect only gdm3, ubuntu-desktop and ubuntu-desktop-minimal. If the
   plan agrees, run `sudo apt-get remove gdm3`. Keep the GNOME-required
   libgdm1 and gir1.2-gdm-1.0 packages. Check `dpkg --audit`,
   `apt-get check` as root and `apt-get -s autoremove`. Do not autoremove.
   Reboot and repeat the session checks. Validate a newer eight-package
   revision using the same install procedure. Check service selection
   again. Exercise a clean reboot and rollback.
4. This package-only trial does not run the transformation's browser or
   hardware steps. The regular A5OS desktop package requires Ubuntu's
   original metapackage and could reinstall GDM. Keep the trial separate
   from normal release channels. Rebuild and compare the two desktop
   dependency lists whenever Ubuntu changes either seed. Restore Ubuntu's
   metapackages before an Ubuntu release upgrade.

## Recovery

Restore the snapshot for exact rollback. To restore graphical access while
keeping the testing packages, boot with systemd.unit=multi-user.target or use
the recovery console. Simulate first and review the plan.

```sh
sudo apt-get -s --no-install-recommends --no-remove install gdm3 ubuntu-desktop-minimal ubuntu-desktop
sudo apt-get --no-install-recommends --no-remove install gdm3 ubuntu-desktop-minimal ubuntu-desktop
sudo dpkg-reconfigure gdm3
cat /etc/X11/default-display-manager
readlink -f /etc/systemd/system/display-manager.service
```

Select gdm3. Require /usr/sbin/gdm3 and gdm.service or gdm3.service, reboot,
and verify GDM login. Removing the session base also removes its dependent
testing desktop. For complete restoration use the snapshot or first upgrade
to a newer regular A5OS desktop build. Review the removal simulation and
preserve administrator configuration. No package script chooses a manager.

## Update and acceptance policy

Run `scripts/check-shell-update` before a Shell upgrade, or supply a trusted
gnome-shell deb as its only argument. It extracts the candidate privately
and exercises every reviewed resource and replacement. The installed
launcher also checks these resources on each login. Unknown content blocks
session launch. Return to GDM before applying an incompatible update.
Do not freeze security updates or accept new hashes automatically. Review
changed modules and authentication behavior, adapt the overlays, rerun
the tests and repeat the VM checks before accepting a new revision.
The check does not intercept unattended upgrades. Private GNOME interfaces
remain a maintenance risk and the package checks cannot prove runtime
compatibility.

Before release, require an independent review of PAM, Shell cancellation,
process isolation and guest recovery. Verify local and locked accounts,
expiry, failed and interrupted attempts, multiple users, session logout,
idle lock, suspend, keyring, power policy and console recovery. Test the
signed update and rollback path on fresh and upgraded machines. Exercise
Intel, AMD, NVIDIA and hybrid graphics, hotplug, docks, lid changes,
HiDPI, input methods, actual audio, touch and assistive devices on authorized
hardware. Confirm the lock covers every monitor during these transitions.
No physical machine is approved by a virtual test.
