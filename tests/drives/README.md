# Removable drives

Run `agent-job bash tests/drives/check.sh` from the repository root on Ubuntu
with GNOME Shell 51. The harness extracts Shell's two media components and
its injection manager into a temporary directory. GJS runs their handlers
with in-memory settings, a simulated volume monitor, recording mount
operations, a fake Harbor launcher and a private notification tray. It
doesn't start a desktop, enumerate real volumes or mount anything.

Keep both GNOME media components in the user session. Shell owns automatic
mounting, inhibitors and automatic unlock prompts. A5OS intercepts the
removable mount event before Shell scans content or dispatches autorun.
Disabling the extension restores both methods. Check these private hooks
when updating GNOME Shell.

For local removable storage, select **Mount** if GNOME left the volume
unmounted. **Open in Files** sends the mounted root to Harbor. **Eject**
uses the available GIO eject or shutdown operation. **Unmount** detaches
just this volume when another partition is mounted or ejection is
unavailable. The tests cover simulated errors, lock transitions, removal
and late callbacks. Real GVfs event ordering, encrypted media, hardware
ejection and the visible Shell banner need a separate disposable system.
