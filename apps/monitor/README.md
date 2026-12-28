# System Monitor

Press **Super+Ctrl+T**, click the pulse in Control Center or run
`a5os-monitor`. Performance opens on CPU. The sidebar collapses in a
narrow window. Use the sidebar button at the top left to reopen it.

<p align="center">
  <a href="../../artwork/previews/monitor.png"><img src="../../artwork/previews/monitor.png" width="82%" alt="One minute of CPU activity on a machine with performance and efficiency cores"></a>
</p>

## Inspect a busy thread

1. On **CPU**, click the grid button beside **All processors**. Each tile
   represents one logical processor. Select a tile for its full graph.
   Use the selector to return to the whole machine. On supported CPUs,
   **P** and **E** distinguish performance and efficiency cores.
2. Press **Ctrl+F** and type the application name or an exact process ID.
   Expand a group or open **Details** for a flat list of processes.
3. Click the list button on the process row to open **Threads**. Search
   by thread name or ID. Select a thread to follow its CPU history,
   priority and allowed CPUs. Escape clears the search, then closes
   the dialog.
4. Double-click an individual process or press **Enter** to inspect its
   memory and CPU history, open files and active TCP or UDP connections.
   Use **Overview** to find its executable in Files. The inspector reads
   only the selected detail page and stops when closed or minimized.

![A demo process with the Render worker selected and its CPU history visible](../../artwork/previews/monitor-threads.png)

A software thread can move between logical processors. The CPU grid shows
where the work runs. Threads shows which part of a process used the CPU.
One fully busy logical processor reads 100% in Threads. The main process
table uses total machine capacity. On a machine with 20 logical processors,
the same work accounts for about 5% of the total.

## Shortcuts and scope

| Key | View | What it shows |
| --- | --- | --- |
| Ctrl+1 | Processes | Groups by app and owner using desktop scopes, services and parent processes. Expand an app to see its helpers. |
| Ctrl+2 | Performance | CPU, memory, disk, network and supported GPUs. Hover over a graph to read a sample. |
| Ctrl+3 | App History | Observed CPU time and peak resident memory by name and owner. History accumulates while process views are open, keeps up to 4,096 entries and clears on exit. |
| Ctrl+4 | Startup Apps | Choose which XDG applications start when you sign in. Confirmed changes apply to your account at the next sign-in. System entries use a private override. Activation times appear when systemd can match the entry. |
| Ctrl+5 | Users | Resource usage by process owner. Expand an owner to inspect individual processes. |
| Ctrl+6 | Details | One row per process, including its PID, owner, CPU and memory. |
| Ctrl+7 | Services | Search loaded user or system services. Check dependencies, activation time, the last result and recent logs. Confirm a start, stop or restart through systemd. |

**Ctrl+F** focuses the current search or opens Processes from a graph.
You can also type directly after **Ctrl+1**, **Ctrl+6** or opening Threads.
Escape clears the filter and returns keyboard focus to the page.
**Ctrl+P** pauses the main graphs, process table and Mini Monitor. A newly
opened process view still gets a first snapshot. The inspector stays live
so you can follow a thread while the main table stays still. While a
dialog covers a process table, whole-system process scans and App History
accumulation stop. Closing the dialog refreshes the table unless paused.

- **Ctrl+M** opens Mini Monitor. Minimize the main window to keep only
  the CPU, memory, GPU and network readings in view. Both windows share
  one sampler. Use the pin button on A5OS Wayland or compatible X11
  desktops. Other desktops show instructions for their window menu.
- **Ctrl+I** opens Resource Insights. Refresh to check the largest memory
  users, CPU throttling counters and apps blocking or delaying sleep.
- **Ctrl+W** closes the current window. Closing the main window also
  closes Mini Monitor. No background service runs after exit.

![Mini Monitor showing its pin control and CPU, memory, GPU and network activity](../../artwork/previews/monitor-mini.png)

## Read the numbers

Select **1 min**, **5 min**, **15 min** or **1 hour** on a chart. The
time axis grows as readings arrive, up to 3,600 samples per series at
roughly one per second. Charts keep only observed samples in memory.
Hover to inspect one reading. Disk and Network can focus on one device.
The statistics below those charts describe the whole machine.

In Processes or Details, select a column heading to sort, drag its edge
to resize or use **Choose Columns** to add measurements. Bars compare
values with the highest visible reading in that column. A dash means
there is no reliable reading. Optional measurements run only with their
columns enabled. Rates need two consecutive samples.

- **Memory** is resident size. Shared pages can count more than once.
  Machine memory in use is MemTotal minus MemAvailable.
- **Read and Write** use Linux process I/O counters when permitted.
  A group rate requires readings for every member.
- **Receive and Send** require existing systemd IP accounting and an
  exact match between the row and a stable system unit. Most desktop
  apps lack this data. The inspector can still show active connections.
- **GPU memory** sums the allocations reported for matching processes
  by supported NVIDIA drivers. A process using graphics and compute on
  the same GPU counts once. The Performance graph follows the busiest
  supported GPU through DRM or the installed NVIDIA library. DRM readings
  start immediately. To avoid loading the NVIDIA runtime just to view CPU,
  NVIDIA sampling starts when you select **GPU**, open **Mini Monitor** or
  enable **GPU memory** in a live process view. The sidebar says **On demand**
  when a GPU needs activation. NVIDIA history starts then and continues
  until you quit. Temperature, memory and video engine readings depend
  on the driver.

## Process controls

Select **Overview → Process Controls** on a process you own to suspend
or resume it, change priority or CPU affinity, or end its process tree.
Increasing the nice value lowers priority. Restoring priority may require
extra permission. Scheduling changes apply to current threads and can
partially succeed. Individual thread inspection stays read-only.

End Process and End Process Tree request a normal shutdown with SIGTERM.
Cancel is the default. The monitor checks ownership and process identity
and uses a pidfd for each signal. Tree actions include only confirmed
processes that still belong to that tree. Save your work first.

## Checks

From the repository root, run as an ordinary user.

```sh
agent-job bash apps/monitor/tests/extended.sh
MONITOR_HISTORY_SECONDS=61 agent-job bash apps/monitor/tests/ui.sh
MONITOR_EXTENDED=1 agent-job bash apps/monitor/tests/speed.sh
```

Unit tests cover counter resets, CPU hotplug, thread identity, process
ownership, startup overrides and a disposable sleep process. The extended
test runs these checks alongside a 500-row GTK thread list on a private
display, a simulated 600-process workload and live sampler timings. The UI test
uses Xvfb, a private D-Bus service manager, temporary startup entries and
two named test processes. Inspect the grid, thread search, cancellation,
empty and compact captures under `dist/monitor/`. Review screenshots for
private names before sharing.

Set `MONITOR_CAPTURE_GPU=1` for the extra GPU capture on a supported host.
The speed test uses Xvfb at 1× and Cairo. It measures the first painted
header, a 20-second live CPU view and keystroke-to-row latency. With
`MONITOR_EXTENDED=1` it also measures ten seconds each in Processes and
the probe's own Threads dialog. CPU percentages refer to one logical
processor. PSS apportions shared pages across running processes. Repeat
under similar system load and compare the same renderer. Verify native
Wayland pinning with `agent-job bash tests/apps-wayland.sh` after building
the package set.

On Ubuntu with libadwaita 1.10, Monitor loads the installed base stylesheet
once to avoid repeated parsing at launch. This stays local to the app.
Explicit `GTK_THEME` choices, other libadwaita versions and systems without
the expected resources use normal toolkit initialization. Recheck light,
dark, high contrast and the startup timings after toolkit upgrades.
