# Sign-in and lock validation

## Debian 14, 2026-12-30

Debian forky with kernel 7.3.11+deb14, GNOME Shell 51.0-4+b1, greetd 0.10.3-7,
Cage 0.3.1-1, GTK 4.24.1, libpam 1.7.0-8 and systemd 262.2.

### Review of the lock modules

Debian ships all eleven pinned modules exactly as GNOME released them in 51.0.
Their digests match the release tarball. The comments in
[`packaging/session`](packaging/session) explain, module by module, what differs
from the Ubuntu version that the overlay was written for. To repeat the review:

1. Extract a module from both libraries with
   `gresource --section shell_js_resources extract LIBRARY /org/gnome/shell/PATH`
   and compare them.
2. Run `packaging/session --stage DIRECTORY` and compare its four files with
   Debian's. What remains is the complete A5OS change.

New on Debian are the lock before every suspend, the rule that a lock request
always wins, the limit on `disable-lock-screen`, and the removal of the last two
calls to GDM, although nothing could reach them.

### The layout overlay

`ui/layout.js` is an optional overlay like `ui/background.js` and `ui/dateMenu.js`.
GNOME opens its overview at every sign-in, before it loads any extension.

- **The change.** Two conditions, in `_prepareStartupAnimation()` and
  `_startupAnimationSession()`, call a new function `startsInOverview()` instead
  of reading `Main.sessionMode.hasOverview`. It returns the same value, except
  false in the mode `a5os`. `packaging/session --layout FILE` writes the module and
  `tests/session.py` proves that nothing else differs from GNOME's.
- **Why both agree.** The first function makes the desktop transparent when there
  is no overview and the second fades it in. If they disagreed, the desktop would
  stay invisible. A5OS uses two modes. In `a5os` both see false. If the session
  locks between the two calls, the second sees `unlock-dialog`, which has no
  overview either.
- **When it is used.** Only while GNOME's module and the packaged copy both match
  `reviewed.json`. The launcher checks this at every sign-in, separately from the
  lock. GNOME 51.1 already changes the module, so Debian's next update switches
  the overlay off until it has been reviewed. The overview extension then closes
  the overview when it loads.
- **What it can affect.** It is JavaScript in the Shell process, like every
  module, and the layout manager owns the group that contains the lock screen. The
  changed lines run once, while Shell starts. The guard around Shell does not
  depend on it: a missing or changed copy never refuses a desktop, and it cannot
  stand in for a lock module, because the list must begin with those.

### PAM

| Question | Finding |
| --- | --- |
| Does `/usr/lib/pam.d` work? | Yes, but libpam logs `not supported on this system` for each use. Both services are now in `/etc/pam.d`. |
| What if a service file is missing? | PAM itself continues with `other`, which accepted root in a test. greetd refuses to start without its own file, and the health check requires both. |
| `common-auth` | `pam_unix` with `nullok`, then `pam_gnome_keyring`, which cannot grant access. Ubuntu had `pam_sss` and `pam_cap` instead. |
| `common-account` | `pam_unix`. An expired account and a locked password are refused. |
| `common-session` | `pam_umask`, `pam_unix`, `pam_systemd`, `pam_gnome_keyring`. |
| Expired password | greetd asks for a new one through `common-password` before it starts a session. Debian has no `pam_pwquality` by default, so only `pam_unix obscure` judges it. |
| Account without a password | `nullok` accepts it without a question, as on Ubuntu, so the greeter asks for a confirmation. Unlocking always refuses an empty password. |
| `libpam-fprintd` | Installed without being enabled. |

### Results in a Debian guest

`tests/desktop-vm.sh`, all scenarios on the same packages. The guest had four
CPUs, 4 GiB, QEMU's standard VGA and SeaBIOS. GNOME drew in software.

| Scenario | Result |
| --- | --- |
| `desktop` | A wrong password was rejected at sign-in and on every lock. Super+L, logind and a three-second idle timeout all locked. The right password returned to the same Shell process. After signing out, a second sign-in locked and unlocked. GNOME never opened its overview while the desktop started. The login keyring opened, the login UID was set, and the system bus carried no message that mentions GDM. |
| `race`, `race_asleep` | No request was lost. See [the matrix](#lock-requests-during-an-unlock). |
| `early` | `lock-session` at 0 50 100 200 400 700 1000 1500 2500 ms after GNOME's first process. Locked each time. |
| `early_asleep` | Suspend at 0 50 100 150 200 300 400 550 700 1000 1500 2500 ms after the password, and at 100 400 700 ms with a password check of one second. The computer slept during the check, while the session opened, while GNOME started and on the desktop. Locked each time. With the previous packages the first one woke to an open desktop. |
| `settings` | `disable-lock-screen`, `lock-enabled` and `lock-delay` set by the user did not stop Super+L, `lock-session` or the lock before sleep. The same key locked by an administrator in dconf did. When Shell could not build its lock screen, the session ended with the reason on screen. |
| `guard` | A missing, empty and wrong overlay file, an environment changed after the first check, a file replaced while Shell started, and a Shell with the right files but no lock were all refused on screen and in the journal. So was a session started from a text console. No desktop remained. |
| `frozen` | With invalid code in all eight modules inside Shell's library, sign-in, two locks, suspend, sign-out and a second sign-in worked. The notification appeared. |
| `layout` | GNOME's layout module was changed alone and together with the lock modules. A5OS's copy was damaged, and changed again after the session had chosen it. Every desktop started, locked and unlocked. GNOME's overview opened at sign-in only where its own file was in use. |
| `recovery` | The overlay, the unlock PAM file and the session mode were damaged in turn. Sign-in said so and accepted no password. Each was repaired from Ctrl+Alt+F3. With an unusable greeter, and without greetd's PAM file, a text sign-in opened by itself and closed after the repair. |
| `sleep` | With the idle lock turned off, suspend and a closed lid both locked before waking. |
| `accounts` | Root, an expired account and a locked password could not sign in. An expired password had to be changed. The new one then signed in and unlocked, and the old one did not unlock. An open session whose password became too old still unlocked with it, and sign-in then asked for a new one. An account that expired meanwhile did not unlock. |

### Lock requests during an unlock

GNOME draws an animation of 250 ms after the right password. Shell turns it off
when it draws in software, so a small test extension turned it back on. It also
sent each request at its moment and logged when Shell received it. Every time
counts from the start of the animation, not from the password. `*` means that the
animation was still running. "Before" is the same test with the packages of commit
`d3b7a61e`.

After each request the test waited 0.7 s, asked logind for `LockedHint`, pressed a
key twice and looked for the password prompt.

| Planned, ms | logind `lock-session` | GNOME `ScreenSaver.Lock` | Suspend | Lid closed |
| ---: | --- | --- | --- | --- |
| 0 | 37* held, before 43* **lost** | 2* held, before 3* **lost** | 41* held, before 82* **lost** | 29* held, before 33* **lost** |
| 10 | 94* held, before 24* **lost** | 27* held, before 22* **lost** | 50* held, before 29* **lost** | 38* held, before 40* **lost** |
| 25 | 33* held, before 37* **lost** | 37* held, before 38* **lost** | 68* held, before 38* **lost** | 55* held, before 55* **lost** |
| 50 | 55* held, before 52* **lost** | 57* held, before 76* **lost** | 94* held, before 59* **lost** | 72* held, before 71* **lost** |
| 75 | 79* held, before 76* **lost** | 76* held, before 80* **lost** | 87* held, before 100* **lost** | 100* held, before 95* **lost** |
| 100 | 102* held, before 102* **lost** | 101* held, before 101* **lost** | 143* held, before 108* **lost** | 118* held, before 115* **lost** |
| 125 | 130* held, before 126* **lost** | 126* held, before 132* **lost** | 134* held, before 132* **lost** | 148* held, before 147* **lost** |
| 150 | 164* held, before 151* **lost** | 151* held, before 152* **lost** | 181* held, before 156* **lost** | 169* held, before 176* **lost** |
| 175 | 176* held, before 176* **lost** | 176* held, before 180* **lost** | 196* held, before 185* **lost** | 193* held, before 199* **lost** |
| 200 | 201* held, before 201* **lost** | 224* held, before 238* **lost** | 215* held, before 205* **lost** | 229* held, before 216* **lost** |
| 225 | 226* held, before 238* **lost** | 238* held, before 226* **lost** | 236* held, before 231* **lost** | 247* held, before 246* **lost** |
| 240 | 243* held, before 241* **lost** | 241* held, before 241* **lost** | 247* held, before 245* **lost** | 265* held, before 273 held |
| 250 | 251* held, before 261 held | 251* held, before 257 held | 258* held, before 267 held | 268* held, before 266* **lost** |
| 260 | 261 held, before 266 held | 268 held, before 262* **lost** | 273 held, before 313 held | 275 held, before 285 held |
| 275 | 276 held, before 276 held | 276 held, before 278 held | 282* held, before 310* **lost** | 293 held, before 290 held |
| 300 | 301 held, before 301 held | 301 held, before 301 held | 318 held, before 309 held | 317 held, before 316 held |
| 350 | 351 held, before 351 held | 352 held, before 351 held | 381 held, before 355 held | 391 held, before 364 held |
| 400 | 401 held, before 401 held | 401 held, before 401 held | 416 held, before 406 held | 423 held, before 415 held |
| 500 | 501 held, before 501 held | 501 held, before 501 held | 517 held, before 505 held | 517 held, before 518 held |
| 600 | 601 held, before 603 held | 602 held, before 601 held | 608 held, before 611 held | 618 held, before 617 held |

Before, 50 of 80 requests were lost: every one that arrived during the animation
and none after it. Now none is.

With a password check that takes one second, `lock-session` and suspend at 0, 300,
600 and 900 ms into the check also left the session locked, although the password
was right. Before, all four `lock-session` requests were lost.

logind ignores the lid for 30 s after waking. The test shortened that to 3 s,
since a closed lid would otherwise never meet an unlock.

`tests/check.sh`, `tests/selection.sh`, `tests/startup.sh`, `tests/displays.sh`
and both modes of `tests/lock/preview.sh` pass in Debian containers. `tests/vm.sh`
and `tests/power.sh` pass with Debian's kernel, the latter with BIOS and UEFI.

These parts have not been tested:

- The complete A5OS desktop. The guest had no A5OS extensions, default settings
  or desktop package, and its session base was installed without its other
  dependencies.
- `lock-session` while PAM opens the session, about 0.2 s in the guest. This is a
  known gap. logind keeps no record of the request and no program of the session
  runs yet, so the desktop opens. A sleep at that moment is covered.
- A lid closed within 30 s of waking. logind acts on it only afterwards, so the
  desktop stays open until then.
- A restart of logind while it announces sleep. In the guest GNOME then lost the
  keyboard and the screen stayed dark. The session was still locked.
- Real laptops. GNOME ignores the lid while an external display is connected and
  took the guest's display for one, so the test stopped GNOME's power service
  first. Built-in panels, docks, s2idle, waking a GPU, brightness, touch and
  fingerprint readers need hardware.
- NVIDIA, Intel and AMD graphics, several displays and display hotplug.
- Screen readers and other assistive devices.
- Smartcards, directory accounts and two graphical sessions at once.
- A signed update from one build to the next with `tests/guest-upgrade.sh`, and
  `tests/testing.sh` with the complete package set.

An independent review of commit `d3b7a61e` found that a lock request during an
unlock was lost, that any program of the account could turn the lock off with
`disable-lock-screen`, and that a password which became too old no longer unlocked.
All three are fixed as described here.

The same reviewer then tested the fixes of commit `b407106e`. None of 22 timing
cases and about 330 random requests opened the session. The review found the
following, now fixed as well. Each scenario fails with the packages of `b407106e`.

| Finding | Now | Scenario |
| --- | --- | --- |
| The right password, after logind had announced sleep, left the session open on waking. | It stays locked. So it does when the check ends after waking, and when the password was typed before sleep and sent afterwards. After a sleep that failed, the right password unlocks. | `late_password` |
| The desktop opened although the launcher could not listen for lock requests. | No desktop starts, and the console gives the reason. The same when the connection breaks while GNOME starts. | `logind_silent`, `listener_lost` |
| Requests were lost when Shell needed more than five seconds to start. | The launcher repeats them until Shell hears logind itself. Shell stood still for eight seconds and then locked. | `shell_stuck` |
| Escape cut PAM's delay short. 52 passwords were checked in 12 s. | 6 in 12 s. The next password can be typed at once, and a lock request still wins over it. A helper that hung was ended, and the right password unlocked 16 s after Escape. | `guesses` |

`race`, `race_asleep`, `early`, `early_asleep`, `desktop`, `guard`, `settings`,
`sleep` and `frozen` passed again with these packages, and no request of the matrix
above was lost. `layout` and `accounts` were not repeated. Three small
changes came later. The repair steps begin with `sudo dpkg --configure -a`, after
which `guard`, `recovery` and `logind_silent` passed. Cancelling an attempt also
resets the red border of the password field, after which `guesses`, `race` and
`recovery` passed. An addition for a restarted logind was taken out again, which
returned `misc/loginManager.js` to the reviewed version. `late_password`, `desktop`
and `sleep` passed with that final state.

In one of the reviewer's random runs, a right password had no answer after 1.3 s.
The session stayed locked. The log ends while the check was still running, the
guest's journal was not kept, and the same sequence did not show it again. The
cause is unknown.

### Notes from the release checklist

These are the sign-in items in [the checklist](../docs/first-release.md).

1. **A session without the overlay never locks.** Fixed. Such a session is
   stopped before it shows a desktop. See [the README](README.md#a-session-that-cannot-lock-does-not-start).
2. **The fallback mixes versions.** Tested with real releases. The reviewed set
   ran inside the JavaScript of GNOME Shell 51.1 and 51.2, showed the prompt,
   took input, and locked and unlocked five times with and without animations.
   51.2 changes three of the lock modules, so Debian's next update will use the
   fallback. The newer code ran on the 51.0 libraries. A module that a later
   release imports and the reviewed set lacks would still stop Shell from
   starting. `tests/lock/preview.sh --desktop JS` finds that before Debian ships it.
3. **The fallback can hide a security fix.** Still true by design. The person
   at the computer now gets a notification, and the journal and health check say
   so. A5OS has to release quickly after such an update.
4. **Nothing proves at runtime that locking works.** Fixed for the part that
   failed silently. After each start the running Shell must own the name that
   it takes with its lock. This does not try an actual lock.
5. **Files are checked before they are used.** Fixed for the lock. The second
   check requires the same lock files, by inode and change time, as before Shell
   started. The three optional modules are outside this check on purpose. They
   are still JavaScript inside Shell, chosen by digest when the session starts and
   writable only by root.

## Ubuntu 26.10, 2026-12-27

These results predate the move to Debian. GDM, its removal and the converter
no longer exist.

### Launcher through first frame in 0.13.8

The Cage wrapper now picks a unique request path in the greeter's runtime
directory. Only applying a keyboard layout creates a file. The original
private temporary directory remains the fallback if the runtime directory
or kernel UUID source is unavailable. On the common path a process trace
with a Cage stand-in showed two launches instead of four. The wrapper skips
`mktemp` before Cage and `rm` at exit.

| Launcher to first frame | 0.13.7 median | 0.13.8 median | 0.13.7 p95 | 0.13.8 p95 | Faster pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fresh Wayland display and bus | 55.27 ms | 51.49 ms | 64.19 ms | 61.35 ms | 45/60 |
| New display on the same bus | 49.52 ms | 45.85 ms | 58.53 ms | 56.64 ms | 48/60 |
| Fresh display and bus with cold library copies | 120.66 ms | 113.58 ms | 145.37 ms | 145.52 ms | 48/60 |

Each comparison alternated release packages on an Intel Core i7-14700,
Ubuntu 26.10, GTK 4.24.1 and Cage 0.3.1 at 1×. A private mount namespace
replaced the greeter command with a script that ran the packaged preview
and reported its first paint through a pipe. The timer included the Rust
launcher, wrapper and headless Cage startup. Each fresh run requested
cache eviction of the disposable executable. The last row did the same
for private copies of 111 libraries. The slowest cold launches varied
enough that the p95 showed no improvement. The results exclude physical
boot, PAM and GNOME startup.

In 24 paired 1280 × 720 Xvfb runs at 1×, median proportional memory for
the frontend was 10,212 and 10,216 KiB. A synthetic keypress reached the
first visible dot in 7.05 and 5.87 ms respectively. The three-second idle
samples used 0.03 and 0.04 CPU seconds. These small differences are within
the variation expected from scheduling and sampling. The ready and masked
screens matched pixel for pixel at both test sizes.

The diskless VM switched layouts, replaced Cage under the same wrapper,
rejected an incorrect response, accepted the guest's retry and returned
to sign-in after the desktop probe exited. Both versions logged a connection
refusal during the cancellation tests. The guest console remained quiet.
The packaged AT-SPI test and offline package lifecycle checks passed.

### First frame and input in 0.13.7

The Cage wrapper selects GTK's built-in Empty theme. The greeter styles
the controls it uses, including selection, menus and accessibility toggles.
During window setup the frontend requests the AT-SPI bus and starts the
single-account Shell check. GTK still registers the application itself.
The authentication worker still waits for the compatibility check before
contacting greetd. The input field stays disabled until a prompt arrives.

| Launch to first paint | First 20 pairs (0.13.6 → 0.13.7) | Second 20 pairs (0.13.6 → 0.13.7) | Median time saved per pair | Median reduction per pair | Faster pairs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fresh Wayland session | 76.07 → 59.79 ms | 62.34 → 49.02 ms | 14.32 ms | 19.4% | 39/40 |
| Second launch on the same display | 64.73 → 52.82 ms | 51.24 → 43.30 ms | 10.35 ms | 18.9% | 36/40 |
| Fresh session with cold library copies | 162.87 → 145.15 ms | 122.89 → 106.53 ms | 18.41 ms | 13.5% | 38/40 |

These are paired release builds on the same Intel Core i7-14700 running
Ubuntu 26.10, GTK 4.24.1 and Cage 0.3.1. The order alternated each pair.
The first two columns of results show medians for each batch. The savings
are calculated within each pair, then summarized across all 40 pairs.
Each fresh run used a new 1× headless Wayland display, private D-Bus and
home, and requested eviction of a disposable executable. The last row
also requested eviction of private copies of all 111 linked libraries.
System caches were untouched. Host load varied, so compare builds within
each row. These timings end at the preview's first GTK frame and exclude
boot, Cage startup, PAM and GNOME.

In 20 paired 1280 × 720 Xvfb runs at 1×, median proportional memory at
the prompt fell from 9,660 to 9,122 KiB. Median time from a synthetic
keypress to the first masked dot was 14.71 and 13.85 ms respectively.
Frame scheduling and concurrent builds limit the precision of this input
comparison. Both processes used 0.05 CPU seconds in a three-second idle
sample. The 1024 × 768 nested Wayland prompt matched pixel for pixel.
The Xvfb checks covered both 1280 × 720 and 360 × 480, including large
text, contrast, the layout indicator, on-screen keyboard and recovery.

The packaged Wayland test verified a distinct AT-SPI registration for each
launch and no desktop portal activation. The diskless PAM guest exercised
rejection, retry, the quiet console, a desktop probe and return to sign-in.
Neither GTK_THEME nor GDK_DEBUG reached that probe. Physical boot, touch
input, a screen reader and a full GNOME login were not retested here.

### Cold Wayland startup in 0.13.6

GTK's Wayland settings lookup started the desktop portal in every fresh
0.13.5 trial. The 0.13.6 Cage wrapper sets `GDK_DEBUG=no-portals` for the
greeter. No trial with the new wrapper started the portal. The AT-SPI
registry started in all trials. Both packages contain the same Rust binary.

| Process launch to first paint | 0.13.5 median | 0.13.6 median | 0.13.5 p95 | 0.13.6 p95 |
| --- | ---: | ---: | ---: | ---: |
| Fresh Wayland session | 135.20 ms | 56.76 ms | 142.20 ms | 65.37 ms |
| Second launch on the same display | 50.91 ms | 46.27 ms | 54.52 ms | 52.87 ms |
| Fresh session with cold library copies | 199.13 ms | 121.13 ms | 213.65 ms | 127.66 ms |

Each comparison alternated the wrappers in 20 pairs on an Intel Core
i7-14700 with Ubuntu 26.10, GTK 4.24.1 and Cage 0.3.1. Each fresh launch
had its own headless Wayland display at 1×, D-Bus and temporary home.
As in `tests/startup.sh`, the test requested eviction of the disposable
executable before the first launch. The last row also used the dynamic
loader's library path option and requested eviction of private copies of
all 111 linked libraries. System caches were left alone.

The measurements cover the preview process through GTK's first frame.
They exclude boot, compositor startup, PAM and physical display timing.
The earlier Xvfb preview used X11 and did not exercise this Wayland lookup.
In a separate nested Wayland run the 1024 × 768 prompt images matched
pixel for pixel. The diskless PAM guest verified the desktop probe received
no greeter GDK override. A full desktop boot was outside this comparison.

### Startup and session memory in 0.13.5

Compared release packages on an Intel Core i7-14700 running Ubuntu 26.10,
GNOME Shell 51.0-2ubuntu3 and Rust 1.97.1. Each test used a first run and
25 warm runs. Before the first run the test requested page cache eviction
for private copies of the relevant binaries and data. Shared dependencies
remained warm. Memory is proportional set size (PSS) from smaps_rollup.

| Operation | 0.13.4 first | 0.13.5 first | 0.13.4 warm median | 0.13.5 warm median |
| --- | ---: | ---: | ---: | ---: |
| Preview launch to first paint | 66.55 ms | 69.66 ms | 59.89 ms | 55.74 ms |
| Keypress to masked dot | 2.88 ms | 4.90 ms | 4.96 ms | 5.15 ms |
| Shell compatibility check | 8.14 ms | 7.79 ms | 15.74 ms | 7.68 ms |
| Wrapper startup to Cage probe | 33.42 ms | 6.77 ms | 32.72 ms | 7.36 ms |
| Desktop handoff to session probe | 42.58 ms | 12.89 ms | 31.46 ms | 7.49 ms |

The preview ran with Cairo on a private 1280 × 720 Xvfb display at 1×.
The two builds alternated. Timings cover process launch through GTK's first
paint and one synthetic keypress through the first visible masked dot.
Median PSS at the empty prompt fell from 13,905 to 13,258 KiB before
opening Options or the keyboard. In a three-second idle sample each build
used 0.05 CPU seconds. The first launch was slightly slower in this trial.
Keypress timing varied with frame scheduling and showed no clear improvement.

The backend ran in a separate mount namespace. Fixed probes replaced Cage,
systemctl and gnome-session. Timings end when the probe signals readiness.
The desktop measurement includes the repeated compatibility check, runtime
lock and creation of the Shell environment. The memory sample covers only
the parent waiting for the probe. Its median PSS fell from 6,584 to 921 KiB.
These tests exclude the time Ubuntu takes to authenticate, start a compositor
or bring up GNOME on a physical display.

A separate process trace counted 12 program launches for the Cage wrapper
through cleanup in 0.13.4 and four in 0.13.5. The frontend executable shrank
from 861,048 to 701,304 bytes. Full link-time optimization trades longer
release builds for smaller executables. The diskless PAM guest exercised the
packaged session launcher, quiet console and logout cleanup. Rootless checks
covered simultaneous login, stale state, missing Shell configuration, nonzero
exit status and malformed overlays. Full desktop trials below predate this change.

### Lock compatibility check in 0.13.4

The packaged Rust checker reads the GNOME Shell resource section once per
invocation. A process trace of `session --health` showed nine program launches
in 0.13.3 and one in 0.13.4. The three packaged overlays were byte-identical.

| Version | First run | Warm median | Warm p95 |
| --- | ---: | ---: | ---: |
| 0.13.3 | 46.82 ms | 46.66 ms | 49.93 ms |
| 0.13.4 | 7.94 ms | 4.57 ms | 5.24 ms |

These are elapsed times for the standalone check on an Intel Core i7-14700
with Ubuntu 26.10 and GNOME Shell 51.0-2ubuntu3. Each package ran in a
private mount namespace without a display. Before each first run, the
test requested eviction of the private copies of the checker, Shell library
and overlays from the page cache. System libraries remained warm. Each row
then used 25 separate invocations. These timings exclude PAM, the greeter,
GNOME startup and the rest of the boot process.

The diskless KVM test exercised the real checks before PAM and at handoff.
Only the desktop command was replaced by the session probe. Rejection, retry,
the quiet VT and return to the greeter passed. A rootless installation
rejected missing, modified, extra and linked overlays and a non-executable
desktop helper. The full desktop trials below predate this change.

### Quiet sign-in transition in 0.13.1

The diskless Ubuntu KVM test now runs greetd on VT7 with a virtual VGA
device. With the 0.13.0 package, the guest's text console contained Cage
diagnostics during sign-in and the test desktop's deliberate output after
authentication. With 0.13.1, the text buffer was blank at both checkpoints.
The session probe retained its terminal on standard input. Rejection, retry
and return to the greeter passed with no journal daemon in the guest.

In a separate rootless container, a private journal socket received both
output streams under the expected identifiers and priorities. The launcher
preserved the child exit status. These checks cover the console and output
routing. They do not measure display handoff on a physical GPU.

### Standard installer and archive integration

A5OS 0.13.0 integrates the greeter and session base into the standard
nine-package build. The earlier full desktop VM trials below used the
experimental eight-package revisions. They predate the current desktop
applications and installer changes.

- The standard package manifest passed checksum verification. Starting
  with an empty package database, APT selected the greeter and GNOME
  Keyring without GDM both with the transformation's normal recommendation
  policy and with recommendations disabled.
- The 0.13.0 rootless integration suite passed repeated installation,
  next-boot selection, signed upgrade, removal and restoration checks.
- A disposable signed archive accepted the seven-package 0.11.0 stable
  index alongside 0.13.0 testing. With the Ubuntu runtime dependencies
  present and both sign-in packages absent, APT simulated five upgrades,
  two new packages and zero removals. Local promotion preserved the index
  and package bytes.
- The Rust installer tests checked activation inside the installed target.
  The isolated selector test covered an empty target, repeated activation,
  migration from GDM, a masked manager and an incomplete lock adapter.
  The diskless PAM test passed with the 0.13.0 greeter. A physical reboot
  and installation from media were outside these checks.

### Earlier Ubuntu Desktop VM configuration

The trial used Canonical's signed Ubuntu 26.10 amd64 cloud image with the
full ubuntu-desktop 1.577 package, including the GNOME 51 Ubuntu session.
Optional browser, mail, crash dump and telemetry packages were omitted. The
QEMU Q35 guest had four virtual CPUs, 6 GiB RAM, standard VGA, an isolated
disk and a synthetic local account. It ran kernel 7.3.0-23-generic, GNOME
Shell 51.0-2ubuntu3, greetd 0.10.3 and Cage 0.3.1. No personal session or
keyring was used. Keyring checks read only the test collection's Locked flag.

### Results across the testing revisions

- Stock GDM login established a working Wayland session and unlocked the
  login collection. Installing the session pair with GDM selected retained
  that selection. After selecting greetd, removal of gdm3 removed only it
  and Ubuntu's two desktop metapackages. A simulated autoremove proposed
  zero removals. The complete eight-package build then installed in the VM.
- The guest rebooted from the greeter's confirmation prompt, opened the
  A5OS sign-in screen on VT7 and started the Ubuntu Wayland desktop through
  a5os-greetd. The Ubuntu Shell unit, graphical session and A5OS Welcome
  ran. The existing login collection unlocked. Logout returned to greetd.
- Locked account login and incorrect input failed. Terminating the greeter
  produced a fresh prompt without a user session. The Danish physical
  layout produced æøå in username entry. Switching back restored US input.
  At 1920×1440 the scale control produced a centered 2× prompt. At 1280×800
  it suggested large text. F4 started Speech Dispatcher. Physical sound
  output was not available.
- Super+L opened directly on the password prompt over the desktop wallpaper.
  Killing the active PAM helper left LockedHint=yes. Correct input with an
  expired account still failed. Escape cleared partial input. After restoring
  account validity, a correct response returned to the same session.
- Deep sleep and wake kept the session locked. A wrong password after
  resume failed and the correct one unlocked. Power-off **after suspend**
  subsequently panicked in kernel shutdown after systemd reached poweroff.target.
  A separate, stock GDM snapshot reproduced the same failure on the same
  kernel and VGA device. A normal cold-boot greeter power-off succeeded.
  A minimal RAM guest reproduced a hang after the power-down message
  with Q35 and SeaBIOS 1.17 on QEMU 11.0.3, independently of the desktop.
  With the same kernel, both Q35 with OVMF and pc with SeaBIOS passed
  deep sleep, QMP wake and power-off. The bad combination remains excluded.
  No guest or host suspend policy was relaxed.
- A package upgrade retained greetd and the session-base relationships.
  On a separate snapshot, reinstalling gdm3 and both Ubuntu desktop packages,
  reselecting GDM and rebooting restored a working gdm-password Wayland
  login and unlocked keyring. No A5OS Shell overlay was active in that session.

The 0.8.0+ubuntu26.10.1+dm3 revision upgraded over dm2 with no
removals and no pending dpkg configuration. A reboot started greetd with
Cage in extend mode. Ctrl+Alt+F3 reached the recovery console and
Ctrl+Alt+F7 restored the greeter. A fresh login opened the Wayland desktop
and unlocked the keyring. With a 12-second idle timeout and zero lock delay
for the synthetic account, logind reported both IdleHint and LockedHint set.
Wake displayed the password field immediately. A valid response cleared
the lock in the original session. After adding a second local account,
logout returned to username entry. F2 cancelled that account's prompt
and the original account signed back in with its keyring unlocked.

### Signed upgrade and recovery on dm5

A second Q35 guest used OVMF, six vCPUs, 10,000 MiB RAM, standard VGA and
the same kernel and desktop versions. The signed Ubuntu amd64 cloud image
had SHA-256 `6a412b880c4ba62ce0a4834eebaf62dcc922471f186198871694284799e18680`.
This guest installed ubuntu-desktop without recommendations, plus the
project's build and test dependencies.

- The minimal GDM baseline could sign in but had no Secret Service. Adding
  gnome-keyring and its PAM module restored an unlocked login collection.
  dm5 now explicitly depends on both. Empty-state APT resolution with
  recommendations disabled confirms both are selected without gdm3.
- Installing dm3 retained GDM until deliberate selection of greetd. Removing
  gdm3 also removed the two Ubuntu desktop metapackages. APT then identified
  only dconf-cli as unused. No autoremove was performed. The dm3 to dm4
  upgrade completed, but an initial test that expected zero unused packages
  flagged that same utility. The test now compares before and after lists
  and fails for any new removal candidate.
- APT verified a temporary signed local archive and upgraded dm4 to
  `0.8.0+ubuntu26.10.1+dm5` with six upgrades and no removals. Package
  checks passed and greetd remained selected. After reboot, the watcher
  detected an extra empty file in the overlay. Restarting the greeter with
  no user signed in displayed the recovery screen before PAM. Ctrl+Alt+F3
  reached a console. Removing the marker restored a successful check.
  Ctrl+Alt+F7 and Enter returned to the password field.
- Sign-in started an a5os-greetd Wayland session and unlocked the existing
  keyring. The runtime adapter directory contained only shell.env. The
  three adapted JS files belonged to root in the installed package.
  Super+L showed the password prompt immediately. Incorrect input kept
  the session locked. Correct input unlocked it. QMP and the kernel journal
  confirmed deep sleep and resume. The session woke locked, then unlocked
  in place. Power-off completed with a clean QEMU exit and no panic.
- A separate dm5 disk snapshot reinstalled gdm3, ubuntu-desktop and
  ubuntu-desktop-minimal without removals. Selecting GDM and rebooting
  restored a gdm-password Wayland session with an unlocked login keyring,
  no A5OS Shell environment file and no failed system units.

### Reproducing the upgrade

From the display-manager directory, run `../a5os build` and
`bash tests/testing.sh` first. Run `bash tests/archive.sh` to validate the
nine-package index and signatures with a disposable signing key. Supply a
new absolute tar path to export the temporary public certificate and archive.
Keep the printed fingerprint separately. The test key expires after one day.

Use only a disposable Ubuntu KVM guest with a snapshot, an older complete
nine-package build, greetd selected and gdm3 already removed. Transfer the tar
and `tests/guest-upgrade.sh` to the guest. Extract the tar into a fresh
root-owned directory readable by APT. Run the following inside that guest,
with the fingerprint supplied independently by the builder.

```sh
sudo bash guest-upgrade.sh /var/tmp/desktop-packages/archive "$fingerprint"
```

The script uses a temporary APT source and package lists, verifies a real
version increase for the seven version-linked A5OS packages and checks the
selection, lock adapter and package state. Flow and Sculta retain their
own versions. Reboot and repeat the login, lock and recovery checks in
the testing guide. This fixture never enrolls a source in the normal
A5OS channel client.

### Authentication review

The PAM account message `setuid failed: Operation not permitted` had journal
priority 7 (debug). Linux-PAM 1.7.0's pam_unix account path in
`modules/pam_unix/pam_unix_acct.c` attempts to become root before calling
the expiry helper. The check continues for unprivileged callers. The guest
journal separately confirmed account expiry and the shield stayed locked.
The helper remains unprivileged. No PAM checks were removed or suppressed.

The helper accepts a bounded, single secret response on a pipe for its own
UID. The frontend and helper disable process dumps. The Shell adapter
requires an active locked dialog and the current attempt, cancels timed-out
children and ignores stale completions. Tests cover launch failure, broken
pipes, duplicate submissions, cancellation, timeout, policy denial, stale
dialogs and destruction. The desktop depends on the integrity of the user
session, GNOME Shell, its extensions and the private overlay. This engineering
review does not establish resistance to a compromised desktop. Independent
review of those assumptions and the PAM integration remains required.

### Automated checks and limits

The component suite covers format, Clippy, 12 Rust tests, six Python/GJS
checks, ShellCheck, repeatable Debian builds, installed payloads, simulated
APT resolution and isolated GTK interaction at 1280×720 and 360×480.
The diskless KVM test exercised real greetd and pam_unix. A two-output
headless Cage test reproduced a teardown crash in last-output mode, even
without the greeter. Extend mode with an explicit single active display
passed output switching, 2× scale, reset and clean exit. This test exercises
the compositor protocol. Real monitor hotplug and physical GPUs still need
testing. The testing-set check also resolved an empty APT status database
without gdm3 or either Ubuntu desktop metapackage.

The unchanged parent `bash tests/check.sh` from commit `3abfadc` passed
inside a clean Ubuntu Desktop 26.10 guest. This covers the regular six
packages, including signed channel changes, rootless Podman installation,
upgrade, removal and restoration. Running directly on an already transformed
machine had encountered the downgrade check and a previously diverted
Ubuntu Dock. Neither guard was disabled. The offline test needs gvfs-fuse,
xdg-utils with its recommendations and libssl3t64 present in the guest.

The archive tests used disposable keys and local file repositories.
No public channel was updated. The source transformation now selects
greetd at the end of installation. Channel upgrades preserve the selected
manager. See [the activation and recovery guide](TESTING.md).
