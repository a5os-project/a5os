# Live wallpaper

`backdrop@a5os` shows the A5 logo on a moving background. It adds one child to
each background actor of Shell, so the desktop, every display and the overview
stay in step. The lock screen keeps the picture.

```sh
bash tests/backdrop/picker.sh                # prepared Settings picker
bash tests/backdrop/check.sh                 # all displays
bash tests/backdrop/check.sh 2560x1440       # one display
bash tests/backdrop/check.sh --stills        # redraw the cards of the picker
```

The picker test runs the release build of Settings with the sign-in service’s
environment on a private X display. Pass the binary path as its first argument
for a different build. With speed set to zero, it checks that changing the
palette repaints both the center card and the full-screen background.
It then switches scenes at normal speed and compares frames of the center
and neighboring cards after the slide finishes.

The Shell check starts GNOME Shell with private buses, settings and virtual displays.
It draws every background, checks that each fills its display and that the motion
pauses for maximized and tiled windows, reduced motion and speed zero. Simulated
power services cover the battery and Power Saver. It also checks custom colors,
the overview and turning the wallpaper off. Review the captures under
`dist/backdrop/`.

## Add a background

1. Write `NAME.glsl` in [the shared folder](../../packages/a5os-desktop/usr/share/a5os/live/).
   [`common.glsl`](../../packages/a5os-desktop/usr/share/a5os/live/common.glsl) lists the inputs.
2. Add it to [`scenes.conf`](../../packages/a5os-desktop/usr/share/a5os/live/scenes.conf) with its
   colors and highest resolution, and to the `scene` choices of the
   [schema](../../packages/a5os-desktop/usr/share/glib-2.0/schemas/org.a5os.backdrop.gschema.xml) in the same order.
3. Run the check, then `--stills`. The picker in Settings finds the new files by
   itself. Its GTK test compiles every shader and compares the two lists.
4. Keep white readable in the middle and measure the cost at 3840 × 2160 on an
   integrated GPU, as in [the performance notes](../../docs/performance.md#live-wallpaper).
