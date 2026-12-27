# A5OS sign-in

Experimental GDM replacement for **Ubuntu Desktop 26.10, GNOME 51 on Wayland**.
The Rust/GTK4 frontend owns the screen and keyboard interaction. Ubuntu's
greetd runs PAM and starts sessions. Cage provides the greeter's Wayland
display and exits before GNOME starts.

**GDM stays installed and selected during development.** This project builds
an optional Debian package independently. It uses the parent A5OS version
and builder conventions. The transformation, signed channels and installation
media do not include it. Never install greetd just to preview the UI. Its
Debian package can change the default display manager.

## Preview without touching a login session

Run these commands from the repository root as an ordinary user. Use
`agent-job` for builds and tests where available. Start with the A5OS Rust
and GTK build dependencies. GTK 4.22 or later renders the embedded A5OS
boot wordmark directly from the shared SVG. Ubuntu 26.10 supplies GTK 4.24.
The preview also uses Xvfb, xauth, Openbox,
x11-utils, xdotool, dbus-daemon, ImageMagick, Ubuntu fonts and tesseract-ocr-eng.

```sh
cd display-manager
scripts/preview
```

Open `target/preview/1280x720-ready.png` and the adjacent images. The script
creates a private display, home, XDG directories and D-Bus session. It types
dummy text, checks masking and focus, exercises rejection, retry, switching,
unknown names and multiple users, then repeats at 360×480. Timings cover
entry into the program through GTK's first after-paint signal. They exclude
boot, compositor startup, PAM and GNOME.

For keyboard exploration **inside a disposable graphical session** run
`target/release/a5os-greeter --preview` or append `--multiple`. Only enter
sample text. The preview uses fictional local accounts, ignores password
contents and never connects to greetd. The first submission always fails,
the next simulates success and Enter restarts the demo. Esc exits.

## Real sign-in

- With one eligible account the frontend begins the PAM conversation
  immediately. A password prompt receives focus as soon as PAM requests
  it. Type and press Enter or click the lock. Esc clears the current entry.
  The account name and F2 shortcut appear together at the bottom.
- Multiple accounts open a focused username field. F2 or **Other account**
  cancels the current prompt and opens that field. Use **Ctrl+Alt+F3** for
  a separate console if sign-in fails. Recovery still requires an authorized
  account or the VM recovery environment.
- Eligibility uses local passwd entries in the UID range from login.defs
  (default 1000–60000), excluding root, the greeter and false/nologin shells.
  This snapshot is taken at launch. It cannot detect locked accounts or
  directory users. PAM enforces account restrictions. The UI can reveal
  local username membership to someone at the console.
- The production mode requires the unprivileged Ubuntu `_greetd` account,
  Wayland and a root peer on `GREETD_SOCK`. Only a PAM prompt enables reply
  input. A worker handles blocking I/O, visible and hidden challenges,
  informational messages, retries and cancellation. A prompt-free success
  requires explicit confirmation. Session arguments are fixed to Ubuntu's
  GNOME session with Wayland and Ubuntu desktop variables.
- GTK's password entry masks text. The frontend disables process dumps,
  clears the field on submission or switching, zeroes owned authentication
  replies and serialized request buffers, and never saves or logs credentials.
  GTK, the local socket, greetd and PAM necessarily process input in memory.
  Do not enable protocol traces or collect input recordings on real accounts.

## Build and validate

From this directory, `tests/check.sh` additionally needs rustfmt, Clippy,
ShellCheck, dpkg-dev and an Ubuntu GNOME installation with current APT indexes.

```sh
bash tests/check.sh
deb="target/dist/a5os-greeter_$(cat ../VERSION)_$(dpkg --print-architecture).deb"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb"
```

This runs Rust tests with a simulated Unix socket, lint, two builds with
byte comparison, payload checks, APT simulation and the packaged preview.
Use `scripts/build-deb` for the package alone. It ships the executable,
Cage launcher, this guide and an example config. There are no maintainer
scripts, PAM files, service overrides or changes to the system selection.
Cage is a dependency. greetd is a suggestion so activation stays explicit.

### Diskless VM test

On Ubuntu 26.10 amd64 with KVM, qemu-system-x86, busybox, libpam-modules
and the dependencies above, run after building the package.

```sh
bash tests/vm.sh
```

The test downloads Ubuntu packages via the host's configured APT indexes
without installing them. The running kernel's package must be available.
Set `KERNEL` to an available Ubuntu kernel release if necessary. It assembles
a temporary initramfs from selected system binaries, libraries and data.
QEMU has no disks, host directories or network. A synthetic account lives
only in guest RAM. The guest runs real greetd and pam_unix, the packaged
frontend and a nested Wayland Cage on Xvfb. It checks rejection, F2
cancellation, retry, the authenticated UID, session command and environment,
then the return of a fresh greeter after the test session exits. Look for
`A5OS_VM_OK`. Nested X11 and missing Xwayland diagnostics can occur.

The session executable is a probe. This test omits the GNOME desktop,
systemd/logind, the distribution's full PAM stack, DRM and real VT switching.
It cannot validate seat ownership, keyring unlock, accessibility services,
keyboard layouts, multi-monitor behavior, suspend or GNOME lock/unlock.
The frontend handles login only. GDM-specific features such as fast user
switching and remote login need separate evaluation.

## Deployment trial in a disposable Ubuntu Desktop VM only

1. Snapshot a fresh, fully updated Ubuntu 26.10 GNOME VM with GDM working.
   Keep the hypervisor console open. Verify an administrator can log in on
   Ctrl+Alt+F3. Confirm VT7 is free, check the guest keyboard layout and keep
   a recovery boot option available. Do not proceed on a machine in use.
2. Transfer the reviewed package to the VM and set `deb` to its absolute
   path. Inspect the APT simulation. Stop if it proposes removals. Install
   interactively and **keep gdm3 selected** when prompted.

   ```sh
   sudo apt-get --simulate --no-remove install "$deb" greetd
   sudo apt-get --no-remove install "$deb" greetd
   getent passwd _greetd
   cat /etc/X11/default-display-manager
   readlink -f /etc/systemd/system/display-manager.service
   ```

3. Review the Ubuntu greetd PAM files, the example and the package's
   original config. These commands assume a fresh guest with the stock
   config. Preserve any administrator changes separately. Stop if the
   backup exists. Never copy the test VM's account or PAM fixtures.

   ```sh
   sudo test ! -e /etc/greetd/config.toml.before-a5os &&
     sudo cp -a /etc/greetd/config.toml /etc/greetd/config.toml.before-a5os &&
     sudo install -m 0644 /usr/share/doc/a5os-greeter/examples/greetd.toml /etc/greetd/config.toml
   ```

4. Save work and sign out. From the separate console run
   `sudo dpkg-reconfigure greetd` and select **greetd**. Check the two paths
   from step 2 for `/usr/sbin/greetd` and `greetd.service`. Reboot the guest
   only if both agree. Avoid restarting a running display manager.
5. Check wrong and correct input, guest keyboard layout, a second account,
   lock/unlock, logout, reboot and console recovery. In GNOME verify
   `echo "$XDG_SESSION_TYPE $XDG_CURRENT_DESKTOP"` reports
   `wayland ubuntu:GNOME`. Check the Ubuntu Shell mode, keyring behavior,
   user services and desktop extensions before considering wider use.

## Roll back in the guest

Use the hypervisor snapshot for full restoration. Alternatively, log in
on Ctrl+Alt+F3 or boot once with `systemd.unit=multi-user.target` on the
kernel command line. Run `sudo dpkg-reconfigure gdm3` and select **gdm3**.
Restore the preserved config if you made the backup.

```sh
sudo cp -a /etc/greetd/config.toml.before-a5os /etc/greetd/config.toml
cat /etc/X11/default-display-manager
readlink -f /etc/systemd/system/display-manager.service
```

Expect `/usr/sbin/gdm3` and the GDM service (`gdm3.service` may resolve
to `gdm.service`). If they disagree, restore the snapshot. Otherwise reboot,
confirm graphical login via GDM, then optionally remove the experimental
packages after reviewing `apt-get --simulate remove a5os-greeter greetd`.
Keep GDM installed throughout.
