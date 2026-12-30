# Tiling latency and frame pacing

Run these commands from the A5OS checkout on a GNOME 51 development system.
The [runner](performance.sh) builds the locked release library, stages the
extension and boots a headless Shell on a temporary Wayland display. It uses
a disposable home, keyfile settings, isolated XDG directories and a private
D-Bus session. The [paint observer](performance.js) stays in the test tree.

```sh
make sources
agent-job bash tests/tiling/performance.sh
A5OS_TILING_SCALE=2 agent-job bash tests/tiling/performance.sh
agent-job tests/debian/run bash tests/tiling/performance.sh --software
```

The first two runs allow the default graphics driver. Check the reported
acceleration status and Mutter's primary render node. The last run uses
the rootless Debian test container without GPU devices. Some drivers ignore
`LIBGL_ALWAYS_SOFTWARE`, so `--software` fails if Shell reports acceleration.

## What the timer measures

The [driver](performance.py) opens two separate GTK 4 clients with scrollable
200-line documents, then splits them with Super+J. With Super held, it alternates
Left and Right to switch focus. It then alternates equals and minus to move the
shared divider 100 logical pixels in either direction. A single operation is in
flight. Each next key follows the previous matching paint.

Timing starts immediately before submission of the final keysym to Mutter's
private virtual keyboard and ends at the first Shell stage `after-paint`
timestamp with the expected focus, a mapped nontransparent focus border of
the correct width and both requested window widths. Each client actor must
match its buffer width. Both processes read the same monotonic clock. The
first sample is the first use of that operation in this session after setup.
System caches stay warm. Six further actions prepare each 40-sample warm run.

Frame pacing covers every interval between consecutive stage paints during
the warm actions, including intermediate paints. The number of paints varies
with animation and scheduling. A shorter interval alone cannot establish
faster response. The observer signal round trip affects when the next key is
submitted. This test excludes keyboard hardware, scanout and panel response.
A virtual 60 Hz output cannot establish physical refresh behavior.

## Example run on 30 December 2026

The host ran A5OS Horizon, Linux 7.3.11, GNOME Shell and Mutter 51.0, GTK
4.24.1 and GJS 1.90.1 on an Intel Core i7-14700. Mutter selected the NVIDIA
GeForce RTX 4070 as primary (driver 620.70.10). The software control used
the Debian test image with Cairo clients and Shell acceleration off.
The work area came from one 1440 × 900 logical display at 60 Hz with animations
enabled and the default 12-pixel gap. The 2× run rendered at 2880 × 1800.
All runs used the same release Rust library built with Rust 1.99.1.
The baseline used the extension and schema from `4803da9` and the candidate
used `d12b9ee`. Each row shows milliseconds from one test session. Warm values
give the median and the nearest-rank 95th percentile.

| Session | Action | First | Warm input to paint | Warm paint intervals | Intervals measured |
| --- | --- | ---: | ---: | ---: | ---: |
| Baseline 1× | Focus | 16.01 | 16.17 / 16.50 | 16.69 / 17.04 | 39 |
| Candidate 1× | Focus | 14.46 | 15.95 / 16.44 | 16.66 / 17.31 | 39 |
| Candidate 2× | Focus | 14.76 | 16.12 / 16.35 | 16.67 / 16.94 | 39 |
| Software candidate 1× | Focus | 15.09 | 15.84 / 16.23 | 16.69 / 17.04 | 39 |
| Baseline 1× | Resize | 32.57 | 32.63 / 33.33 | 33.34 / 33.88 | 39 |
| Candidate 1× | Resize | 33.36 | 32.63 / 33.64 | 16.66 / 17.34 | 79 |
| Candidate 2× | Resize | 33.22 | 32.71 / 33.20 | 16.67 / 17.24 | 79 |
| Software candidate 1× | Resize | 32.16 | 32.51 / 32.84 | 16.68 / 17.12 | 79 |

The candidate painted twice per warm resize, including an intermediate frame.
Both 1× builds took about two refresh periods to show both resized clients.
The results describe these sessions only. They do not measure drag latency,
hotplug, mixed-scale monitors, sustained GPU load or touch input.
