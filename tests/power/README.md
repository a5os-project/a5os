# A5OS Power

On GNOME Shell 51, **Super+Escape** opens the power menu.
Use the arrow keys or Tab and Shift+Tab to move, Enter or Space to
choose, or click a button. Home and End focus the first and last available
actions in the menu. Escape dismisses the entire dialog at either step.
Cancel has initial focus each time. Lock, Restart and Shut Down send a
request immediately. Suspend and Log Out require a second choice with no
countdown.

The menu switches from a row to a list when the actions would exceed the
display width at the current text size. The confirmation repeats the selected
icon and names the action. If it becomes unavailable, focus returns to Cancel
and the message explains the change.

The extension reads GNOME Shell's `SystemActions` availability on opening and
tracks changes while the menu is visible. An unavailable action cannot be
selected. The dialog releases its grab before dispatching to GNOME, which
keeps control of inhibitors, authentication and any further session prompts.
Physical power keys retain the desktop's normal behavior.

## Session preference

A5OS sets `org.gnome.SessionManager logout-prompt` to `false` by default
in the A5OS session. GNOME 51 uses this setting for normal restart,
shutdown and logout requests, including logout from other apps. Lumen and
the A5OS power menu still confirm Log Out themselves. An explicit personal
setting takes precedence. GNOME can still ask about blocking apps and
require authorization. No action uses force.

Skipping the routine dialog also skips options and notices that GNOME
would show there, such as pending offline updates and other logged-in
users. To bring back GNOME’s prompt for your account, run
`gsettings set org.gnome.SessionManager logout-prompt true`. To use the
desktop default again, run `gsettings reset org.gnome.SessionManager logout-prompt`.

Run `agent-job bash tests/power/prompts.sh` to check the GNOME 51 decision
with default settings, a blocking app and a saved preference. The test
starts a disposable session manager inside Bubblewrap with private namespaces,
a temporary home, a private bus and a recording dialog. It requires the
null power backend and has no access to the host’s system bus. It stops at
the decision to show the dialog or proceed to the next session phase.

## Shell integration

Register `power@a5os` in the A5OS session. Set the A5OS default
for `org.gnome.mutter.wayland.keybindings restore-shortcuts` to
**Super+Ctrl+Escape** to free **Super+Escape**. **Super+Shift+Escape**
continues to cancel input capture. An existing user binding can take
precedence. Users can change `org.a5os.power a5os-open-power-menu` or set
it to an empty array to clear the shortcut. Disabling the extension removes
its binding and dismisses any open dialog without committing a choice.

## Isolated Wayland test

Run from the repository root with GNOME Shell 51 and the A5OS session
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
bounds, the power dialog API and the stock menu after disable.
Mutter receives keyboard and pointer input through its private RemoteDesktop
interface. Screenshots are saved under `dist/power/` on each successful run.

The tests cover cancellation, confirmation, changing availability, disabling
and restoring the extension, and clearing the shortcut. Real
lock transitions, hardware power keys, suspend, authentication, inhibitors
and ending a login session need separate testing on a disposable system.
