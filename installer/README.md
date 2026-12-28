# A5OS installer

A5OS boots to a four-step Rust console wizard. The live environment stays
offline and powers off when installation finishes. The diskless preview and
the deployment fixture below are for testing. A full desktop image still
needs separate installation and first-boot validation.

<p align="center">
  <a href="../artwork/previews/installer-disk.png"><img src="../artwork/previews/installer-disk.png" width="48%" alt="Disk selection with one fictional 512 GiB Preview SSD"></a>
  <a href="../artwork/previews/installer.png"><img src="../artwork/previews/installer.png" width="48%" alt="Region settings with US English, US keyboard and UTC selected"></a>
</p>

## Try the wizard safely

Run from this directory on Ubuntu 26.10, in a terminal at least 60 × 18.
Use fictional details. Preview never scans physical disks, mounts media
or starts deployment.

```sh
agent-job cargo build --release --locked
./target/release/a5os-installer --preview
```

| Step | What to do |
| --- | --- |
| Disk | Choose with Up or Down and press Enter. Preview offers a fictional 512 GiB SSD. |
| Region | Press Enter for US English, US keyboard and UTC. To change one, select the row and type a name or code, such as `Danish`, `dk` or `Copenhagen`. Press Enter to choose a result. |
| Account | Enter a login starting with a lowercase letter, then enter your password twice. The display name defaults to the login and the computer name to `a5os`. Use Tab to edit either. |
| Review | Check the device path, model, serial suffix and settings. F10 finishes the preview. On installation media **F10 erases the selected disk and installs A5OS**. Repeated Enter presses cannot start installation. |

<p align="center">
  <a href="../artwork/previews/installer-account.png"><img src="../artwork/previews/installer-account.png" width="48%" alt="Account page with a fictional name and empty password fields"></a>
  <a href="../artwork/previews/installer-review.png"><img src="../artwork/previews/installer-review.png" width="48%" alt="Review page with the fictional SSD and F10 to finish the preview"></a>
</p>

With the defaults, setup takes five Enter presses and F10. The console uses
the US keyboard throughout setup. The selected layout applies to the installed
system. Fields accept up to 128 printable ASCII characters. A password can be
one character long. Both entries must match and contain a non-space character.
Choose a strong, unique password for a real account.

Use Left, Right, Home, End and Delete to edit visible text. Backspace and
Ctrl+U work in masked fields too. Ctrl+U clears the field. Esc goes back
and clears both password entries. Ctrl+C cancels before confirmation.

The installer sizes the console font to the framebuffer on tty1. Compact
terminals get a shorter header. Below 60 × 18, setup pauses and retains your
answers until the terminal is enlarged. Ctrl+C still cancels. Once disk
writes start, resizing cannot interrupt installation.

**Real installation erases the entire selected disk.** The layout is
unencrypted and replaces all partitions. Back up files first. The installer
excludes mounted disks, active swap, mapped volumes, USB, removable,
hot-pluggable and read-only devices. It requires an internal disk of at
least 32 GiB with a stable udev ID_SERIAL without wildcard characters.
Immediately before partitioning it rechecks the path, size, model, serial,
kernel disk sequence and active volumes. A change stops installation.

### Diskless UEFI preview

Run `agent-job bash tests/preview-iso.sh` to build
`../dist/a5os-preview-amd64.iso`. Attach it as a CD to a disposable amd64
UEFI VM without disks. The guest runs only `--preview` and powers off two
seconds after completion or cancellation. The ISO contains no desktop
payload. Do not distribute it as installation media.

The builder uses BusyBox, kbd, console-setup-linux, gzip, locales, iso-codes,
xkb-data, tzdata, zstd, dosfstools and the installed signed shim and CD GRUB.
It downloads mtools, genisoimage and the matching signed kernel into a
temporary directory. Test ordinary UEFI and Secure Boot separately.

## Integrate with Casper

Use a disposable image builder with separate roots for the console and
desktop. The [Rust deployment engine](src/backend/engine.rs) runs inside
the wizard. Neither root needs Subiquity, Curtin, snapd or a Snap seed.
Keep Ubuntu's signed amd64 kernel, boot chain and matching Casper initrd.
Authenticate the Ubuntu base and the finished ISO separately. The checksum
below detects a damaged payload on the medium.

1. Prepare a console-only Ubuntu 26.10 Casper root with systemd, udev,
   util-linux, fdisk, dosfstools, e2fsprogs, squashfs-tools, coreutils, kbd,
   console-setup-linux, gzip, locales, iso-codes, tzdata and xkb-data. Include loop, SquashFS,
   overlay, ISO9660, FAT, ext4 and storage drivers. Disable external
   cloud-init configuration, automatic login and SSH. Omit graphical
   sessions, automatic partitioners and other installer launchers.
2. Build the release executable above. The builder needs `ckbcomp` from
   console-setup to compile the US keymap. Set `ROOT` to the absolute path of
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
   without an overlay delta. Omit the top-level `lost+found` directory.
   The new ext4 filesystem supplies its own. Use a fresh output directory,
   set `DESKTOP` to the prepared target root and run from the ISO build tree

   ```sh
   mksquashfs "${DESKTOP:?}" casper/a5os.squashfs -noappend -comp zstd \
       -b 1M -Xcompression-level 4 -e lost+found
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
   Remove unattended and desktop fallback entries. Keep `splash` off the
   live command line so the console goes directly to A5OS.

   ```text
   linux /casper/vmlinuz boot=casper layerfs-path=filesystem.squashfs a5os.install=1 systemd.unit=a5os-installer.target quiet logo.nologo plymouth.enable=0 systemd.show_status=false ---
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

### Prepare a reusable boot image

Prepare `en_US.UTF-8` with `locale-gen` in the desktop root. The installer
keeps already generated locales and generates a new choice when needed.

To avoid rebuilding the initramfs during a default installation, prepare
one generic kernel and matching initramfs **inside the disposable target**.
Set `k` to the exact installed kernel version including `-generic`. Use the
target's dracut and verify the image has the required storage, filesystem,
firmware and display support. Exclude host devices, machine identifiers,
host root arguments and resume configuration. Inspect with `lsinitrd` and
boot-test the exact pair on the intended hardware before adding the marker.

```sh
cd /
dracut --no-hostonly --no-hostonly-cmdline --force "/boot/initrd.img-${k:?}" "$k"
lsinitrd "/boot/initrd.img-$k"
# Only after testing this pair
sha256sum "boot/vmlinuz-$k" "boot/initrd.img-$k" > usr/share/a5os/generic-initramfs.sha256
```

The marker is a builder assertion inside the authenticated desktop image.
It applies only to US English with the US keyboard. The engine requires a
single matching generic pair, a module index and both SHA-256 digests to
match after configuration. Missing or changed inputs, multiple kernels or
other regional settings trigger the normal `update-initramfs` rebuild.

### Deployment and account creation

While you choose settings, a Rust worker reads the ISO and checks the
desktop SHA-256. Only after the digest matches does it mount the source
read-only in a temporary private mount namespace to measure disk space.
The mount disappears with the worker. F10 waits for any remaining checks.
The installer rechecks both media files, the boot environment, desktop
contents, available space and disk identity before the first write.

The engine writes GPT with a 1 GiB FAT32 EFI System Partition and an
unencrypted ext4 root using the remaining disk. It extracts the verified
SquashFS directly with four workers, a 256 MiB cache budget and strict
metadata and write checks. It writes UUID-based mounts, configures the
region and hostname, verifies the desktop and selects greetd.

The installer service has private mount and network namespaces. It installs
signed shim and GRUB, including the removable boot path, without writing
firmware variables. On a fresh target GRUB stages its modules and translations
in RAM and the installer copies them to disk before generating the boot menu.
Existing GRUB directories with files use normal GRUB installation. The
engine enables `a5os-boot-label.service` for the first installed boot. The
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
shellcheck stage.sh tests/*.sh
agent-job bash tests/vm.sh
```

The unit and pseudo-terminal tests cover device replacement, boot guards,
password masking, F10 confirmation, search, resizing and cancellation.
The rootless VM test needs QEMU with KVM, OVMF with Microsoft keys,
python3-pexpect, BusyBox, squashfs-tools, kbd, console-setup, zstd, the
partitioning utilities and Ubuntu's signed GRUB and shim. It downloads cpio,
genisoimage and the matching Ubuntu kernel into a temporary directory.
It verifies cancellation and rejection of corrupted media before any write,
deploys to one of two disposable disks, checks hard links, modes and account
creation, then starts the installed disk with Secure Boot through GRUB.
The fixture substitutes for the desktop, locale generation, initramfs and
boot menu. It does not boot an installed desktop kernel.

### Time a desktop candidate

Use an authenticated, complete desktop SquashFS with the adjacent
`.sha256` file described above. These tests also require xorriso and enough
disk-backed temporary space for another copy of the image and a deployment.
They run the release installer offline on four virtual CPUs with 6 GiB RAM,
a read-only virtual ISO and a fresh 40 GiB sparse target using direct I/O.
The live console is the test initramfs. The guest uses a fictional account.

```sh
agent-job bash tests/vm.sh --benchmark /absolute/path/to/a5os.squashfs
agent-job bash tests/vm.sh --benchmark-typed /absolute/path/to/a5os.squashfs
```

The first run sends the defaults and account immediately. The second types
at four keys per second to measure overlap with image checks. Both report
setup time, time from F10 through filesystem sync and unmount, and their
sum. A run taking **10 seconds or longer after F10** fails the performance
check after deployment. The test never interrupts writes to meet the goal.
Repeat on the intended hardware and record the image size, CPU, storage,
media speed and cold and warm runs. A passing fixture is insufficient to
establish a desktop installation time. Neither timing includes boot or
first login.

Before distributing media, boot a complete ISO in a disposable UEFI guest.
Check tty1, disk replacement, checksum failure and cancellation before any
write. Install offline, detach the ISO and check login, Welcome, default apps,
Chromium, Software, firmware discovery, networking and updates. Validate
Secure Boot on its own and check that installer logs contain no credentials.
