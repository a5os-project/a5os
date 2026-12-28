# A5OS sign-in

Experimental GDM replacement for **Ubuntu Desktop 26.10, GNOME 51 on Wayland**.
The Rust/GTK4 frontend owns the screen and keyboard interaction. Ubuntu's
greetd runs PAM and starts sessions. Cage provides the greeter's Wayland
display and exits before GNOME starts. Only the greeter uses GTK's
`no-portals` setting. It can draw the password prompt without waiting for
desktop portal services. The greeter uses its own stylesheet over GTK’s
Empty theme. GTK still provides the input widgets and accessibility tree.
The greeter requests the accessibility bus and begins the single-account
compatibility check while building the window. Input waits for a live PAM
prompt. The signed-in desktop keeps its normal theme and portal settings.

The launcher keeps the sign-in console black between Cage and GNOME. It
routes their output to the journal under `a5os-greeter` and `a5os-session`
and leaves the controlling terminal in place. If the journal is unavailable,
the session still starts. Authentication prompts and recovery instructions
stay visible in the graphical interface.

> [!WARNING]
> **Experimental.** Sign-in, lock, suspend protection and keyring unlock
> worked with the GDM daemon package removed. The unlock integration uses
> private GNOME Shell 51 interfaces. A Shell update can prevent sign-in.
> Keep an independent recovery console and snapshot.

A5OS 0.13 ships `a5os-greeter` and `a5os-session-base` through the
standard build and update channels. The source transformation and installed
target wizard select greetd for the next boot. Upgrading an existing GDM
installation through APT requires a separate [activation step](TESTING.md).
Keep GDM installed for recovery on existing machines. The greeter can also
be built and previewed independently. Do not install greetd for a preview.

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
  while GTK builds the window. Options and the on-screen keyboard are built
  on first use. A password prompt receives focus as soon as PAM requests
  it. Type and press Enter or click the lock. The field clears immediately
  and stays in place. A small progress ring appears for slower checks.
  Input resumes only when PAM requests a response. Esc clears the current entry.
  A Caps Lock warning uses the space below the field when there is no
  authentication or recovery message to show. Temporary Options feedback
  clears when you type or switch panels. It cannot cover these warnings.
  The account name and F2 shortcut appear together at the bottom.
- **F1** opens options and clears partial input. **F3** toggles the US
  on-screen keyboard. **F4** requests spoken English instructions for the
  current step. Only fixed phrases go to Speech Dispatcher. **F6** cycles
  connected displays. **F7** toggles 2× scaling when the display has room
  for the prompt and keyboard. Large text and high contrast work separately.
  Restart and power off open a separate confirmation with Cancel focused.
  Esc returns to Options. Both actions still require logind authorization.
- Cage starts with the first system layout and variant. Applying a layout
  cancels the conversation and restarts the isolated compositor. Choose
  System default to restore the initial mapping. Leaving Options discards
  an unapplied choice. No system preference changes.
- Multiple accounts open a focused username field. F2 or **Other account**
  cancels the current prompt and opens that field. On single-account systems
  Esc returns from username entry to the password prompt. Use **Ctrl+Alt+F3** for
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
  before starting the desktop, a Rust helper reads the installed Shell library
  as data and checks the eight modules and three overlays against the same
  reviewed digests used by the build. Each check reads the files afresh.
  A failed check displays a retry action and console instructions.
  Preview it with `--preview --recovery`.
- A separate optional overlay selects a smaller copy of the bundled Horizon
  wallpaper when every display can use it at native resolution. The session
  checks both GNOME's background module and the generated file against their
  reviewed digests. A mismatch skips this optimization. GNOME loads the
  original image if a smaller copy is unavailable.
- The date menu connects to the calendar server on first open. Locking
  still removes the event source. A mismatch in the date menu or its
  generated overlay restores GNOME's normal eager loading independently
  of the wallpaper and lock modules.
- The Rust session launcher holds a per-user lock while GNOME runs. It
  protects a small environment file in the runtime directory.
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
then the return of a fresh greeter after the test session exits. It checks
the guest's VT7 text buffer while the greeter runs and after the session
probe emits diagnostics. Look for `A5OS_VT_QUIET` and `A5OS_VM_OK`.
The separate serial test console can show nested X11 diagnostics.

The packaged Rust launcher runs both compatibility checks, creates the
private Shell environment and removes it at logout. A probe stands in for
GNOME and a fixture supplies the systemd environment file listing. This test
omits the GNOME desktop, systemd/logind, the full Ubuntu PAM stack and DRM.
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

## Deployment and recovery

See [the installation, recovery and update guide](TESTING.md). Use the
session base package to supply the greetd service configuration. The
example configuration in the greeter package is for reference only.
