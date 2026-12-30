# A5OS applications

The [Cargo workspace](Cargo.toml) shares Rust dependencies and a
[GTK interface library](ui/README.md). Each app has its own process,
launcher, icon and application ID. The [Debian builder](scripts/build-deb)
ships the desktop applications, a5top and the [agent MCP server](agent/README.md)
in `a5os-apps`. The desktop package supplies
[session defaults](../packages/a5os-desktop/usr/share/ubuntu/applications/ubuntu-mimeapps.list).
User choices take precedence.

| Application | Command | Try it |
| --- | --- | --- |
| [Settings](settings/README.md) | `a5os-settings background` | Choose light or dark mode and set the accent color. |
| [Wallpaper](settings/README.md) | `a5os-settings wallpaper` | Browse the six pictures with the arrow keys. Press Enter to keep one or Esc to cancel. |
| [Editor](editor/README.md) | `a5os-editor notes.json` | Format JSON with **Ctrl+Shift+J**. A single undo restores the input. |
| [Preview](preview/README.md) | `a5os-preview document.pdf` | Press **Ctrl+C** and drag to copy a region. Use **Ctrl+T** to recognize text locally. |
| [Player](player/README.md) | `a5os-player movie.mp4` | Press **P** to watch in a compact window. Press **Esc** to restore the controls. |
| [Calculator](calculator/README.md) | `a5os-calculator` | Type `0.1+0.2`, press **Enter** and reuse the result. |
| [Terminal monitor](monitor/README.md#terminal-monitor) | `a5top` | Press **/** to find a process and **Enter** for its threads. |
| [System Monitor](monitor/README.md) | `a5os-monitor` | Press **Ctrl+F** to find a process, **Ctrl+M** for Mini Monitor or **Ctrl+I** for Resource Insights. |
| [Disks](disks/README.md) | `a5os-disks` | Check free space and open a mounted volume in Files. |

[Files](../harbor/README.md) handles folders and archive activation separately.
The archive preview never starts extraction without a user action.
For additional apps, open [Software](../README.md#software-and-flatpak).
It manages Flatpaks from Flathub, including the default Chromium browser.

## Build and verification

Run the [development checks](../docs/development.md#desktop-application-checks)
from the project root. `make build` creates the full set of packages.
`bash tests/apps-default.sh` extracts them to a private directory and
exercises fresh and customized associations, editing, media playback,
logout and native Wayland activation. Use an isolated test session for
manual checks. A running Settings instance writes real user preferences.

## Measuring startup

Use the [packaged launch benchmark](../docs/performance.md) to compare all
seven apps. It records window mapping and header drawing separately. Run it
on each candidate under comparable load.

## Performance baseline

Local measurements for build `0.10.2+ubuntu26.10.1` on an Intel Core
i7-14700 running Ubuntu 26.10. These are development observations.
Use the same inputs and display backend when comparing future builds.

| Application | Initial window | Warm window | Warm memory |
| --- | ---: | ---: | ---: |
| Settings | 317 ms | 184 ms | 121 MiB |
| Editor | 177 ms | 178 ms | 50 MiB |
| Preview | 187 ms | 196 ms | 50 MiB |
| Player | 318 ms | 312 ms | 184 MiB |

The test launched the packaged executables with no documents inside one
private Xvfb session at 1×. It used the Cairo renderer for the first three
apps and software GL for Player. Each run started a new process. A monotonic
timer measured from just before process creation to the X11 MapNotify event
for its first full-size window. Memory is proportional set size from
`/proc/PID/smaps_rollup` one second later. The initial runs used existing
filesystem caches. Warm columns are medians of the next three runs per app.
This measurement excludes document readiness, input latency and first-frame
presentation on a physical Wayland display.

We also measured Preview file processing separately in a headless
release build on the same machine. Replacing the intermediate PNG encoding
with a direct pixel transfer reduced the median of three warm runs from
734 to 227 ms for a 4K JPEG and from 229 to 95 ms for one PDF page.
The first runs took 770 and 242 ms before the change, then 249 and 104 ms.
Timing ended when the decoded frame was ready. A separate Editor check
formatted 3.1 MB of JSON in 17.3 ms initially and 12 ms warm, excluding
GTK layout. Real-world results depend on document content, caching and
desktop load.
