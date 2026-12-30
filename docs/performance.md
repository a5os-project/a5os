# Measuring A5OS performance

## Idle desktop

Use [the idle sampler](../tests/idle.py) from a serial console or a second
machine with the same access on both runs. Complete first-run setup, reboot,
sign in and wait for startup jobs to stop. Leave the display awake with no
application windows. Treat animation, a screen saver, a lock screen or an
update in progress as separate workloads. Repeat on the same hardware or
with identical VM resources. The script needs only Python 3 and Linux procfs.

```sh
python3 -I tests/idle.py --settle 120 --repeat 3 --seconds 30 --top 15
```

Each JSON line covers one window. RAM is the median of once-per-second
`MemTotal - MemAvailable` samples, in MiB. Swap use and the kernel crash
reservation are separate. A missing reservation counter yields `null`.
CPU is the change in user, nice, system, IRQ and softirq time divided by
the change in total time across all CPUs. The denominator includes idle,
I/O wait and steal. Guest time is already counted in user and nice.

Omit `--top` to skip process names. When enabled, it shows end-of-window
proportional set size (PSS) for readable processes and CPU as a percentage
of **one** core for processes present at both ends. Shared pages contribute
a fraction to each process. Process rankings cannot explain every change
in system memory. The sampler itself takes RAM and CPU.

### December 2026 VM observations

These measurements describe the 0.15 builds named below. Some included
Snap applications. Horizon 0.17 uses [Flatpak and Flathub](../README.md#software-and-flatpak).
The older figures do not measure that configuration or the new Rust installer.

Both guests ran on an Intel Core i7-14700 using KVM, four virtual CPUs,
4 GiB RAM and a 1280 × 720 VirtIO display at 1× without GPU passthrough.
A5OS used the Ubuntu 26.10 cloud image, kernel 7.3.0-11-generic, GNOME 51,
greetd and all ten desktop packages with image exclusions. Omarchy used
its installed x86 4.6.3 ISO, kernel 7.3.10-6-omarchy, encrypted storage
and the default Hyprland session. The Ubuntu guest retained cloud services.
Welcome was marked complete. Omarchy's first-run tips remained visible.
The tests used a private serial console, no open apps and no swap use.

| Desktop at rest | Median RAM | Crash reservation | CPU across 4 vCPUs, three 30 s windows |
| --- | ---: | ---: | --- |
| A5OS before, no Snaps | 1,050 MiB | 512 MiB | 0.050%, 0.083%, 0.033% |
| A5OS updated, no Snaps | 859 MiB | 0 MiB | 0.017%, 0.058%, 0.025% |
| A5OS with desktop Snaps | 941 MiB | 0 MiB | 0.033%, 0.067%, 0.042% |
| Omarchy | 1,217 MiB | 0 MiB | 0.117%, 0.042%, 0.058% |
| Omarchy repeat | 1,209 MiB | 0 MiB | 0.050%, 0.042%, 0.075% |

The first pair used `0.15.0+ubuntu26.10.7` with and without the Lumen and
session-base changes. To model a new installation we removed `kdump-tools`
only in the disposable guest and rebooted. This returned 512 MiB to the
kernel's usable pool, separate from the 191 MiB decline in RAM use. A5OS
now suggests the package. Existing Ubuntu installations can still reserve
this memory. Check `/sys/kernel/kexec_crash_size` for the size in bytes.

Dock PSS went from 103.6 to 14.9 MiB. Lumen previously held 59.0 MiB at
login and now starts on demand. Xwayland also ran during the first boot
and was absent in the second. The pair includes differences between boots.
For the desktop Snap run we installed the integrated test build
`0.15.2~idle1+ubuntu26.10.1`, Chromium 3622, App Center 1522 and Snap desktop
integration 403. The local build
`0.15.1+ubuntu26.10.5` includes later styling changes. Its Lumen package
payload matched the measured one byte for byte. It passed separate
package and Wayland checks.

The samples started about two minutes after signing in on A5OS. Omarchy
had already settled when we dismissed the animated screen saver, waited
ten seconds and sampled again. The table excludes the screen saver.
Very low CPU values overlap and vary by a few scheduler ticks. These runs
support a memory advantage in this configuration. Repeat on physical
hardware with the same display and drivers before drawing conclusions
about CPU, battery life or accelerated rendering.

### Live wallpaper

The [live wallpaper](../tests/backdrop/README.md) is off by default. It then reads
no files, draws no frames and has no timer. In motion it redraws 25 times a second.
Soft backgrounds are drawn with at most 540 rows and the others with at most 1080,
then scaled up. The logo keeps the full resolution. The drawing stops on a display
once windows leave less than an eighth of it visible, as tiled or maximized ones do.

We measured GNOME Shell 51 in a headless session with one 3840 × 2160
virtual display at 1× on the Intel UHD Graphics 770 of a Core i7-14700. Each value
covers 1.2 seconds of an otherwise empty desktop. Render engine time comes from the
kernel's per-process counters. It depends on the clock the GPU chooses.

| Background | Render engine | One CPU core |
| --- | --- | --- |
| Glow, Silk, Aurora, Beams | 14–17% | 3–4% |
| Ripple, Stream, Lava | 17–21% | 3–5% |
| Tide, Dots, Pixels | 23–25% | 3% |
| Stars, Contour | 29–31% | 3–6% |
| Speed zero, paused or off | 0% | 0% |

Before the reduced resolution, the same backgrounds took 25–58% at 30 frames a
second. These short runs exclude scanout and power draw. Measure battery life on
the target hardware.

### Matching wallpaper size to the displays

The desktop build generates 720p, 1080p and 1440p versions of every 4K
wallpaper. The [greetd session](../display-manager/README.md) also supports
separately rendered 3440 × 1440 scenes for ultrawide displays. GSettings
keeps the original 4K paths. Custom images and non-zoom modes
keep GNOME's normal behavior. A change to GNOME's background module disables
the optional optimization until its source has been reviewed again.

The measurements below predate the new artwork and ultrawide support.
Adding the three smaller sizes increased the desktop deb by 9.8 MiB in that test.

We repeated the idle test on the same KVM host and Ubuntu configuration
as above with all desktop Snaps installed. Each guest had four vCPUs,
4 GiB RAM, VirtIO graphics, scale 1, no open apps and no swap use. The
sampler ran as root on the serial console with a 110 s delay starting
about five seconds after sign-in. Values are medians over three consecutive
30 s windows from one boot per configuration. Shell PSS is part of system
usage. Do not add the two columns.

| Display and session | RAM | Shell PSS | CPU across 4 vCPUs, three 30 s windows |
| --- | ---: | ---: | --- |
| 1280 × 720, previous build | 941.5 MiB | 279.0 MiB | 0.042%, 0.067%, 0.017% |
| 1280 × 720, updated build | 913.6 MiB | 238.3 MiB | 0.050%, 0.050%, 0.033% |
| 1920 × 1080, stock loader | 983.3 MiB | 293.7 MiB | 0.042%, 0.033%, 0.017% |
| 1920 × 1080, updated loader | 954.4 MiB | 257.5 MiB | 0.025%, 0.008%, 0.025% |

The 720p pair used builds `0.15.1+ubuntu26.10.5` and `0.15.1+ubuntu26.10.6`.
The 1080p pair used two copies of the updated guest. One had only the
optional background module set aside before login to exercise the stock
loader. Guests shared a host and some runs overlapped. These observations
include variation between boots. CPU usage is too low to establish a
speedup. Expect different savings with a physical GPU. A 4K monitor still
uses the full texture.

After sampling, we locked and unlocked the updated 720p guest, switched
to 3840 × 2160 at 2× and returned to 1280 × 720 at 1×. Screen captures of
the unobstructed wallpaper matched the respective 4K and 720p images
within rounding and JPEG decoding differences.

### Switching between light and dark

The optional [wallpaper overlay](../display-manager/packaging/wallpaper.js)
now prepares the second selected built-in zoom texture after the visible
one loads. Shell fades the old wallpaper over 180 ms on a style change.
Control Center no longer holds a full-screen snapshot over the switch.

On an i7-14700 with Intel integrated graphics, we compared local commit
`13e30d5` with these changes in separate GNOME Shell 51 sessions. Each
had a private bus, keyfile settings, a 3840 × 2160 virtual monitor at
60 Hz and scale 1, animations enabled and the release build of Settings
open to Appearance. We left the filesystem cache intact. A test observer
alternated light and dark four times through GSettings, then four times
through the native Dark Style button with Control Center open.

| Elapsed time in Shell | Before | After |
| --- | ---: | ---: |
| First setting change to wallpaper actor swap | 163 ms | 46 ms |
| Next three setting changes to wallpaper actor swap | 141–172 ms | 39–41 ms |
| Button activation to first paint without an opaque snapshot | 270–284 ms | 74–80 ms |

Shell decoded two pictures across the new session, down from nine.
Before the first switch, Shell PSS was 168 MiB with the old loader and
210 MiB with the pair prepared. These single-session samples include
allocator and driver variation. The paint measurement excludes physical
display latency and does not establish when every application has repainted.

### Starting calendar and network services when needed

Opening notifications on Debian leaves the calendar server idle. When the
stock date menu is restored, it requests events on first open. The optional date menu
overlay has its own source and output checks. A mismatch falls back to
GNOME's normal behavior. Locking still clears the event source.

Reminders run independently of the menu. The Ubuntu autostart entry
starts the standard Evolution notifier at login if Evolution data,
configuration, an online account file or a custom XDG data home is
present. Otherwise systemd watches for the first configuration without
polling. This is intentionally conservative. Opening the calendar can
create local data even without an appointment, so the savings on later
logins can be smaller. Personal autostart entries take precedence. On
configuration or a package trigger, a changed distribution entry or a
local override prevents A5OS from replacing the administrator's choice.

NetworkManager keeps its normal dispatcher. On a system using networkd,
its separate dispatcher runs when networkd starts, including after boot.
GNOME Shell's Ubuntu service limits glibc to two allocation arenas and
uses 128 KiB thresholds for trimming and mapping large allocations.
Direct children can inherit these settings.

We installed an earlier A5OS test ISO in KVM, upgraded to `0.15.1+ubuntu26.10.7` and
compared it with `0.15.2+ubuntu26.10.1` on copies of the same disk.
Both used Ubuntu 26.10, kernel 7.3.0-23-generic, GNOME 51, greetd,
Chromium 3622, App Center 1522 and Snap desktop integration 403.
Each boot used four vCPUs on an Intel Core i7-14700, 4 GiB RAM and VirtIO
graphics at 1×. Welcome was complete, the display stayed awake and no
apps were open. The account had no calendar or online accounts.

To measure the desktop without a second login or sampler in the guest,
we added `-device virtio-balloon-pci,id=balloon0` and used QEMU's local
monitor. Set `guest-stats-polling-interval` to 1 on
`/machine/peripheral/balloon0` with QMP `qom-set`. Read `guest-stats` via
`qom-get` and count each new `last-update` once. Subtract
`stat-available-memory` from `stat-total-memory` in bytes. We left the
balloon uninflated, waited 115 seconds from submitting the password and
took the median of three consecutive 30-second window medians.
850 MB is 810.62 MiB.

| Display and boot | RAM in MB | RAM in MiB |
| --- | ---: | ---: |
| 720p before | 909.4 MB | 867.2 MiB |
| 720p boot 1 | 837.8 MB | 799.0 MiB |
| 720p boot 2 | 852.4 MB | 812.9 MiB |
| 720p boot 3 | 840.5 MB | 801.5 MiB |
| 1080p before | 932.8 MB | 889.6 MiB |
| 1080p after | 881.7 MB | 840.9 MiB |

The median across the three updated 720p boots was 840.5 MB. Two of
the three were below 850 MB. The 1080p run stayed above this target.

Each row represents a separate boot. Some guests ran concurrently. The
counters reported no swap activity. This is a fresh-account result on
virtual displays. Existing calendars, hardware graphics, startup jobs
and higher resolutions can change it.

On separate 720p boots with a serial login and the original Python
sampler (`--settle 110 --seconds 30 --repeat 3 --top 35`), RAM fell
from 882.1 to 813.4 MiB (924.9 to 853.0 MB). The updated run includes
11.3 MiB of sampler PSS. Shell PSS fell from 232.8 to 220.9 MiB. CPU
across four vCPUs was 0.067%, 0.050% and 0.050% before, then 0.125%,
0.008% and 0.025%. These readings do not establish a CPU improvement.

### Launcher tradeoff

On the same host, the [quick action test](https://github.com/a5os-project/lumen/blob/main/tests/gnome/action_bench.py)
used a private GNOME 51 Wayland display at 1280 × 720, 60 Hz, scale 1, with
software rendering and release binaries. One fresh process took 761 ms from
Super to a focused GTK frame before the change and 87 ms afterwards. The
previous session normally started that process at login. Median warm opens
over 50 trials took 21.9 and 22.6 ms respectively. The Shell entry accepts
typing during startup. The [idle test](https://github.com/a5os-project/lumen/blob/main/tests/gnome/idle.py) verified
immediate typing and submission both at login and after the two-minute
timeout. These observations exclude physical input and scanout.

The dock and launcher use GTK 4.24's per-display renderer override for
Cairo. This private GTK interface is version gated. Other versions keep
GTK's default, and an explicit `GSK_RENDERER` wins. Applications launched
by either component keep their own rendering settings.

## Compare two packaged builds

Run from the repository root on Ubuntu Desktop 26.10. Use the same computer,
power mode and display configuration. Allow other builds to finish first.
Keep the CSV files with the package manifests. For small differences, repeat
in reverse order and inspect individual samples.

```sh
agent-job bash tests/launch.sh dist/0.15.0+ubuntu26.10.7 3 > dist/baseline.csv
agent-job bash tests/launch.sh dist/0.15.1+ubuntu26.10.3 3 > dist/candidate.csv
agent-job bash tests/launch.sh dist/0.15.1+ubuntu26.10.3 5 player settings
```

The [launcher](../tests/launch.sh) verifies the two package checksums against
the selected manifest, extracts them and compiles the schemas in a temporary
directory. It uses a fresh home, private D-Bus, simulated UDisks2 and Xvfb at
1280 × 900, scale 1. GTK uses Cairo except for Player, which uses software GL.
The test requires the desktop runtime dependencies, Cargo, Xvfb, xauth,
dbus-run-session, Python D-Bus and PyGObject. The Rust observer is a test
tool and ships in none of the desktop packages.

Each sample launches a new process with no documents. The first run of each
app is separate. Filesystem caches stay warm and the apps share a test session.
The median covers the following runs, configurable from 1 through 99.

| CSV field | Measurement |
| --- | --- |
| `map_ms` | Time from spawning the process to observing its first full-size X11 window |
| `header_ms` | Time from spawn to the first horizontal variation in header pixels, sampled about every 2 ms |
| `pss_mib` | Proportional memory for the app process one second after header detection |
| `idle_cpu_pct` | CPU ticks over the following second, as a percentage of one core |
| `close_ms` | Time from a normal window close request to successful process exit |

Header pixels give an early indication of drawing. An app can still be
loading data. A zero CPU sample can hide work shorter than a clock tick.
Use the [Wayland tests](development.md#shell-integration) and a physical
display for input, frame presentation and GPU behavior.

### Packaged launch observations

Both runs used the i7-14700 and the same virtual display configuration.
Other isolated desktop tests ran concurrently. These are exploratory
samples. Small changes can come from load and shared memory accounting.
Initial and warm times below measure header drawing. Memory is the warm
median proportional set size (PSS). Timings used `0.15.1+ubuntu26.10.2`.
The final `0.15.1+ubuntu26.10.3` adds Rust greeter changes. Its apps, desktop,
Files, Lumen and a5snap package payloads matched the measured build
byte for byte.

| App | Initial, previous → updated (ms) | Warm, previous → updated (ms) | PSS, previous → updated (MiB) | Updated idle CPU | Updated close (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Calculator | 342.5 → 328.6 | 199.1 → 191.7 | 48.6 → 49.8 | 1% | 8.5 |
| Disks | 181.4 → 181.1 | 187.6 → 187.8 | 51.8 → 52.5 | 0% | 17.1 |
| Editor | 198.9 → 208.1 | 197.6 → 186.6 | 49.0 → 49.8 | 1% | 9.5 |
| Preview | 180.9 → 183.0 | 185.2 → 183.8 | 48.5 → 48.3 | 0% | 11.7 |
| Player | 818.3 → 846.1 | 439.3 → 453.1 | 177.7 → 184.8 | 0% | 107.8 |
| Settings | 213.6 → 227.0 | 223.6 → 220.1 | 119.8 → 126.8 | 0% | 14.9 |

Player and Settings ran again in reverse build order, with five warm samples
each. Player took 485.7 and 489.6 ms, respectively, and Settings took 257.8
and 224.6 ms, previous then updated. The memory difference changed direction
for both apps. Other work was running during these tests. The data does not
establish a general startup or memory improvement. Player still takes the
longest to draw in software GL. Profile its first frame on an accelerated
display before changing the playback backend.

## Horizon 0.15.1 component measurements

Component work started on `0.15.0+ubuntu26.10.4`. The package comparison
uses `0.15.0+ubuntu26.10.7` so both builds share the newer Horizon styling.
The measurements below isolate
specific operations on an Intel Core i7-14700 running Ubuntu 26.10. Rust code
was optimized. Graphical fixtures used private sessions at 1×. Runs shared
the development machine with other jobs. Compare within each row only.

| Operation | Previous | Updated | Conditions |
| --- | ---: | ---: | --- |
| Files checks whether 500 selected archives can be extracted | 1,007 ms | 0.71 ms | Median of five, 8,000 empty ZIP files on tmpfs, two pinned cores |
| Files advances the preview selection | 4.60 ms | 0.14 ms | Same fixture, excludes rendering and decoding |
| Settings opens saved network profiles | 1,039 ms | 129 ms | Median of eight warm paints, 50 simulated profiles, Cairo |
| Editor searches for absent text | 124.1 ms | 12.2 ms | Median of five warm scans, 250,000 lines in 17.5 MB, excludes debounce and scheduling |
| a5snap moves from picker to editor | 116 ms | 84 ms | Median of nine warm runs, 3840 × 2160, Cairo |
| a5snap redraws a 50-step redaction drag | 1,320 ms | 120 ms | Median CPU time over five warm runs, same image |
| Preview converts a 3840 × 2160 RGBA frame | 53.8 ms | 35.3 ms | Warm median, pixel conversion only |
| Calculator evaluates 1/3 | 3.91 µs | 1.50 µs | Median of seven warm measurements |
| Welcome exits when setup is already complete | 47.7 ms | 16.4 ms | Median of 24 alternating warm runs |
| Release tooling verifies the package index | 119.0 ms | 76.8 ms | Median of ten alternating warm runs, 72 MiB synthetic archive |

Files now uses the selected rows directly. Reproduce the large-folder fixture
with `(cd harbor && bash tests/cut.sh --release)`. Folder listing and filename
search stayed close to 220 ms and 215 ms respectively. The archive numbers
exclude extraction. Settings builds editors on expansion and retains unsaved
changes. Its initial resident memory rose from 231 to 237 MiB in that test.
a5snap retains one scaled image up to 16 MiB. Observed resident memory
rose from 191 to 194 MiB. Release verification's peak traced Python allocations
fell from 33 MiB to 0.63 MiB.

### Work avoided

- The dock reused window information across 50 moves, eliminating 350 desktop
  ID lookups and 50 list reads. The panel combined 500 refreshes into 100 in
  a synthetic burst test.
- For ten divider moves, tiling calculated 20 frames instead of 60. Alt+Tab
  read 39 sets of bounds across 27 reveals, down from 175. Overview ran 17
  full updates instead of 23 across 41 requests.
- Control Center created no hidden mixer rows for four transient streams.
  The volume overlay skipped 202 redundant style calls across 101 updates.
- Disks ignored 51 simulated job signals without taking a new drive snapshot.
  Player stopped 96 invisible timeline changes in four seconds of fullscreen
  24 fps playback. Its GTK callbacks fell from 192 to 103 in that fixture.
- Welcome starts with 120 widgets instead of 344. Initialized terminal
  profiles skip the setup process. In a fresh GTK theme lookup, indexing
  icons at package build time removed 24 directory reads under A5OS/scalable.
  With the final theme, three lookups on a new GTK icon theme took a median
  3.67 ms with the index and 5.16 ms without it over 79 warm trials each.

### Where latency remains

In 0.15.1, Lumen prepared two pages of matches immediately. Scrolling and
keyboard navigation could reveal the rest. In 50 warm Xvfb/Cairo samples the
median GTK work for the first letter dropped from 4.46 to 2.06 ms. In 60 warm
GNOME Wayland samples at 60 Hz with software rendering, median key-to-paint
time stayed near 24 ms. The 95th percentile for rapid `ed` input rose from
28.25 to 41.58 ms under shared load. Retest on a quiet accelerated desktop
before drawing conclusions about perceived launcher speed.

A follow-up with the two themed package builds used the
[Wayland search benchmark](https://github.com/a5os-project/lumen/blob/main/tests/gnome/search_bench.py). Each run
discarded four warm-ups per query, then kept 60 observations per query. A
panel expansion is the first taller Lumen frame. It can occur before all
keystrokes have been processed. The median time to show the empty bar moved
by close to one display frame. The more consistent 95th percentiles and the
similar search times give little evidence for a change in perceived latency.

| Action | Previous median | Updated median | Previous p95 | Updated p95 |
| --- | ---: | ---: | ---: | ---: |
| Super to empty bar | 24.40 ms | 10.35 ms | 27.92 ms | 26.08 ms |
| First `e` to panel expansion | 28.69 ms | 29.87 ms | 31.63 ms | 31.68 ms |
| Rapid `ed` to panel expansion | 28.49 ms | 30.09 ms | 31.33 ms | 31.65 ms |

Editor yields between batches. One exceptionally long line can still occupy
the UI thread for more than 3 ms. Measure search, text layout and scrolling
separately. If the destination line is still unmeasured, the editor waits for
GTK layout before scrolling there. Run `bash apps/editor/tests/layout.sh`
to check that the match on line 60,001 reaches the viewport.

### Sign-in

The [startup fixture](../display-manager/tests/startup.sh) recorded 47.47 ms
to the first paint of the packaged Rust sign-in preview and 42.81 ms on the
second launch. The first launch requested eviction of the temporary
executable only. A private headless Cage session used software rendering.
GTK registered with the accessibility service and the desktop portal stayed
inactive. This single pair excludes compositor startup, authentication and
the user session.

Physical cold boot, real storage, GPU acceleration and a live NetworkManager
installation need separate measurements.

## Super+Return

A5OS starts the Ghostty service without creating a window. The first
user window initializes OpenGL. This avoids tearing down a temporary
window while GTK still has pending Wayland text input events.
The [terminal test](../tests/terminal/session.sh) checks that no Ghostty
window is created and no Bash startup file runs during preparation. It then
opens two windows, closes both and opens a third in the same process.
To measure memory before the first window and after closing both, let
GTK’s 15-second cache timeout elapse at each step.

```sh
A5OS_TERMINAL_NATIVE=1 A5OS_TERMINAL_IDLE=18 bash tests/terminal/session.sh
```

The [extension](../packages/a5os-desktop/usr/share/gnome-shell/extensions/terminal@a5os/extension.js)
lowers glibc’s threshold for separate memory mappings from 128 to 32 KiB
for the prepared Ghostty process. This lets glibc return more renderer
allocations to the kernel when a window closes. Ghostty passes the original
value to shells and commands. The extension leaves a missing or customized
threshold alone. GTK and Ghostty keep their default renderers.

The following measurements used the earlier hidden renderer window.
They do not measure the current windowless startup.

We alternated three fresh sessions per setting on a shared Intel Core
i7-14700 host with a GeForce RTX 4070, Ubuntu 26.10, GNOME Shell 51 and
Ghostty 1.3.0. Each private Wayland session used a fresh home and cache,
the packaged Shell allocator settings and two virtual displays at
1440 × 900 and 1280 × 800, both at 60 Hz and 100% scale. These are medians
for the Ghostty process. PSS apportions shared pages between processes,
so changes in other GPU clients can affect the totals.

| After 18 seconds idle | Previous PSS | Updated PSS | Previous anonymous PSS | Updated anonymous PSS |
| --- | ---: | ---: | ---: | ---: |
| Before the first window | 128.0 MiB | 111.1 MiB | 87.4 MiB | 70.8 MiB |
| After closing both windows | 148.3 MiB | 122.3 MiB | 103.1 MiB | 77.0 MiB |

The updated process used 0 to 2 CPU ticks per idle interval.
The earlier 122 MiB figure came from five sessions with Cairo,
a three-second wait and no Shell allocator settings. The test still
selects Cairo and sets `LIBGL_ALWAYS_SOFTWARE=1` when
`A5OS_TERMINAL_NATIVE` is omitted.

| From shortcut delivery | First window | Second window | Reopen |
| --- | ---: | ---: | ---: |
| Full focused frame, previous | 60.9 ms | 32.7 ms | 35.3 ms |
| Full focused frame, updated | 42.6 ms | 36.7 ms | 35.6 ms |
| First content update, previous | 101.6 ms | 48.8 ms | 68.1 ms |
| First content update, updated | 84.6 ms | 65.9 ms | 68.1 ms |
| Command completion observed, previous | 386.4 ms | 345.7 ms | 372.5 ms |
| Command completion observed, updated | 375.6 ms | 348.4 ms | 378.0 ms |

Three runs are too few to establish a change in launch speed. The
first content update ranged from 68.1 to 118.2 ms with the new setting.
Across the six repeat launches, the median was 68 ms for both settings.
These timings exclude physical input and scanout. Ghostty can display
its frame before the terminal accepts input. The test sends `touch ready`
on the next client update and checks for the file every 25 ms. The
private bus lacks a systemd user manager, so command times include
Ghostty’s 250 ms scope timeout. The prompt may appear later.

In separate single trials the first frame took 404 ms with the defaults
from `d2f9ea8` and 218 ms with just the windowless service running.
The service alone used 14 MiB but still had to initialize OpenGL on
first use. A separate 128-second idle check confirmed the prepared
process still served the first request. The application stays ready
until quit or logout. Standalone commands and F12 keep their normal
lifetimes.

## Lumen search and startup

The [catalog benchmark](https://github.com/a5os-project/lumen/blob/main/tests/gnome/catalog_bench.py) adds 1,000
matching desktop entries to the selector fixture. Run it with the
[standalone checks](https://github.com/a5os-project/lumen/blob/main/README.md#verification). The release builds used
Rust 1.97.1 and GTK 4.24.1 on an Intel Core i7-14700 running Ubuntu 26.10.
Each run used a private GNOME Shell 51.0 Wayland session, software rendering
and one 1280 × 720 virtual display at 60 Hz and 100% scale on a shared host.

### Earlier Start layout with favorites and All Apps

The private Wayland catalog run used the same equipment and 1,000 extra
desktop files. It measured 12 fresh processes with warm filesystem caches
and 100 warm opens after four warmups. The app fixture wrote a marker for
the immediate `smoke` query. The warm typing test searched for `quartz`.

| Operation | Median | p95 |
| --- | ---: | ---: |
| Fresh Super to focused GTK paint | 69.75 ms | 89.03 ms |
| Fresh Super through immediate typing and launch marker | 76.48 ms | 97.99 ms |
| Warm Super to focused GTK paint | 32.15 ms | 35.72 ms |
| First key to first results frame | 31.82 ms | 34.07 ms |
| GTK thread CPU for typing, including 250 ms of settling | 16.45 ms | 20.17 ms |

The hidden process registered zero CPU ticks over five seconds and 16.2 MiB
of proportional memory, including 13.0 MiB anonymous. The observer sees
the first compositor paint at the new size. Result order can still settle
after that paint. These figures exclude display scanout and physical input.
Warm opening and typing cost more in this run than in the historical
ten-item menu run below. The builds, animations and host load differed.

A separate scrolling probe compared the release launcher at `a188a88`
with `9cb6632` on a private 1280 × 720 Xvfb display at 1×, GTK 4.24.1,
Cairo, with accessibility off. Both builds ran on the same shared i7-14700.
Each trial retyped a query matching 1,000 synthetic apps, waited 220 ms,
then sent Page Down twice. The probe read the main thread’s Linux
`schedstat` CPU counter over 180 ms following each press. Both builds
reached result 13. The table covers 50 warm trials after two warmups.

| GTK main-thread CPU | Previous median | Previous p95 | Batched median | Batched p95 |
| --- | ---: | ---: | ---: | ---: |
| First Page Down | 38.63 ms | 48.31 ms | 10.21 ms | 11.24 ms |
| Second Page Down | 14.54 ms | 20.87 ms | 7.95 ms | 9.32 ms |

The launcher now prepares a bounded number of additional rows as selection
approaches the end of the current list. An explicit jump can still load
rows through that destination. The scrolling probe measures CPU time only.

### Centered Start and search

These measurements predate the menu fade. The focused paint records
when the menu can take input. The animation can continue after that point.
Super opened the ten-item menu with the search field focused. This run
used 12 fresh processes with warm filesystem caches and 100 warm opens
after four warmups. The fresh launch test sent Super, `smoke` and Enter
without delays. The test application created a marker file.

| Operation | Median | p95 |
| --- | ---: | ---: |
| Fresh Super to focused GTK paint | 86.24 ms | 158.95 ms |
| Fresh Super through immediate typing and launch marker | 95.05 ms | 167.57 ms |
| Warm Super to focused GTK paint | 19.13 ms | 21.48 ms |
| First key to first results frame | 33.20 ms | 34.79 ms |
| GTK thread CPU for typing `quartz` | 10.05 ms | 15.39 ms |

The first results frame is the first paint at a smaller height. The results
can still change as GTK processes the rest of the query. CPU time includes
250 ms of settling. The hidden process used zero reported CPU ticks in five
seconds and 11.2 MiB of proportional memory, including 4.9 MiB anonymous.
With only 12 fresh samples the reported p95 is the slowest launch. These
timings exclude physical input and scanout.

### Earlier search optimizations

Before unifying Start and search, two consecutive runs compared revision
`1d885bc` with the optimized launcher. Both opened a search field alone on
Super. Their expansion timings measure the first taller frame. The centered
menu above was measured separately.

| Operation | Previous median | Updated median | Previous p95 | Updated p95 |
| --- | ---: | ---: | ---: | ---: |
| Fresh Super to focused GTK paint | 103.14 ms | 85.84 ms | 121.01 ms | 94.76 ms |
| Fresh Super through immediate typing and launch marker | 129.21 ms | 92.20 ms | 143.56 ms | 105.81 ms |
| Warm Super to focused GTK paint | 18.90 ms | 20.57 ms | 32.68 ms | 21.81 ms |
| First key to panel expansion | 31.62 ms | 31.76 ms | 33.56 ms | 33.12 ms |
| GTK thread CPU for typing `quartz` | 51.62 ms | 16.20 ms | 58.63 ms | 18.28 ms |

The 12 fresh processes per build used warm filesystem caches. Super, `smoke`
and Enter went to the virtual keyboard without pauses. The marker is a file
created by a test launcher. Over 100 warm cycles after four warmups, the
main thread CPU measurement includes 250 ms of settling after expansion.
GTK initially creates one page plus a scroll target and reuses matching
rows as the query narrows. Scrolling or paging can still trigger further
work. The paint measurements exclude final result ordering, physical
input and scanout.

Warm Super took 1.67 ms longer at the median and 10.87 ms less at the 95th
percentile. First expansion changed by less than 1 ms. Timing varied across
runs on this host. An earlier pair, before adding Start, measured warm Super
at 15.06 and 14.77 ms and typing CPU at 54.60 and 10.19 ms respectively.

Both hidden processes used zero reported CPU ticks in five seconds.
Proportional memory (PSS) after the warm cycles measured 24.0 and 18.5 MiB.
Shared pages make this figure sensitive to other processes. Anonymous PSS
measured 16.4 and 10.9 MiB. A separate 100-cycle run with shorter pauses
measured 16.3 and 10.8 MiB, stable from cycle 25 to cycle 100.

The [Rust benchmark](https://github.com/a5os-project/lumen/blob/main/crates/search/benches/catalog.rs) times ranking
separately. Seven alternating release runs pinned to logical CPU 10 used
1,000 warm queries per case. The median of run medians for 1,000 synthetic
apps plus 100 windows went from 165.60 to 6.78 µs. First-letter searches
on the same data went from 125.84 to 15.59 µs. These timings exclude GIO,
GTK and the compositor.

### Packaged Start menu

Run the [packaged session test](../tests/lumen-default.sh) in benchmark mode
from the repository root after building the packages.

```sh
A5OS_START_BENCH=1 agent-job bash tests/lumen-default.sh
```

The twelve-row Start list was tested with the packaged top bar and dock,
two fixture apps and 1,000 additional desktop files on the same 1280 × 720
virtual display. The release build ran on the shared Core i7-14700 host
with software rendering at 60 Hz and 100% scale. There were 12 fresh
processes with warm filesystem caches and 50 warm cycles after four warmups.
Opening ends at the first focused paint. Navigation ends at the first
paint at the new size. The test waits for the opening and closing animations
to finish between operations, outside the measured intervals.

| Start list operation | Median | p95 |
| --- | ---: | ---: |
| Fresh Super+Space to Start | 77.95 ms | 112.63 ms |
| Warm Super+Space to Start | 27.16 ms | 37.12 ms |
| Ctrl+1 to All Apps | 33.09 ms | 35.20 ms |
| Left arrow back to Start | 28.73 ms | 31.15 ms |

The earlier packaged favorites view used one visible pin, two fixture applications,
1,000 extra desktop files and the Ubuntu session’s top bar and dock. The
test used 12 fresh launches and 50 warm cycles after four warmups on the
same virtual display. It timed the first focused stage paint and the first
frame at the new size for each navigation step. The standalone catalog
test above used a different session and set of favorites.

| Packaged operation | Median | p95 |
| --- | ---: | ---: |
| Fresh Super+Space to Start | 71.17 ms | 102.32 ms |
| Warm Super+Space to Start | 17.02 ms | 35.35 ms |
| Ctrl+1 to All Apps | 25.13 ms | 27.86 ms |
| Left arrow back to Start | 29.39 ms | 32.90 ms |

In the historical runs below, the Ubuntu session loaded the
packaged top bar, dock and ten-item Start menu with two fixture apps and
1,000 additional desktop entries. The test sent Super+Space and waited for the first paint
with Lumen focused. It checked the window geometry after each transition.
For navigation, the timer stopped at the first paint at the new size.

| Operation | Run 1 median | Run 1 p95 | Run 2 median | Run 2 p95 |
| --- | ---: | ---: | ---: | ---: |
| Open Start in a fresh process | 138.46 ms | 1,111.09 ms | 71.51 ms | 114.47 ms |
| Reopen Start | 20.54 ms | 21.69 ms | 19.76 ms | 21.67 ms |
| Right arrow to Apps | 24.76 ms | 28.95 ms | 24.83 ms | 28.50 ms |
| Left arrow back to Start | 30.39 ms | 31.68 ms | 31.07 ms | 32.44 ms |

Each run used the same build with 12 fresh launches, warm filesystem
caches and 50 warm cycles after four warmups. Fresh launch times varied
substantially. The first run included a delay of over a second. The
repeat did not reproduce that delay and the cause remains unconfirmed.
Each warm cycle opened Apps and returned to Start before dismissal.
This version reused static home rows across opens. It dropped the window
snapshot, cleared the query and reset the selection.
