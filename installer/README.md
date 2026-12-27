# A5OS installer

A keyboard-driven Rust wizard for dedicated installation media. The computer
starts at a text console and powers off after installation. The installed
system boots to the A5OS desktop. This directory contains the wizard and its
boot integration. A bootable ISO and a complete VM installation still need
independent validation.

## Try the wizard safely

Run from this directory on Ubuntu 26.10, in a terminal at least 60 × 18.
If the terminal shrinks below that size during setup, resize it to resume
with your answers intact. Ctrl+C still cancels.

```sh
agent-job cargo build --release --locked
./target/release/a5os-installer --preview
```

The default preview offers one fictional 512 GiB disk. Use a made-up password.
Up and Down select a disk. Enter accepts the displayed default in an empty
field. Use Left, Right, Home, End and Delete to edit visible text. Backspace
and Ctrl+U also work in masked fields. Ctrl+U clears the whole answer.
Esc goes back and clears any passwords. Ctrl+C cancels before confirmation. Enter
`ERASE /dev/vda` on the last **preview** page to finish the simulation. Preview
never probes physical disks, writes configuration or starts Subiquity.

The installer console uses the US keyboard. The chosen keyboard layout takes
effect in the installed desktop. Input currently supports printable ASCII.
Choose a locale like `da_DK`, a keyboard code like `dk`, and an IANA zone
like `Europe/Copenhagen`. Login names must start with a lowercase letter.

**Real installation erases the entire selected disk.** The current direct
layout is unencrypted and replaces all partitions. Back up files first.
Mounted disks, active swap, mapped volumes, USB, removable, hot-pluggable and
read-only devices are excluded. A suitable internal disk needs at least 32 GiB
and a stable udev ID_SERIAL without wildcard characters. The final prompt
requires the exact device path. A second inventory must still match the path,
size, model and serial. Subiquity receives both the exact path and serial.
There is no automatic choice of a replacement disk.

## Integrate with Casper

Use separate roots for the installer and the installed system. Keep Ubuntu's
signed boot chain and kernel. Work in a disposable image builder. Do not copy
this installer into an installed desktop or put any user data on the ISO.

1. Prepare a console-only Ubuntu 26.10 Casper root with systemd, snapd,
   util-linux, udev, kbd, console-setup, locales, tzdata, xkb-data, curl,
   coreutils and the signed classic Subiquity snap and its base. Keep the
   server, Curtin and offline installation pool. Omit GDM, Ubuntu desktop
   bootstrap, automatic console login, SSH and any other install launchers.
   Disable external cloud-init configuration on this ephemeral root, including
   removable NoCloud seeds. Supply no autoinstall answers on the media.
2. Build the release executable above. Set `ROOT` to the absolute path of
   this extracted installer root. Stage before compressing it. Use a fresh
   build tree with trusted directories and preserve root ownership on the ISO.

   ```sh
   touch "${ROOT:?}/.a5os-installer-root"
   ./stage.sh "$ROOT"
   ```

   The helper consumes the staging marker, masks graphical login and the tty1
   getty, and inhibits both snap-generated Subiquity services. The engine is
   never enabled at boot. Its only start request comes after confirmation.
   Do not rely on the kernel's `autoinstall` flag as a confirmation mechanism.
3. Follow [desktop package selection](#desktop-package-selection) before compressing the target. Put the console root in `casper/filesystem.squashfs`. Place a separate
   A5OS target in `casper/a5os.squashfs`, with the complete desktop packages,
   signed Chromium seed, target-side hardware provisioning and no personal
   account. Write the text `A5OS` to `.disk/a5os-installer`. Preserve the
   original kernel metadata and use this single entry in
   `casper/install-sources.yaml`. Substitute the actual uncompressed target
   size in bytes and verify the kernel metapackage against the original ISO.

   ```yaml
   version: 2
   kernel:
     default: linux-generic-hwe-26.04
   sources:
     - id: a5os
       default: true
       variant: desktop
       type: fsimage-layered
       path: a5os.squashfs
       size: REPLACE_WITH_INTEGER
       name: {en: A5OS}
       description: {en: A5OS desktop and development tools}
       locale_support: langpack
       preinstalled_langs: []
   ```

4. Boot the installer entry directly. Preserve the signed kernel and matching
   Casper initrd paths. Use the same arguments for loopback boot. Remove
   desktop and unattended fallback entries.

   ```text
   linux /casper/vmlinuz boot=casper layerfs-path=filesystem.squashfs a5os.install=1 autoinstall systemd.unit=a5os-installer.target quiet ---
   initrd /casper/initrd
   ```

5. The wizard checks the kernel flags, root privileges, ephemeral overlay,
   ISO9660 mount, RAM-backed runtime, media marker, source catalog and absence
   of existing plans. Cancellation or a failed check leaves the engine idle.
   Reboot to start over. After confirmation it writes a private plan to
   `/autoinstall.yaml`, creates a readiness marker and starts a dedicated
   Subiquity server unit. The console displays status from the local Unix
   socket. Never interrupt a running disk installation.

### Desktop package selection

Build the target separately with all ten matching A5OS Debian packages.
Include `a5os-session-base`, `a5os-greeter` and their dependencies. Omit
gdm3 and the Ubuntu desktop metapackages from a fresh target. Ubuntu's
gnome-shell recommends gdm3. When assembling a new root without GDM,
pass `gdm3-` alongside the ten packages to suppress that recommendation.
Never pass this removal request on a machine with GDM installed. Preserve
GNOME's libgdm and introspection dependencies. The wizard checks the lock
adapter and selects greetd inside the target before unlocking the new account.
Keep greetd masked on the ephemeral console root only.

Include the matching A5OS build of `xdg-desktop-portal-gnome` and Ubuntu's
`xdg-desktop-portal-gtk`. The latter handles file selection. Keep the shared
Ubuntu Shell extensions package. A5OS diverts Desktop Icons and omits it
from the session. Exclude Nautilus, nautilus-data and nautilus-sendto from
the target and offline package seed. Run `bash display-manager/tests/testing.sh`
against the built set to check minimal, recommended and image dependencies.
Use the target's APT indexes and dpkg state when generating exclusions via
`/usr/bin/python3 -I /usr/share/a5os/cleanup.py apt`. Pass each output line as
one additional argument to APT. Keep the session base's `packagekit-installer`
provision and seed App Center so APT does not pull in a second desktop.
Do not pre-create a Desktop directory in the account skeleton.

Include `a5os-apps` and its runtime dependencies in the target, including
libmpv, Poppler, ImageMagick, Tesseract and UDisks2. Check the packaged launchers
and file associations on the first desktop login. Keep graphical apps out
of the installer console root. Start with Ubuntu’s minimal desktop and omit
the extended app set, including LibreOffice and Transmission. Omit Firefox
and Thunderbird from both the package list and the signed Snap seed. Include Chromium
and Ubuntu App Center. Never copy a workstation's Snap data or snapshots.
The image cleanup checks for Ghostty and its launcher before removing Ptyxis.

Before creating `a5os.squashfs`, use the following command **inside the
disposable target chroot**. Keep the build host and installer root separate.

```sh
/usr/bin/python3 -I /usr/share/a5os/cleanup.py image C
/usr/bin/python3 -I /usr/share/a5os/check-harbor.py
apt-get check
```

This applies the same named package removals as the transformation without
accessing user settings. In image mode, manual APT flags describe the build
environment, so the helper removes named optional apps even when marked
manual. Check that Editor, Preview, Player, Files, Ghostty, Flow, Calculator
and Disks are present and that the duplicate GNOME editors, viewers and
terminals are absent. Keep Clang, clangd, the LLVM shared library, Node.js
and Openbox. Omit the extra LLVM and Clang tools, Sysprof, Node.js and desktop
help content, and the Openbox configuration GUI. The helper also drops
automatically installed Flatpak and GTK4 VTE libraries when unused.

A5OS Welcome replaces GNOME Initial Setup. The helper checks for Welcome and
its GNOME session unit before removing the old wizard. Image preparation
allows an empty account database because the installer provisions the first
local user before boot. Test that the account can sign in, Welcome opens once
and Finish suppresses it on the next login. Never ship a target that relies
on GNOME Initial Setup to create its first account.

Leave Pinyin and Cangjie out of the generic desktop.
Provide `ibus-libpinyin`, `ibus-table-cangjie-big`, `ibus-table-cangjie3`,
`ibus-table-cangjie5` and their dependencies in the signed offline pool.
For a Chinese locale the Rust wizard requests them through Subiquity.
Its first late command runs the cleanup helper via Curtin inside the mounted
target with the selected locale. Test both Chinese and non-Chinese installs
offline. Verify the default app store, keyboard input and Clang in the
installed system. The plan tests alone do not verify a bootable image.

### Account provisioning

The Rust wizard hashes the password with a random salt using Linux SHA512-crypt.
The plaintext is masked and the input buffers are zeroed on drop. Subiquity
keeps a copy of the installation plan in logs, so the plan specifies a locked
password field. A root-only file in `/run/a5os-installer` contains the hash.
The final Curtin command enables `a5os-boot-label.service` in the installed
system. It checks the active firmware entry on first boot and relabels only
a matching Ubuntu shim for the target's own EFI and GRUB filesystems. It
preserves the boot path, entry number and order. Image assembly and the
installer environment never run the label helper.

The password command requires a mounted A5OS target, feeds the file to the target's
`chpasswd --encrypted` on standard input and deletes it on success. No password
or hash is passed in process arguments, the YAML plan or console output.

Pin a tested Subiquity revision that creates users during postinstall before
running late commands. See [the upstream installation sequence](https://github.com/canonical/subiquity/blob/b11cdcab7dfd79b87bec90da92933d9bfb949848/subiquity/server/controllers/install.py#L683-L795).
A revision that defers identity creation to cloud-init is incompatible.
Failure to set the password fails the late command. No automatic login is set.

## Check a build

```sh
cargo fmt --check
agent-job cargo clippy --locked --all-targets -- -D warnings
agent-job cargo test --release --locked
shellcheck stage.sh
```

The tests cover filtering synthetic disks, changed devices, boot guards,
source validation, account input, hidden passwords, typed confirmation and
cancellation. Preview tests drive the built binary through a private
pseudo-terminal using util-linux `script`, including typo recovery at 60 × 18
and cancellation below the minimum size. None runs the installation engine.

Before distributing media, boot a disposable VM with only a blank virtual disk
of at least 40 GiB and an explicit virtio serial. Check that the installer
owns tty1, the upstream server and client remain inactive, cancelling leaves the
disk untouched, and removing or changing the disk blocks installation. Repeat
with two disks and verify the unselected disk remains unchanged. Complete an
offline installation, detach the ISO and check login, Welcome, default apps,
networking and updates. Validate UEFI and Secure Boot separately. Confirm
installer logs contain no credentials.
