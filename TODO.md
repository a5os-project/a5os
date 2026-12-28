# A5OS desktop to-do

Track the [desktop shell](README.md#a5os-shell) and [native applications](apps/).
Keep the existing session available while each replacement is tested.

## Desktop shell

- [x] **Top bar** — Interactive workspace strip, centered clock, adaptive background and status indicators on the primary display.
- [ ] **Physical display checks** — Exercise docking, fractional scale, high contrast and screen readers with real hardware.
- [x] **Control Center** — Retain GNOME device controls and add app volume, media transport, privacy switches and Settings links.
- [x] **Notifications** — Show grouped notifications, actions, dismissal, Do Not Disturb and the local calendar. Leave delivery and lock-screen policy with Shell.
- [x] **[Workspace overview](tests/overview/README.md)** — Drag windows across five workspaces or move them with the keyboard.
- [x] **[Window tiling](tests/tiling/README.md)** — Replace Ubuntu Tiling Assistant with snapping, splits, columns, keyboard resizing and adjustable gaps.
- [x] **[Window switcher](tests/switcher/README.md)** — Show live previews on the current workspace and switch with Alt+Tab.
- [x] **Clipboard** — Let users explicitly save, find and clear text in Lumen. Skip marked private data and keep snippets in memory. Leave automatic collection off.
- [x] **[Lock screen](tests/lock/README.md)** — Use the A5OS wordmark and keep GNOME’s clock, notification privacy and unlock dialog.
- [x] **Display manager and authentication** — Package the [Rust sign-in screen and GNOME unlock adapter](display-manager/README.md) with greetd and keep GDM available for recovery on existing systems.
- [ ] **Sign-in validation** — Repeat [desktop trials](display-manager/TESTING.md) on the combined build, including keyring access and recovery.
- [x] **Clean desktop** — Remove Nautilus and Desktop Icons. Use Harbor portal dialogs and keep existing Desktop files accessible in [Files](harbor/README.md).
- [x] **Native utilities** — Ship [Calculator](apps/calculator/README.md) and [Disks](apps/disks/README.md) with the other A5OS apps.
- [x] **[System overlays](tests/osd/README.md)** — Show volume, microphone and brightness levels on the existing indicators.
- [x] **[Power menu](tests/power/README.md)** — Open from Control Center or Super+Escape, focus Cancel and delegate confirmed actions to GNOME.
- [ ] **Power and resume** — Verify real inhibitors, suspend, resume and unlock in a disposable full desktop session.

## Desktop integration

- [x] **System Monitor** — Open with Super+Ctrl+T. Inspect logical processors, individual threads, app history, users, startup apps and services.
- [x] **File dialogs** — Use Harbor for portal-based Open, Save and Attach requests.
- [x] **Desktop menu** — Open wallpaper, display settings, Terminal or Settings from the background.
- [x] **Permission and error dialogs** — Style native authorization, unresponsive-window and user crash dialogs.
- [x] **Device controls** — Add native Wi-Fi and Bluetooth flows and removable drive notifications.
- [x] **Updates** — Review and confirm PackageKit updates in Settings.
- [ ] **Hardware validation** — Exercise pairing, personal and enterprise Wi-Fi, encrypted media and busy ejection on real devices.
- [ ] **Upgrade validation** — Exercise real PackageKit authorization, a signed upgrade, reboot and recovery on a disposable installed system.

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
