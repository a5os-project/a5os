# A5OS Power

On GNOME Shell 51, **Super+Escape** opens the same power menu as Control
Center. Use the arrow keys or Tab and Shift+Tab to move, Enter or Space to
choose, or click a button. Home and End focus the first and last available
actions in the menu. Escape dismisses the entire dialog at either step.
Cancel has initial focus each time. Lock acts immediately. Suspend, Log Out,
Restart and Shut Down each require a second choice with no countdown.

The menu switches from a row to a list when the actions would exceed the
display width at the current text size. The confirmation repeats the selected
icon and names the action. If it becomes unavailable, focus returns to Cancel
and the message explains the change.

The extension reads GNOME Shell's `SystemActions` availability on opening and
tracks changes while the menu is visible. An unavailable action cannot be
selected. The dialog releases its grab before dispatching to GNOME, which
keeps control of inhibitors, authentication and any further session prompts.
Physical power keys retain the desktop's normal behavior.

## Shell integration

Register `power@a5os` in the Ubuntu user session. Set the Ubuntu default
for `org.gnome.mutter.wayland.keybindings restore-shortcuts` to
**Super+Ctrl+Escape** to free **Super+Escape**. **Super+Shift+Escape**
continues to cancel input capture. An existing user binding can take
precedence. Users can change `org.a5os.power a5os-open-power-menu` or set
it to an empty array to open the menu only through Control Center.

Close Quick Settings and call
`Main.extensionManager.lookup('power@a5os')?.stateObj?.open?.()`.
A true return means the dialog opened or was already open. Keep GNOME's
original power menu available when the extension is missing or returns
false. Disabling the extension removes its binding and dismisses any open
dialog without committing a choice.

## Isolated Wayland test

Run from the repository root with GNOME Shell 51 and the Ubuntu session
theme installed.

```sh
agent-job bash tests/power/session.sh
A5OS_POWER_SIZE=800x600 agent-job bash tests/power/session.sh
A5OS_POWER_SIZE=480x360 agent-job bash tests/power/session.sh
```

The harness stages the source in a temporary home, compiles its schema,
sets the rescue shortcut in a temporary keyfile and runs headless Mutter
with separate private system and session buses. Only the staged copy imports
the recording actions, which check that the modal grab has been released
before recording a request. A test observer checks focus, dialog and button
bounds, the Control Center entry point and the stock menu after disable.
Mutter receives keyboard and pointer input through its private RemoteDesktop
interface. Screenshots are saved under `dist/power/` on each successful run.

The tests cover cancellation, confirmation, changing availability, disabling
and restoring the extension, and clearing the shortcut. They exercise the
Shell API used by Control Center independently of its button wiring. Real
lock transitions, hardware power keys, suspend, authentication, inhibitors
and ending a login session need separate testing on a disposable system.
