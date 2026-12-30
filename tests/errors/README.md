# Application errors

GNOME Shell 51 creates one CloseDialog on the unresponsive window. The
Errors component of system@a5os decorates that dialog, labels it for
assistive technology and leaves the translated text, focus, shortcuts,
responses and liveness checks with GNOME. Disabling the extension removes
the decoration even while a prompt is visible.

systemd-coredump saves the memory image of a crashed program and writes one
journal entry. Its files and entries are readable by the user who ran the
program. `a5os-crash.path` watches the directory and starts
[crash-dialog.py](../../packages/a5os-desktop/usr/share/a5os/crash-dialog.py)
in the session. It opens a window only when a visible desktop app is gone:

- Helper processes stay quiet while the app still runs.
- Command-line programs and hidden launchers stay quiet.
- Repeated crashes of an app share one window.

The window explains the cause, opens the app again and shows the details.
Nothing is sent. The helper never requests the environment, command line or
open files that systemd also records. It does not take keyboard focus from
another window. The app starts in its own scope, so it outlives the helper.

Memory images use at most 1 GiB. systemd removes them after two weeks. To turn
the window off, run `systemctl --user mask a5os-crash.path`. `coredumpctl`
keeps working.

## Private session

```sh
tests/debian/run --root --sandbox --volume "$PWD/dist:/out" bash tests/errors/check.sh /out/errors
```

The test uses temporary homes, settings, private D-Bus and headless Wayland
at 1280 × 720 and 360 × 640. An observer requests a real GNOME close dialog
for a fixture window and records the responses to Escape and Enter. The
crash window runs with fixture entries through details, light and dark
styles, Escape, Enter and **Open Again**. `tests/crash.py` checks which
crashes are reported.

Use a disposable Debian guest to check an actual hang or crash, the path unit
and screen reader speech. The container cannot receive real core dumps.
