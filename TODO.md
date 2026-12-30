# A5OS desktop to-do

Track the [desktop shell](README.md#a5os-shell) and [native applications](https://github.com/a5os-project/a5os-apps).
Keep the existing session available while each replacement is tested.

## Installation and updates

- [x] **Flatpak desktop** — Offer stable Chromium from Flathub in Welcome and behind links. Include GNOME Software with Flatpak support and GNOME Firmware. Keep APT for the OS and native apps.
- [x] **[Offline installer](installer/README.md)** — Use the Rust engine and verify the provenance of both filesystems. Test the [diskless preview](installer/README.md#diskless-uefi-preview), cancellation, damaged media, two disks and Secure Boot through GRUB with a small test image.
- [ ] **Existing accounts** — Migrate a populated multi-user desktop. Check browser profiles, exported backups, personal handlers, launchers, updates and restart behavior.
- [x] **[Disk encryption](installer/README.md#disk-encryption)** — Offer LUKS2 in the installer with a separate boot partition. Type passphrases on the chosen keyboard.
- [ ] **Complete ISO** — Record the authenticated Debian base, package versions and ISO digest. Install offline with and without Chinese input. Detach the medium, boot the installed desktop and check sign-in, Welcome, networking, Software, the Chromium installation and FileChooser access.
- [ ] **Installation time** — [Measure deployment](installer/README.md#time-a-desktop-candidate) of a complete desktop image with immediate and paced input. Verify the 10-second goal from F10 to unmount.
- [ ] **Physical boot** — Verify Secure Boot, storage selection, graphics drivers, firmware discovery and recovery on test hardware.
- [ ] **Distribution** — Review licenses, branding and source obligations. Document maintainers and publish a trusted [APT archive](docs/updates.md) before advertising a hosted channel.

## Desktop shell

- [x] **Top bar** — Interactive workspace strip, centered clock, adaptive background and status indicators on the primary display.
- [ ] **Physical display checks** — Exercise docking, fractional scale, high contrast and screen readers with real hardware.
- [x] **Control Center** — Retain GNOME device controls and add app volume, media transport, privacy switches and Settings links.
- [x] **Notifications** — Show grouped notifications, actions, dismissal, Do Not Disturb and the local calendar. Leave delivery and lock-screen policy with Shell.
- [x] **[Workspace overview](tests/overview/README.md)** — Drag windows across five workspaces or move them with the keyboard.
- [x] **[Window tiling](tests/tiling/README.md)** — Support snapping, splits, columns, keyboard resizing and adjustable gaps.
- [x] **[Window switcher](tests/switcher/README.md)** — Show live previews on the current workspace and switch with Alt+Tab.
- [x] **Clipboard** — Let users explicitly save, find and clear text in Lumen. Skip marked private data and keep snippets in memory. Leave automatic collection off.
- [x] **[Lock screen](tests/lock/README.md)** — Use the A5OS wordmark and keep GNOME’s clock, notification privacy and unlock dialog.
- [x] **Display manager and authentication** — Package the [Rust sign-in screen and GNOME unlock adapter](display-manager/README.md) with greetd. Conversion removes GDM after the first A5OS sign-in.
- [ ] **Sign-in validation** — Repeat [desktop trials](display-manager/TESTING.md) on the combined build, including keyring access and recovery.
- [x] **Clean desktop** — Remove Nautilus and Desktop Icons. Use Harbor portal dialogs and keep existing Desktop files accessible in [Files](https://github.com/a5os-project/harbor/blob/main/README.md).
- [x] **Native utilities** — Ship [Calculator](https://github.com/a5os-project/a5os-apps/blob/main/calculator/README.md) and [Disks](https://github.com/a5os-project/a5os-apps/blob/main/disks/README.md) with the other A5OS apps.
- [x] **[System overlays](tests/osd/README.md)** — Show volume, microphone and brightness levels on the existing indicators.
- [x] **[Power menu](tests/power/README.md)** — Open with Super+Escape, focus Cancel and send actions through GNOME.
- [ ] **Power and resume** — Verify real inhibitors, suspend, resume and unlock in a disposable full desktop session.

## Desktop integration

- [x] **[System Monitor](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md)** — Inspect grouped processes and threads, sort resource columns, pin Mini Monitor and review Resource Insights.
- [x] **File dialogs** — Use Harbor for portal-based Open, Save and Attach requests.
- [x] **Desktop menu** — Open wallpaper, display settings, Terminal or Settings from the background.
- [x] **Permission and error dialogs** — Style native authorization, unresponsive-window and user crash dialogs.
- [x] **Device controls** — Add native Wi-Fi and Bluetooth flows and removable drive notifications.
- [x] **Updates** — Review and confirm PackageKit updates in Settings.
- [ ] **Hardware validation** — Exercise pairing, personal and enterprise Wi-Fi, encrypted media and busy ejection on real devices.
- [ ] **Upgrade validation** — Exercise real PackageKit authorization, a signed upgrade, reboot and recovery on a disposable installed system.

## Lumen commands

Follow [Lumen’s interaction model](https://github.com/a5os-project/lumen/blob/main/README.md#quick-actions). Keep the selected result stable as background searches finish.

- [x] Browse dock pins, All Apps, configured folders and optional history from Start.
- [x] Offer result actions by keyboard, right-click and long press, including Pin and Unpin.
- [x] Share Settings destinations, continue a search in Files, and keep snippets behind `clip:`.
- [x] Calculate expressions such as `42 * 19` locally and let users copy the result.
- [x] Find files with `/invoice` and open them with their default app. Offer **Show in Files**.
- [x] Verify and document `@chromium` across workspaces using the existing window search.
- [x] Open the appropriate Settings panel from queries such as `bluetooth`.
- [x] Open Settings with `updates` or browse update sources with `update`. Keep installation a separate action.
- [x] Send Restart and Shut Down directly to GNOME. Keep logout review and GNOME’s checks for blocking apps.
- [x] Run commands such as `>docker ps` in the terminal only after deliberate submission. Never execute while typing.

## Native Settings

- [x] Add per-account desktop controls, shortcut editing, pairing, extended displays, saved networks, print queues, color profiles, user preferences and regional formats.
- [x] Add, order, try and remove keyboard layouts and input methods. Keep the system keyboard for sign-in and disk unlock.
- [ ] Offer a layout for sign-in, disk unlock and text consoles too. Test the passphrase on it before replacing the initramfs.
- [ ] Edit mirrored layouts and validate mixed-scale monitor hotplug and rollback on physical displays.
- [ ] Create VPN profiles, provision printers and calibrate displays.
- [ ] Create and delete users safely, and install additional language packs.

## Before enabling each replacement

- [ ] Exercise keyboard navigation, screen readers, light and dark themes, multiple monitors and fractional scaling.
- [ ] Measure startup, input latency, idle CPU and memory in release builds.
- [ ] Test an upgrade, a new account and rollback in an isolated GNOME session or disposable VM.
