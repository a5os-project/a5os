# A5OS system overlays

[System Overlays](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/osd@a5os/)
adds a percentage or **Muted** to GNOME 51's existing volume, microphone,
display and keyboard backlight indicators. Each monitor reuses one
reading. The native bar and percentage change together, including during
repeated key presses and reversals. Mute hides the saved level, while a
zero brightness setting still shows **0%**. The device label can expand on
wide displays. Long names keep both ends visible and the accessible reading
includes the full device name. High contrast uses Shell's own palette.

GNOME 51 routes hardware and software OSD requests through
`OsdWindowManager._showOsdWindow`. While an indicator is decorated, its
`setLevel` updates the bar directly to avoid restarting a 100 ms transition
on each key press. Shell keeps its amplified range, monitor selection,
fade settings and timeout. A new reading during fade-out cancels the pending
hide. Check these hooks, `_hideTimeoutId`, `_hbox`, `_label` and `_level` when
updating Shell versions. Unrelated indicators and live disable restore the
native methods and layout. There is no separate device listener or service.

## Keys

| Input | Behavior |
| --- | --- |
| Volume, Mute, Mic Mute | GNOME Settings Daemon controls the device and sends the OSD |
| Alt + Volume Up or Down | GNOME's precise volume action, two percentage points |
| Brightness Up or Down | GNOME's normal display step, typically five percentage points |
| Alt + Brightness Up or Down | One percentage point on GNOME's shared brightness scale, subject to hardware resolution |
| Shift + Brightness Up or Down | GNOME's current-monitor adjustment |
| Super + Mute | Cycle available audio sinks through Shell's shared mixer, keeping their volume and mute settings |

The A5OS Ubuntu media-key defaults assign Alt + Volume to the native precise
action. Shift + Volume also remains precise. Alt + Ctrl + Volume keeps quiet
adjustment. The [Omarchy bindings](https://github.com/basecamp/omarchy/blob/f4378f0de5b44d331ee943746a97872b718a6c18/default/hypr/bindings/media.conf)
use one percentage point for precise volume and the brightness endpoints for
Shift + Brightness. A5OS preserves GNOME's device routing and per-monitor
shortcut. Keyboard lighting, touchpad and playback keys stay with GNOME.

The extension registers only Alt + Brightness and Super + Mute in normal
desktop mode. To release a shortcut, set its [org.a5os.osd key](../../packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.osd.gschema.xml)
to `[]`. Disable `osd@a5os` to restore Shell's standard appearance and release
all three shortcuts. The independent Ubuntu media-key defaults still apply.

## Isolated verification

From the repository root on Ubuntu Desktop 26.10, run

```sh
agent-job bash tests/osd/check.sh dist/osd
```

Omit the last argument to discard the PNGs. The script starts GNOME Shell
on 1280 × 720 and 360 × 640 virtual displays with the Ubuntu theme, a temporary
home and settings, private D-Bus and an unavailable audio socket. The test
observer sends simulated levels through the Shell manager. It replaces the
extension's brightness and mixer targets with fixtures before generating
virtual keys. It checks repeated Alt + Brightness, numeric and bar agreement
through the full 0–100% range, reversals, mute with and without a saved level,
amplification, long device names, accessible names, unavailable outputs,
light, dark, large text, reduced motion and high contrast. It also checks
fade interruption, timeout, unrelated OSDs and live disable and re-enable.

Timing runs from a simulated Shell request to the first visible stage paint
under software rendering. It excludes device handling, scanout and panel
latency. Verify real hardware steps, audio routing, GNOME Settings Daemon
shortcuts and multi-monitor backlights on a disposable target separately.
