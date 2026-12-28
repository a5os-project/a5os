# System Monitor

Press **Super+Ctrl+T**, click the pulse in Control Center or run
`a5os-monitor`. Performance opens on CPU. The sidebar collapses in a
narrow window. Use the sidebar button at the top left to reopen it.

## Inspect a busy thread

1. On **CPU**, click the grid button beside **All processors**. Each tile
   represents one logical processor. Select a tile for its full graph.
   Use the selector to return to the whole machine.
2. Press **Ctrl+F** and type the application name or an exact process ID.
   Expand a group or open **Details** for a flat list of processes.
3. Click the list button on the process row to open **Threads**. Search
   by thread name or ID. The busiest threads appear first. Escape clears
   a search, then closes the dialog.

A software thread can move between logical processors. The CPU grid shows
where the work runs. Threads shows which part of a process used the CPU.
One fully busy logical processor reads 100% in Threads. The main process
table uses total machine capacity. On a machine with 20 logical processors,
the same work accounts for about 5% of the total.

## Shortcuts and scope

| Key | View | What it shows |
| --- | --- | --- |
| Ctrl+1 | Processes | Groups by kernel name and owner. Linux may shorten names. Select Name, CPU or Memory to sort. |
| Ctrl+2 | Performance | CPU, memory, disk, network and supported GPUs. Hover over a graph to read a sample. |
| Ctrl+3 | App History | Observed CPU time and peak resident memory by name and owner. History accumulates while process views are open, keeps up to 4,096 entries and clears on exit. |
| Ctrl+4 | Startup Apps | Choose which XDG applications start when you sign in. Confirmed changes apply to your account at the next sign-in. System entries use a private override. |
| Ctrl+5 | Users | Resource usage by process owner. Expand an owner to inspect individual processes. |
| Ctrl+6 | Details | One row per process, including its PID, owner, CPU and memory. |
| Ctrl+7 | Services | Search loaded user or system services. Confirm a start, stop or restart through systemd. Refresh to see the latest state. |

**Ctrl+P** pauses and resumes the main graphs and table. **Ctrl+F** focuses
the current search or opens Processes from a graph. **Ctrl+W** closes the
window. There is no background service.

The monitor samples approximately once per second and retains 60 readings
in memory. The time axis grows as measurements arrive. Disk and Network
show aggregate rates, with a selector for individual devices when available.
The statistics below the chart cover the whole machine.

- Physical memory in use is MemTotal minus MemAvailable. Process memory is
  resident size, so shared pages can count more than once in a group.
- Disk includes whole devices with a sysfs device link. Network includes
  non-loopback interfaces, including virtual interfaces. Both graphs scale
  to recent throughput. Percentage charts use 0–100%.
- GPU shows the busiest supported device. The monitor reads DRM
  `gpu_busy_percent` and optionally uses the NVIDIA driver's existing
  `libnvidia-ml.so.1`. GPU stays hidden without a reading.
- End Process sends SIGTERM to one owned process after confirmation.
  Cancel is the default. The monitor opens a pidfd and rechecks the start
  time, name and ownership before signaling through that descriptor.
  Thread inspection is read-only and stops when the dialog closes.

## Checks

From the repository root, run as an ordinary user.

```sh
cargo test --locked -j2 --manifest-path apps/Cargo.toml -p a5os-monitor
MONITOR_HISTORY_SECONDS=61 bash apps/monitor/tests/ui.sh
```

Unit tests cover counter resets, CPU hotplug, thread identity, process
ownership, startup overrides and a disposable sleep process. The UI test
uses Xvfb, a private D-Bus service manager, temporary startup entries and
two named test processes. Inspect the grid, thread search, cancellation,
empty and compact captures under `dist/monitor/`. Review screenshots for
private names before sharing.
