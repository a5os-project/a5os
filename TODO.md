# A5OS desktop to-do

Track the [desktop shell](README.md#a5os-shell) and [native applications](apps/).
Keep the existing session available while each replacement is tested.

## Desktop shell

- [x] **Top bar** — Interactive workspace strip, centered clock, adaptive background and status indicators on the primary display.
- [ ] **Physical display checks** — Exercise docking, fractional scale, high contrast and screen readers with real hardware.
- [x] **Control Center** — Retain GNOME device controls and add app volume, media transport, privacy switches and Settings links.
- [x] **Notifications** — Show grouped notifications, actions, dismissal, Do Not Disturb and the local calendar. Leave delivery and lock-screen policy with Shell.
- [ ] **Workspace overview** — Show a live window picker across five workspaces. Preserve Super for Lumen and Super+1 through Super+5 for switching.
- [ ] **Window tiling** — Support keyboard and pointer placement, resizing and moving windows between monitors. Retire the existing tiling extension after testing.
- [x] **Clipboard** — Let users explicitly save, find and clear text in Lumen. Skip marked private data and keep snippets in memory. Leave automatic collection off.
- [ ] **Lock screen** — Integrate authentication with lock, unlock, suspend, keyring and recovery. Resolve the [GNOME 51 screen-lock blocker](display-manager/README.md#desktop-vm-results) before changing the default display manager.
- [ ] **Desktop icons** — Decide between Harbor-managed icons and a clean desktop. Preserve access to files in the Desktop folder either way.
- [ ] **Volume and brightness** — Give hardware keys and software controls the same accessible on-screen indicators. Avoid duplicate overlays.
- [ ] **Power menu** — Provide a keyboard-accessible shutdown and restart dialog with cancellation and support for applications that inhibit shutdown.

## Lumen commands

Follow [Lumen’s interaction model](lumen/README.md#quick-actions). Keep the selected result stable as background searches finish.

- [x] Calculate expressions such as `42 * 19` locally and let users copy the result.
- [x] Find files with `/invoice` and open them with their default app. Offer **Show in Files**.
- [x] Verify and document `@chromium` across workspaces using the existing window search.
- [x] Open the appropriate Settings panel from queries such as `bluetooth`.
- [x] Check for updates with `update`. Keep installation a separate action.
- [x] Open an explicit confirmation for `restart` and other power actions.
- [x] Run commands such as `>docker ps` in the terminal only after deliberate submission. Never execute while typing.

## Native Settings

- [x] Add per-account desktop controls, shortcut editing, pairing, extended displays, saved networks, print queues, color profiles, user preferences and regional formats.
- [ ] Edit mirrored layouts and validate mixed-scale monitor hotplug and rollback on physical displays.
- [ ] Create VPN profiles, provision printers and calibrate displays.
- [ ] Create and delete users safely, and install additional language packs.

## Before enabling each replacement

- [ ] Exercise keyboard navigation, screen readers, light and dark themes, multiple monitors and fractional scaling.
- [ ] Measure startup, input latency, idle CPU and memory in release builds.
- [ ] Test an upgrade, a new account and rollback in an isolated GNOME session or disposable VM.
