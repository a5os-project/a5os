# A5OS lock screen

[lock@a5os](../../packages/a5os-desktop/usr/share/gnome-shell/extensions/lock@a5os/)
uses the same text-only [wordmark](../../packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg)
as sign-in. GNOME Shell 51 creates its unlock dialog before entering
`unlock-dialog` mode. The extension runs only in that mode. It adds one
non-interactive widget above the time. The wordmark follows the clock's
native fade and primary monitor. It scales with text size, has the accessible
name **A5OS** and gets a black backing in high contrast. On displays up to
720 logical pixels wide or high, a smaller wordmark and tighter margins
leave more room for the native notification list.
Shell still draws the user's blurred wallpaper, clock, hint, notifications,
accessibility controls, account switcher and authentication prompt. The
stylesheet hides the avatar and places the account name above the entry,
matching the sign-in screen.

The extension only inspects the native clock container. If Shell changes the
expected widget or style class, it skips the decoration. Disabling it removes
its own classes and widget. GNOME unloads its stylesheet. The extension has no
keyboard binding, service, verifier, or code that locks or unlocks a session.

## Integration

Include `lock@a5os` alongside Lumen in the Ubuntu default for
`org.gnome.shell enabled-extensions`. GNOME 51 drops the extensions from
Ubuntu's session JSON when it enters `unlock-dialog`. Preserve existing
per-user choices and leave GDM's extension list alone. Disabling this
extension keeps the stock lock screen.

## Desktop unlock with greetd

Run `agent-job bash tests/lock/preview.sh --desktop` to stage the reviewed
greetd session overlay and A5OS prompt. A fake verifier replaces the PAM
backend before the prompt is created. The test checks the wordmark, password
field, focus, typing and Escape at 1280 × 720 and 360 × 480. Compare the
captures in `dist/unlock/` with the [sign-in preview](../../display-manager/README.md).
The clock tests below cover the separate GNOME fallback session.

## Private Wayland check

On an Ubuntu Desktop 26.10 development machine with GNOME Shell 51 and the
[project dependencies](../../README.md), run the following from the checkout root.

```sh
agent-job bash tests/lock/preview.sh
```

The test stages the extension and schemas in a temporary directory, uses
keyfile settings, and points both D-Bus addresses at a private test bus.
The greeter fixture supplies only a display manager version. A headless
Shell observer creates the real `UnlockDialog` with a fictional account
and a fake verifier, then pushes and pops the Shell mode directly. It
does not call the screen lock service or submit a password. Private buses
lack logind and other system services, so their startup warnings are expected.

The test checks centering, row separation, the wordmark's accessible name,
the native hint, a full notification summary with private details hidden
and notification opt-out. It checks Return to open the prompt, keyboard
focus, Escape to return, disable and re-enable, cleanup on exit and a
second entry with high contrast and 125% text size.

Inspect `clock.png`, `summary.png`, `prompt.png`, `stock.png` and `contrast.png`
under `dist/lock/` for 1440×900, 640×720 and 800×480. The fixture selects only the
test observer and this extension. Check packaged defaults separately.
Real authentication, lock policy, suspend/resume and screen reader behavior
need a disposable full desktop session.

On the Ubuntu GNOME 51 test system, switching high contrast on during
the simulated lock raised `Argument file2 may not be null` in Shell's
`_loadDefaultStylesheet`. The same error occurred with the A5OS lock
extension absent. Enable high contrast before entering the fixture.
