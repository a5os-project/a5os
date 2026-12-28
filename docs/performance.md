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

### Matching wallpaper size to the displays

The A5OS greetd session now uses the smallest bundled image that covers
every active display at its physical resolution. The desktop build generates
720p, 1080p and 1440p versions of all six Horizon wallpapers. The original
4K files and GSettings paths stay in place. Custom images, non-zoom modes
and GDM sessions keep GNOME's normal behavior. The desktop deb grew by
9.8 MiB. A change to GNOME's background module disables the optional
optimization until its source has been reviewed again.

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

### Starting calendar and network services when needed

On a fresh account the Ubuntu session now waits until the first opening
of the date menu to request calendar events. The optional date menu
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

On the same host, the [quick action test](../lumen/tests/gnome/action_bench.py)
used a private GNOME 51 Wayland display at 1280 × 720, 60 Hz, scale 1, with
software rendering and release binaries. One fresh process took 761 ms from
Super to a focused GTK frame before the change and 87 ms afterwards. The
previous session normally started that process at login. Median warm opens
over 50 trials took 21.9 and 22.6 ms respectively. The Shell entry accepts
typing during startup. The [idle test](../lumen/tests/gnome/idle.py) verified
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
Files, Lumen and Screen Capture package payloads matched the measured build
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
| Screen Capture moves from picker to editor | 116 ms | 84 ms | Median of nine warm runs, 3840 × 2160, Cairo |
| Screen Capture redraws a 50-step redaction drag | 1,320 ms | 120 ms | Median CPU time over five warm runs, same image |
| Preview converts a 3840 × 2160 RGBA frame | 53.8 ms | 35.3 ms | Warm median, pixel conversion only |
| Calculator evaluates 1/3 | 3.91 µs | 1.50 µs | Median of seven warm measurements |
| Welcome exits when setup is already complete | 47.7 ms | 16.4 ms | Median of 24 alternating warm runs |
| Fallback GDM selects a single account after the list is ready | 24.7 ms | 0.22 ms | Three private GNOME 51 runs, excludes authentication |
| Release tooling verifies the package index | 119.0 ms | 76.8 ms | Median of ten alternating warm runs, 72 MiB synthetic archive |

Files now uses the selected rows directly. Reproduce the large-folder fixture
with `(cd harbor && bash tests/cut.sh --release)`. Folder listing and filename
search stayed close to 220 ms and 215 ms respectively. The archive numbers
exclude extraction. Settings builds editors on expansion and retains unsaved
changes. Its initial resident memory rose from 231 to 237 MiB in that test.
Screen Capture retains one scaled image up to 16 MiB. Observed resident memory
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

Lumen now prepares two pages of matches immediately. Scrolling and keyboard
navigation can reveal the rest immediately. In 50 warm Xvfb/Cairo samples the
median GTK work for the first letter dropped from 4.46 to 2.06 ms. In 60 warm
GNOME Wayland samples at 60 Hz with software rendering, median key-to-paint
time stayed near 24 ms. The 95th percentile for rapid `ed` input rose from
28.25 to 41.58 ms under shared load. Retest on a quiet accelerated desktop
before drawing conclusions about perceived launcher speed.

A follow-up with the two themed package builds used the
[Wayland search benchmark](../lumen/tests/gnome/search_bench.py). Each run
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
the user session. The fallback GDM measurement above applies only to its
account selector.

Physical cold boot, real storage, GPU acceleration and a live NetworkManager
installation need separate measurements.
