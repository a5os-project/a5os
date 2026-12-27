# A5OS sign-in

Experimental GDM replacement for **Ubuntu Desktop 26.10, GNOME 51 on Wayland**.
The Rust/GTK4 frontend owns the screen and keyboard interaction. Ubuntu's
greetd runs PAM and starts sessions. Cage provides the greeter's Wayland
display and exits before GNOME starts.

> [!WARNING]
> **VM trial only.** Sign-in, lock, suspend protection and keyring unlock
> worked with the GDM daemon package removed. The unlock integration uses
> private GNOME Shell 51 interfaces. A Shell update can prevent sign-in.
> Keep an independent recovery console and snapshot.

The project builds an optional Debian package independently. It uses the
parent A5OS version and builder conventions. The transformation, signed
channels and installation media do not include it. The host keeps GDM.
Never install greetd just to preview the UI. Its Debian package can change
the default display manager.

For a **complete GDM-free desktop trial**, follow [the testing package and
rollback guide](TESTING.md). It covers the separate eight-package build,
Ubuntu metapackage replacement, Shell updates and the hardware acceptance
checks. The instructions below for a standalone greeter keep GDM available.

## Preview without touching a login session

Run these commands from the repository root as an ordinary user. Use
`agent-job` for builds and tests where available. Start with the A5OS Rust
and GTK build dependencies. GTK 4.22 or later renders the embedded A5OS
boot wordmark directly from the shared SVG. Ubuntu 26.10 supplies GTK 4.24.
The preview also uses Xvfb, xauth, Openbox,
x11-utils, xdotool, dbus-daemon, ImageMagick, fonts-lato, Ubuntu fonts and tesseract-ocr-eng.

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
- **F1** opens options and clears partial input. **F3** toggles the US
  on-screen keyboard. **F4** requests spoken English instructions for the
  current step. Only fixed phrases go to Speech Dispatcher. **F6** cycles
  connected displays. **F7** toggles 2× scaling when the display has room
  for the prompt and keyboard. Large text and high contrast work separately.
  Restart and power off require confirmation and logind authorization.
- Cage starts with the first system layout and variant. Applying a layout
  cancels the conversation and restarts the isolated compositor. Choose
  System default to restore the initial mapping. No system preference changes.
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

## Locking without the GDM daemon

The login screen stays black. GNOME draws the signed-in user's wallpaper
under a translucent tint, with no view of open windows. The two prompts
share the A5OS wordmark, lock artwork, Lato type and Lumen's rounded query
geometry. The password field is transparent. There is no avatar, clock
page or swipe step. Escape clears input and cancels outstanding verification.
The username identifies the locked session. Sign out to change users.

- The example selects the dedicated `a5os-greetd` PAM service. Ubuntu's
  authentication, account and session stacks still apply. The standard
  GNOME Keyring PAM module unlocks the login keyring when its password
  matches. The greeter never opens the keyring.
- The build checks eight GNOME Shell resources and generates three adapted
  JavaScript source files under the package-owned `/usr/lib/a5os-greeter/shell`.
  It ships GNOME's notices and the GPL with the source. Before PAM and again
  before starting the desktop, the launcher compares the installed interfaces
  and package files with the reviewed versions. A failed check displays a
  retry action and console instructions. Preview it with `--preview --recovery`.
- A per-user lock protects a small environment file in the runtime directory.
  Only the Ubuntu Shell service reads it. Logout removes it. No session
  generates executable files in that directory. The Ubuntu Shell library
  and system display-manager unit remain intact.
- The adaptations connect GNOME's native ScreenShield to a password-only
  verifier and suppress fast user switching. GNOME retains the compositor
  grab, idle policy, logind lock state, suspend inhibitor and parental controls.
  These are private interfaces. Review upstream changes and retest before
  updating the digests. Never hold back Ubuntu security updates for this.
- The native password entry sends one answer over a private pipe to a
  single-use Rust PAM client running as the same unprivileged user. The
  client resolves its own UID, refuses root, checks both authentication
  and account policy, and returns only an exit status. It has no setuid
  bit, daemon, password argument or credential file. Shell ignores late
  replies after cancellation or a 90-second timeout. GTK, GNOME Shell and
  PAM necessarily hold input in memory. Managed runtime copies cannot be guaranteed to be erased.
- Test only local accounts with a nonempty password and default Ubuntu PAM.
  The unlock path rejects unsupported multi-step conversations. Biometrics,
  directory accounts, remote login, fast user switching, multiple concurrent
  graphical seats and password resets at unlock are outside this trial.
  Ubuntu GNOME Shell still depends on the GDM shared library and introspection
  bindings even when the daemon is absent.

## Build and validate

From this directory, `tests/check.sh` additionally needs rustfmt, Clippy,
ShellCheck, dpkg-dev, libpam0g-dev, gjs, libglib2.0-bin and an Ubuntu
GNOME installation with current APT indexes.

```sh
bash tests/check.sh
deb="target/dist/a5os-greeter_$(cat ../VERSION)_$(dpkg --print-architecture).deb"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb"
```

This runs Rust tests, simulated authentication and cancellation tests,
Shell resource checks, lint, two builds with byte comparison, payload
checks, APT simulation and the packaged preview. Use `scripts/build-deb`
for the package alone. It ships no maintainer scripts. Only the two
A5OS-specific PAM services and the optional Shell environment file hook
are added. Cage is a dependency. greetd is a suggestion so activation
stays explicit.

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

## Desktop VM results

On 2026-12-27 a disposable amd64 KVM guest used Canonical's Ubuntu 26.10
cloud image with the full `ubuntu-desktop` 1.577 package, kernel
7.3.0-23-generic, GNOME Shell 51.0-2ubuntu3, greetd 0.10.3 and Cage 0.3.1.
The guest omitted optional browser, mail, crash dump and telemetry packages.
This tested the greeter separately from the A5OS transformation. A synthetic
account first logged in with GDM to establish a login keyring.

The initial stock greetd test at `15ccaf1` failed to lock and left the
keyring locked. The revised tests used the A5OS PAM services and session
launcher. One snapshot had GDM masked. A second had `gdm3` removed.

| Check | Result |
| --- | --- |
| Sign-in | VT7 opened with password focus. PAM rejected an incorrect password and accepted the retry. F2 opened username entry. Logout and reboot returned to the greeter. |
| Desktop | A real Ubuntu Wayland session started. The Ubuntu Shell service, graphical session and LocalSearch ran. The existing login keyring reported `Locked=false`. |
| Lock | Super+L and logind locking worked. An incorrect password and an expired account with a correct password stayed locked. A valid retry returned to the same session. The unprivileged account check logged a debug message and enforced expiry. |
| Suspend | Deep sleep resumed locked. QEMU standard VGA showed the password prompt immediately after wake. A wrong password left `LockedHint=yes`. Correct input cleared it. |
| Graphics | With virtio VGA, both GDM and greetd trials needed a VT switch to redraw on wake and saw a kernel panic during power-off after suspend. The standard VGA guest rebooted successfully after suspend. |

The earlier trial also covered two local accounts and VT3 recovery. See [the validation report](VALIDATION.md) for subsequent full A5OS results,
including a power-off panic after suspend on standard VGA with both managers.
Physical GPUs, assistive hardware and real hardware suspend remain unverified.
Independent security review is outstanding.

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

3. Review both `/usr/lib/pam.d/a5os-*` files, the example and greetd’s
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
   user services and desktop extensions. In the synthetic user's terminal
   run these checks and record the graphical session ID.

   ```sh
   loginctl list-sessions
   systemctl is-active greetd
   systemctl is-active gdm  # expect inactive
   systemctl --user is-active graphical-session.target org.gnome.Shell@ubuntu.service
   gdbus call --session --dest org.freedesktop.secrets \
     --object-path /org/freedesktop/secrets/collection/login \
     --method org.freedesktop.DBus.Properties.Get org.freedesktop.Secret.Collection Locked
   ```

6. Lock with Super+L. From a separate guest console check
   `loginctl show-session ID -p LockedHint -p Type -p Service` with that ID.
   Expect `yes`, `wayland` and `a5os-greetd`. Check incorrect input, Escape
   and correct input. Repeat after suspend. Verify the same session remains
   and the hint clears only on successful unlock. Restore the snapshot if
   any check fails.

Ubuntu depends on `gdm3` through both desktop metapackages. Removing it in
a separate test snapshot also removed `ubuntu-desktop` and
`ubuntu-desktop-minimal`, which can affect future upgrades. Keep those
packages installed for the normal trial. Selecting greetd is sufficient to
stop using the GDM daemon. Do not run autoremove on a stripped test image.

## Roll back in the guest

Use the hypervisor snapshot for full restoration, especially if you removed
`gdm3` or masked its service. For the normal trial with GDM installed, log in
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
