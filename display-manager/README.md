# A5OS sign-in

Sign-in and lock screen for **Debian 14 with GNOME 51 on Wayland**.
The Rust/GTK4 frontend owns the screen and keyboard interaction. Debian's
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
> The unlock integration uses private GNOME Shell 51 interfaces and still
> needs an independent security review. Keep a recovery console available.

The standard build ships `a5os-greeter`, `a5os-session-base` and
[`a5os-session`](../desktop/session/README.md) together. Debian's greetd package
selects itself as the display manager. A5OS has no other one. `a5os-greeter`
conflicts with `gdm3`, because GNOME Shell recommends it and APT would
otherwise add it. GNOME Shell still needs the small library `gir1.2-gdm-1.0`.
Nothing in sign-in or locking contacts a GDM service. The greeter can also be
built and previewed independently. Do not install greetd for a preview.

## Preview without touching a login session

Run these commands from the repository root as an ordinary user. Use
`agent-job` for builds and tests where available. Start with the A5OS Rust
and GTK build dependencies. GTK 4.22 or later renders the embedded A5OS
boot wordmark directly from the shared SVG. Debian 14 supplies GTK 4.24.
The build uses python3-gi, gir1.2-gdkpixbuf-2.0 and librsvg2-common to
render the A5OS arrow and text cursor at 1× and 2×. The greeter embeds both
sizes so the pointers also work without an installed desktop icon theme.
The preview also uses Xvfb, xauth, Openbox,
x11-utils, xdotool, dbus-daemon, ImageMagick, and tesseract-ocr-eng.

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
  The footer shows the account name. **Other account** only appears when
  more than one eligible account exists.
- **F1** opens options and clears partial input. **F3** toggles the US
  on-screen keyboard. **F4** requests spoken English instructions for the
  current step. Only fixed phrases go to Speech Dispatcher. **F6** cycles
  connected displays. At startup and when switching displays, the greeter
  requests the highest advertised refresh rate at the current resolution.
  For a disabled screen it uses the preferred resolution. If the compositor
  rejects the rate, the greeter can still switch screens using the default
  mode. These settings last only for sign-in.
  **F7** toggles 2× scaling when the display has room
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
- The production mode requires the unprivileged `_greetd` account,
  Wayland and a root peer on `GREETD_SOCK`. Only a PAM prompt enables reply
  input. A worker handles blocking I/O, visible and hidden challenges,
  informational messages, retries and cancellation. A prompt-free success
  requires explicit confirmation. Session arguments are fixed to the A5OS
  GNOME session on Wayland.
- GTK's password entry masks text. The frontend disables process dumps,
  clears the field on submission or switching, zeroes owned authentication
  replies and serialized request buffers, and never saves or logs credentials.
  GTK, the local socket, greetd and PAM necessarily process input in memory.
  Do not enable protocol traces or collect input recordings on real accounts.

## Locking without GDM

The session replaces four GNOME Shell modules and relies on four more that
stay unmodified. [`reviewed.json`](packaging/reviewed.json) lists the accepted
revisions of all eight. When a Debian update brings a revision that is not
listed, the session loads the complete reviewed set, including unmodified
copies of the last four from `/usr/lib/a5os-greeter/reviewed`. The lock code
is then exactly what was reviewed, never a mixture. The rest of the Shell comes
from the update, so treat this as a bridge to the next A5OS build. An update to
one of these modules can be a security fix, so a notification says that the
earlier lock is still in use. The journal records it under `a5os-session`. A
damaged A5OS file still stops sign-in.

### A session that cannot lock does not start

GNOME asks GDM whether it may lock. Without an answer it creates no lock screen
and ignores every request to lock. The A5OS overlay answers in GDM's place, so
a Shell without it must never become a desktop. systemd runs two checks around
the `a5os` Shell service, whoever started the session.

- **Before Shell starts,** its environment must select exactly the reviewed lock
  modules, ahead of everything else. A missing, empty or different value is
  refused. After them only the three optional modules may follow, from their
  packaged location. They have no part in locking, so a missing or changed one is
  no reason to refuse a desktop.
- **Once Shell runs,** the same must hold for the process itself, and none of
  the files may have been replaced since the first check. Shell takes the bus
  name `org.gnome.Shell.ScreenShield` when it creates its lock and only then,
  so the check requires that name to belong to this Shell.

A refusal ends the session. The console explains why, Enter returns to sign-in,
and the journal has the same text. The checks exit with 78, because the Shell
service counts exit status 1 as success. The health check also refuses a
session mode without `"parentMode": "user"`, which has no lock screen.

### A request to lock always wins

GNOME 51 can lose one. A correct password starts an animation, and only its end
marks the session as unlocked. A lock, suspend or closed lid in between finds the
shield still up, changes nothing, and is undone a moment later. The screen looks
locked and any key opens the desktop. The A5OS shield overlay changes this.

- A request first finishes an unlock that is running, then locks from the start.
  The idle timer and the screen saver interface do the same.
- It also discards the answer of a password check that is still running.
- Between logind's announcement of sleep and sleep itself, no password unlocks. The
  screen is already dark by then. Waking is a lock request of its own, so neither a
  check that ends later nor a password typed before opens the session. When sleep
  fails, the prompt returns and passwords work.
- `lock()` then looks at the result. If the desktop is not covered, the session
  ends with a message instead of staying open.
- Shell asks logind to delay sleep from the start of an unlock, not from its end,
  so that the lock is drawn before the computer sleeps.
- `LockedHint` always reports the current state, also for a lock that came before
  Shell had reached logind.
- GNOME cannot hear requests before its Shell runs. The session launcher starts
  GNOME only once it listens itself, and repeats each request until Shell has
  told it that logind reaches it directly. If the launcher cannot listen, or loses
  its connection before that, the session ends and the console gives the reason.
- The computer can also sleep before the launcher runs, when someone enters the
  password and closes the lid at once. The greeter notes the kernel's sleep
  counters with the password. If they have changed, the desktop starts locked.

One request can still be missed. logind announces `lock-session` once and keeps
no record. If it comes while PAM opens the session, before the launcher and any
other program of the session runs, nobody hears it and the desktop opens.

### Settings that affect the lock

| Setting | Who decides |
| --- | --- |
| Locking before sleep, `Super+L`, `lock-session` | Always on, unless `disable-lock-screen` is set **and** locked in dconf, as an administrator does it. The key alone has no effect. A program of the account can arrange the same for the next session with a dconf profile of its own, through `DCONF_PROFILE` in `environment.d` |
| `lock-enabled`, `lock-delay` in `org.gnome.desktop.screensaver` | The user. Whether and how soon the idle screen locks. In Settings as **Lock After Screen Blanks** |
| `idle-delay` in `org.gnome.desktop.session` | The user. When the screen counts as idle. 0 means never |
| `show-in-lock-screen` in `org.gnome.desktop.notifications` | The user. Whether notifications appear while locked |
| The `screensaver` shortcut | The user. Another shortcut or none. The menu and Lumen still lock |
| Closing the lid | GNOME ignores the lid while an external display is connected, so it then neither sleeps nor locks. For 30 seconds after starting or waking, logind also waits before it acts on the lid (`HoldoffTimeoutSec`). Until then a closed lid does not lock |

A program that runs as the user can also keep the screen from going idle, unlock
the session through logind or the ScreenSaver interface and change what the next
session loads. The lock keeps out people at the computer, not software that already
runs in the account.

There is no switch to turn the checks around Shell off. Tests start `gnome-shell` directly and not
through its service, so they need none. For the same reason, someone who runs
`gnome-shell` by hand on a text console gets a Shell without a lock.

The login screen stays black. GNOME draws the signed-in user's wallpaper
under a translucent tint, with no view of open windows. The two prompts
share the A5OS wordmark, lock artwork, Geist type and Lumen's rounded query
geometry. The password field is transparent. There is no avatar, clock
page or swipe step. Escape clears input and cancels outstanding verification.
The next password can be typed at once, but its check starts only when PAM has
finished the cancelled one. Escape therefore does not speed up guessing. A helper
that hangs is ended 15 seconds after Escape.
The username identifies the locked session.

- Sign-in uses the PAM service `a5os-greetd` and unlocking uses `a5os-unlock`.
  Both are configuration files in `/etc/pam.d`, the only place Debian supports.
  Without them PAM would continue with `other`, which accepts root, so the health
  check requires both. Debian's `common-auth`, `common-account` and
  `common-session` still apply. The standard
  GNOME Keyring PAM module unlocks the login keyring when its password
  matches. The greeter never opens the keyring.
- The build checks eight GNOME Shell resources and generates four adapted
  JavaScript source files under the package-owned `/usr/lib/a5os-greeter/shell`.
  It ships GNOME's notices and the GPL with the source. Before PAM and again
  before starting the desktop, a Rust helper reads the installed Shell library
  as data and checks the eight modules and four overlays against the same
  reviewed digests used by the build. Each check reads the files afresh.
  A failed check displays a retry action and console instructions.
  Preview it with `--preview --recovery`.
- A separate optional overlay selects the bundled wallpaper for the active
  displays in zoom mode. Shell shares each texture across displays.
  After loading the visible picture, it prepares the other selected built-in
  picture asynchronously. Switching styles reuses the pair. Changing the
  selection or display size releases unneeded textures. Personal pictures
  load on demand. If any display is at least
  twice as wide as it is tall and all fit within 3440 × 1440 physical pixels,
  Shell uses the ultrawide scene. Otherwise it chooses the smallest 16:9
  version that covers all displays, up to 4K. The session checks GNOME's
  background module and the generated file against their reviewed digests.
  A mismatch or missing texture falls back to the original 4K image.
- Opening notifications leaves the calendar server idle. If a user restores
  the GNOME date menu, it loads events on first open. Locking clears the
  event source. A mismatch in the date menu or its
  generated overlay restores GNOME's normal eager loading independently
  of the wallpaper and lock modules.
- The A5OS desktop opens without GNOME's overview. GNOME starts that animation
  before it loads extensions, so a third optional overlay changes the two
  conditions in its layout module. A mismatch restores GNOME's file, and the
  overview extension closes the overview instead, as soon as it loads.
- The Rust session launcher holds a per-user lock while GNOME runs. It
  protects a small environment file in the runtime directory.
  Only the `a5os` Shell service reads it. Logout removes it. No session
  generates executable files in that directory. Debian's Shell library
  and greetd unit remain intact.
- The adaptations connect GNOME's native ScreenShield to a password-only
  verifier and suppress fast user switching. GNOME retains the compositor
  grab, idle policy, logind lock state, suspend inhibitor and parental controls.
  On GNOME 51.0 the A5OS ScreenShield overlay uses one exit animation
  for the desktop. Once the dialog is hidden, it finishes the transition
  and clears the slide and fade offsets for the next lock.
  These are private interfaces. Review upstream changes and retest before
  updating the digests. Never hold back Debian security updates for this.
  The comments in [`packaging/session`](packaging/session) record what was
  compared and why the edits are safe.
- The screen locks before every suspend. GNOME does so only while its
  `lock-enabled` setting is on, which Settings shows as **Lock After Screen
  Blanks**. Turning that off keeps the screen from locking when idle. An
  administrator can still disable locking with `disable-lock-screen`.
- The native password entry sends one answer over a private pipe to a
  single-use Rust PAM client running as the same unprivileged user. The
  client resolves its own UID, refuses root, checks both authentication
  and account policy, and returns only an exit status. It has no setuid
  bit, daemon, password argument or credential file. Shell ignores late
  replies after cancellation or a 90-second timeout. GTK, GNOME Shell and
  PAM necessarily hold input in memory. Managed runtime copies cannot be guaranteed to be erased.
- Only local accounts with a nonempty password and Debian's default PAM stack are
  supported. The unlock path rejects multi-step conversations. Biometrics,
  directory accounts, remote login, fast user switching, multiple concurrent
  graphical seats and password resets at unlock are out of scope. A password that
  has become too old still unlocks the session it opened, so that no work is
  lost. Sign-in then asks for a new one. An expired account does not unlock. Debian installs `libpam-fprintd` without
  enabling it. If an administrator does, unlocking waits up to ten seconds for a
  finger before it checks the password, and a finger alone does not unlock.

## Build and validate

From this directory, `tests/check.sh` additionally needs rustfmt, Clippy,
ShellCheck, dpkg-dev, libpam0g-dev, gjs, libglib2.0-bin, gnome-shell and
current Debian 14 APT indexes. A rootless `debian:forky` container is enough.

```sh
bash tests/check.sh
deb="target/dist/a5os-greeter_$(cat ../VERSION)_$(dpkg --print-architecture).deb"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb"
```

This runs Rust tests, simulated authentication and cancellation tests,
Shell resource checks, lint, two builds with byte comparison, payload
checks, APT simulation and the packaged preview. Use `scripts/build-deb`
for the package alone. It ships no maintainer scripts. It adds the two PAM
services and the checks around the A5OS Shell service. Cage is a dependency.
The session base brings greetd and its configuration.

With Cage, wlr-randr and libxfixes3 installed, the suite also runs the Wayland
pointer test. Run it separately with `bash tests/cursor.sh`
after building. It uses a private Xvfb display and a nested Wayland session
to check the arrow and text cursor dimensions and click points at 1×, 2×
and back at 1×, including text entry and account switching.

### Diskless VM test

On Debian 14 amd64 with KVM, qemu-system-x86, busybox, libpam-modules
and the dependencies above, run after building the package.

```sh
bash tests/vm.sh
```

The test downloads Debian packages via the host's configured APT indexes
without installing them. The running kernel's package must be available.
Set `KERNEL` to an available Debian kernel release if necessary. It assembles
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
GNOME and a fixture supplies the Shell service's settings. This test
omits the GNOME desktop, systemd/logind, Debian's full PAM stack and DRM.
It cannot validate seat ownership, keyring unlock, accessibility services,
keyboard layouts, multi-monitor behavior, suspend or GNOME lock/unlock.

### Updates

```sh
bash tests/update-check.sh
```

This installs, breaks, interrupts and repeats updates of the packages in `../dist`
with real dpkg and systemd in a disposable container. It checks that the lock
check runs once per update, only when dpkg and APT are done, and that a mismatch
that stays is reported. It needs rootless Podman.

### Desktop guest

```sh
bash tests/desktop-vm.sh
```

This installs the packages from `../dist` in a disposable Debian 14 guest and
uses the emulated keyboard like a person would, with the real greeter, PAM
stack, logind, GNOME Shell and lock screen. It needs rootless Podman, KVM,
e2fsprogs and Tesseract. Name a scenario to run it alone.

| Scenario | What it does |
| --- | --- |
| `desktop` | Rejects a wrong password, signs in, locks and unlocks twice, signs out and in, and checks that nothing contacts GDM |
| `race`, `race_asleep` | Turn animations on and ask for a lock at 20 moments up to 600 ms after the right password, and while PAM still checks it. The first through logind and GNOME, the second through suspend and the lid. On an image with older packages they list the requests that those lose |
| `early`, `early_asleep` | Ask for a lock at nine moments while GNOME starts. Suspend at 15 moments between the password and the desktop |
| `late_password` | Enters the right password after logind has announced sleep, in three ways, and after a sleep that failed |
| `logind_silent`, `listener_lost`, `shell_stuck` | Stop logind while the session starts, cut the launcher's connection to it, and stop Shell for eight seconds before it hears requests |
| `guesses` | Presses Escape after every wrong password and counts the checks |
| `settings` | Tries to weaken the lock as the user and as an administrator, and makes a lock fail |
| `guard` | Breaks the lock in six ways and starts a session without the greeter. None may give a desktop |
| `frozen` | Replaces all eight reviewed modules in Shell with invalid code, then signs in, locks, suspends and unlocks |
| `layout` | Changes the optional layout module in Shell, alone and together with the lock, and in A5OS, before and during startup. The desktop must start and lock each time |
| `recovery` | Damages the overlay, both PAM files, the session mode and the greeter, then repairs each from a text console by keyboard alone |
| `sleep` | Suspends and closes a laptop lid with the idle lock turned off |
| `accounts` | Tries root, an expired account, a locked account and an expired password, at sign-in and on a locked session |

The guest omits the A5OS desktop package, its Shell extensions and its default
settings. [The validation report](VALIDATION.md) lists results and limits.

## Deployment and recovery

See [the installation, recovery and update guide](TESTING.md). Use the
session base package to supply the greetd service configuration. The
example configuration in the greeter package is for reference only.
