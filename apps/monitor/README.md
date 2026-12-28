# System Monitor

Run `a5os-monitor` or open **System Monitor**. It samples once a second
while open and keeps the last 30 readings in memory. Ctrl+P pauses and
resumes sampling. Ctrl+F finds a process by name or exact PID. Click a group
to see individual processes. Click Name, CPU or Memory to change the sort.

- CPU percentages use total machine capacity. Memory uses MemTotal minus
  MemAvailable. Process memory is resident size, so shared pages can count
  more than once in a group.
- Disk shows reads and writes across whole devices with a sysfs device
  link. Network sums non-loopback interfaces, including virtual interfaces.
  Both graphs scale to recent throughput. Percentage graphs use 0–100%.
- GPU shows the busiest supported device. The app reads DRM
  `gpu_busy_percent` and optionally uses the NVIDIA driver's existing
  `libnvidia-ml.so.1`. The card stays hidden without a reading.
- Groups use the kernel process name and owner. Linux may shorten names.
  End Process requests SIGTERM for one owned process after confirmation.
  Cancel is the default. The monitor opens a pidfd and rechecks the start
  time, name and ownership before signaling through that descriptor.
  There is no force quit, permission escalation or background service.

## Checks

From the repository root, run as an ordinary user.

```sh
cargo test --locked -j2 --manifest-path apps/Cargo.toml -p a5os-monitor
bash apps/monitor/tests/ui.sh
```

The unit tests use counters, temporary GPU files and a disposable sleep
process. The UI test uses Xvfb, a private D-Bus session, memory settings
and two named test processes. Inspect the light, dark, search, group,
confirmation, empty and narrow captures under `dist/monitor/`. Set
`MONITOR_HISTORY_SECONDS=31` to capture a full dark graph history.
Captures show real machine activity and process names. Review before sharing.
