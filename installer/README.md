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
never probes physical disks, mounts media or runs the deployment engine.

The installer console uses the US keyboard. The chosen keyboard layout takes
effect in the installed desktop. Input currently supports printable ASCII.
Choose a locale like `da_DK`, a keyboard code like `dk`, and an IANA zone
like `Europe/Copenhagen`. Login names must start with a lowercase letter.

**Real installation erases the entire selected disk.** The current direct
layout is unencrypted and replaces all partitions. Back up files first.
Mounted disks, active swap, mapped volumes, USB, removable, hot-pluggable and
read-only devices are excluded. A suitable internal disk needs at least 32 GiB
and a stable udev ID_SERIAL without wildcard characters. The final prompt
requires the exact device path. The installer rechecks the path, size, model,
serial and kernel disk sequence immediately before partitioning. If a disk
disappears or changes, installation stops.

## Integrate with Casper

Use a disposable image builder with separate roots for the console and
desktop. The [Rust deployment engine](src/backend/engine.rs) runs inside
the wizard. Neither root needs Subiquity, Curtin, snapd or a Snap seed.
Keep Ubuntu's signed amd64 kernel, boot chain and matching Casper initrd.
Authenticate the Ubuntu base and the finished ISO separately. The checksum
below detects a damaged payload on the medium.

1. Prepare a console-only Ubuntu 26.10 Casper root with systemd, udev,
   util-linux, fdisk, dosfstools, e2fsprogs, rsync, coreutils, kbd,
   console-setup, locales, tzdata and xkb-data. Include loop, SquashFS,
   overlay, ISO9660, FAT, ext4 and storage drivers. Disable external
   cloud-init configuration, automatic login and SSH. Omit graphical
   sessions, automatic partitioners and other installer launchers.
2. Build the release executable above. Set `ROOT` to the absolute path of
   this extracted installer root. Stage before compression. Use a fresh
   build tree with trusted directories and preserve root ownership.

   ```sh
   touch "${ROOT:?}/.a5os-installer-root"
   ./stage.sh "$ROOT"
   ```

   The helper rejects Snap payloads and missing tools, consumes the marker,
   selects the installer target and masks graphical login and the tty1 getty.
3. Put the console root in `casper/filesystem.squashfs`. Prepare the
   [desktop root](#desktop-package-selection) separately. Compress the
   **complete** desktop filesystem into `casper/a5os.squashfs`, preserving
   owners, hard links and extended attributes. Use a single filesystem,
   without an overlay delta. From the root of the ISO build tree run

   ```sh
   mkdir -p .disk
   echo A5OS > .disk/a5os-installer
   sha256sum casper/a5os.squashfs | cut -d' ' -f1 > casper/a5os.squashfs.sha256
   ```

   Write the following catalog to `casper/install-sources.yaml`.

   ```yaml
   version: 2
   sources:
     - id: a5os
       default: true
       variant: desktop
       type: fsimage
       path: a5os.squashfs
   ```

4. Boot the wizard directly using the same parameters for loopback boot.
   Remove unattended and desktop fallback entries.

   ```text
   linux /casper/vmlinuz boot=casper layerfs-path=filesystem.squashfs a5os.install=1 systemd.unit=a5os-installer.target quiet ---
   initrd /casper/initrd
   ```

The wizard requires UEFI, root privileges, the installer boot flags, an
ephemeral overlay, an ISO9660 mount, RAM-backed runtime, the media marker and
the single source above. An `autoinstall` argument, an existing answer file
or an earlier run's state blocks installation. Cancel before confirming to
leave the disks untouched. Reboot to start over.

### Desktop package selection

Build the target separately with all ten matching A5OS Debian packages.
Include the Ubuntu kernel, modules and matching initramfs, `shim-signed`,
`grub-efi-amd64-signed`, GRUB tools, `update-initramfs`, systemd, sudo,
passwd, APT, Python, locales, tzdata and the desktop's dependencies. Prepare
a normal installed system with NetworkManager, a locked root account and
no personal accounts, machine-specific identifiers or live-session services.
Keep the installer out of this filesystem.

Use the target's package indexes and dpkg state to generate exclusions with
`/usr/bin/python3 -I /usr/share/a5os/cleanup.py apt` from the staged package.
Pass each output line as an additional argument to APT alongside the ten
packages and `gdm3-` in the empty target. Preserve GNOME's libgdm and
introspection dependencies. Include the A5OS GNOME portal and Ubuntu GTK
portal. Harbor handles file selection. Keep the shared Ubuntu Shell
extensions package. Exclude Nautilus, Ubuntu desktop metapackages, Firefox,
Thunderbird, Snap applications and snapd. Run
`bash display-manager/tests/testing.sh` from the project root to verify
minimal, recommended and image dependency resolution.

Before compression, use the following commands as root **inside the
disposable target** while it still has network access. The browser step
installs the system Flathub remote, stable Chromium and its runtimes. Keep
the entire system Flatpak installation, including its exported launchers.

```sh
/usr/bin/python3 -I /usr/share/a5os/cleanup.py image C
/usr/bin/python3 -I /usr/share/a5os/browser.py apply
/usr/bin/python3 -I /usr/share/a5os/browser.py verify
/usr/bin/python3 -I /usr/share/a5os/snap_migration.py verify
/usr/bin/python3 -I /usr/share/a5os/check-harbor.py
apt-get check
apt-get --download-only --no-remove -y install ibus-libpinyin \
    ibus-table-cangjie-big ibus-table-cangjie3 ibus-table-cangjie5
```

Keep the matching authenticated APT indexes and downloaded archives under
`/var/cache/apt/archives` in the target. For a Chinese locale the engine
installs the input packages and dependencies with `--no-download`. Test
both Chinese and non-Chinese installations offline. Image cleanup removes
the same named desktop duplicates as the transformation, even when marked
manual in the builder. Keep A5OS Welcome and its session unit. The installer
creates the first account before boot. Run hardware-specific driver detection
only on the installed system.

### Deployment and account creation

After exact confirmation, the wizard verifies the desktop image digest,
mounts it read-only, checks its contents and size and repeats disk discovery.
The engine writes GPT with a 1 GiB FAT32 EFI System Partition and an
unencrypted ext4 root using the remaining disk. It copies the full image with
rsync, writes UUID-based mounts, configures the locale, keyboard, time zone
and hostname, verifies the desktop and selects greetd in the target.

The installer service has private mount and network namespaces. The engine
regenerates the initramfs and installs Ubuntu's signed shim and GRUB,
including the removable boot path, without writing firmware variables.
It enables `a5os-boot-label.service` for the first installed boot. The
service relabels only a matching active Ubuntu firmware entry.

The wizard creates a local administrator with a home directory and passes
a salted SHA512-crypt hash directly to `chpasswd --encrypted` on standard
input. The account stays locked until this last step succeeds. There is
no automatic login or password file. Installation diagnostics stay in
`/run/a5os-installer/install.log` on private live storage.

Keep power connected. After partitioning starts, a failure can leave a
partially written disk. On success the wizard syncs and unmounts the target
and requests power off. Remove the installation medium before booting again.

## Check a build

Run from this directory.

```sh
cargo fmt --check
agent-job cargo clippy --locked --all-targets -- -D warnings
agent-job cargo test --release --locked
shellcheck stage.sh tests/vm.sh
agent-job bash tests/vm.sh
```

The unit and pseudo-terminal tests cover disk filtering, changed devices,
boot guards, account input, hidden passwords, typed confirmation, small
terminals and cancellation. The rootless VM test needs QEMU with KVM, OVMF,
python3-pexpect, BusyBox, squashfs-tools, zstd, the partitioning utilities,
rsync and Ubuntu's signed GRUB and shim files. It downloads cpio, genisoimage
and the matching Ubuntu kernel into a temporary directory. It exercises
cancellation, two disposable disks, filesystem deployment, account creation
and a second UEFI boot to a GRUB fixture. Desktop configuration, locale
generation, initramfs generation and the GRUB menu use test substitutes.

Before distributing media, boot a complete ISO in a disposable UEFI guest.
Check tty1, disk replacement, checksum failure and cancellation before any
write. Install offline, detach the ISO and check login, Welcome, default apps,
Chromium, Software, firmware discovery, networking and updates. Validate
Secure Boot on its own and check that installer logs contain no credentials.
