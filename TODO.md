# A5OS desktop to-do

These are future desktop projects. The [Stage 6 apps](apps/) can ship independently.
Keep the existing session available while each replacement is tested.

## Desktop shell

- [ ] **Top bar** — Build an A5OS panel with the workspace indicator on the left, status items and a clock. Check every display and scale.
- [ ] **Quick settings** — Build a control center for networking, Bluetooth, sound, brightness and power. Open the corresponding Settings page for advanced options.
- [ ] **Notifications** — Add notification history, actions, dismissal and Do Not Disturb. Respect lock-screen privacy.
- [ ] **Workspace overview** — Show a live window picker across five workspaces. Preserve Super for Lumen and Super+1 through Super+5 for switching.
- [ ] **Window tiling** — Support keyboard and pointer placement, resizing and moving windows between monitors. Retire the existing tiling extension after testing.
- [ ] **Clipboard** — Add searchable, clearable history. Exclude sensitive selections, support pausing and keep history private to the session.
- [ ] **Lock screen** — Integrate authentication with lock, unlock, suspend, keyring and recovery. Resolve the [GNOME 51 screen-lock blocker](display-manager/README.md#desktop-vm-results) before changing the default display manager.
- [ ] **Desktop icons** — Decide between Harbor-managed icons and a clean desktop. Preserve access to files in the Desktop folder either way.
- [ ] **Volume and brightness** — Give hardware keys and software controls the same accessible on-screen indicators. Avoid duplicate overlays.
- [ ] **Power menu** — Provide a keyboard-accessible shutdown and restart dialog with cancellation and support for applications that inhibit shutdown.

## Lumen commands

Follow [Lumen’s interaction model](lumen/PLAN.md). Keep the selected result stable as background searches finish.

- [ ] Calculate expressions such as `42 * 19` locally and let users copy the result.
- [ ] Find files with `/invoice` and open them with their default app. Offer **Show in Files**.
- [ ] Verify and document `@chromium` across workspaces using the existing window search.
- [ ] Open the appropriate Settings panel from queries such as `bluetooth`.
- [ ] Check for updates with `update`. Keep installation a separate action.
- [ ] Open an explicit confirmation for `restart` and other power actions.
- [ ] Run commands such as `>docker ps` in the terminal only after deliberate submission. Never execute while typing.

## Before enabling each replacement

- [ ] Exercise keyboard navigation, screen readers, light and dark themes, multiple monitors and fractional scaling.
- [ ] Measure startup, input latency, idle CPU and memory in release builds.
- [ ] Test an upgrade, a new account and rollback in an isolated GNOME session or disposable VM.
