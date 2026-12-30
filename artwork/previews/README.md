# A5OS Horizon in pictures

[Installation guide](../../README.md#install-a5os) · [Keyboard shortcuts](../../docs/shortcuts.md) · [How to refresh the images](../../docs/development.md#refresh-screenshots)

Select an image to see the full capture. These examples use isolated sessions,
fictional accounts and sample documents. Device readings vary by machine.

## Desktop

| [Day](light.png) | [Dusk](dark.png) |
| --- | --- |
| [![Day wallpaper and left dock](light.png)](light.png) | [![Dusk wallpaper and left dock](dark.png)](dark.png) |
| [Control Center](control-center.png) | [Notifications](notifications.png) |
| [![Sound, playback and Keep Awake](control-center.png)](control-center.png) | [![Floating cards below the clock](notifications.png)](notifications.png) |
| [Workspace overview](overview.png) | [Window switcher](switcher.png) |
| [![Five workspaces with a selected window](overview.png)](overview.png) | [![Alt+Tab on the active workspace](switcher.png)](switcher.png) |

Right-click the clock to open [Calendar](calendar.png) in its own window.

Tap **Super** to open [Lumen](lumen-start.png), [search for files](lumen-files.png) or drag apps to the
[dock](dock.png). Right-click the background for the [desktop menu](desktop-menu.png).
Press **Super+Ctrl+Space** for the [wallpaper picker](wallpaper.png).
Change [desktop controls](desktop-controls.png) in Settings.

## Software and updates

Search for **Chromium** in Software. Expand the source selector to check
the app's origin. The [update guide](../../docs/updates.md#choose-the-right-updater)
explains where to update apps, system packages and firmware.

| [Search results](software-search.png) | [Flathub source](software.png) |
| --- | --- |
| [![Software showing Chromium Web Browser as installed](software-search.png)](software-search.png) | [![The source menu identifies Flathub and the Flatpak format](software.png)](software.png) |

## Apps and files

| [Files](https://github.com/a5os-project/harbor/blob/main/README.md) | [Preview](https://github.com/a5os-project/a5os-apps/blob/main/preview/README.md) |
| --- | --- |
| [![Files with the preview pane open](https://github.com/a5os-project/harbor/blob/main/docs/preview.png)](https://github.com/a5os-project/harbor/blob/main/docs/preview.png) | [![A PDF open in Preview](preview.png)](preview.png) |
| [Open](chooser.png) | [Save](save.png) |
| [![Open a file in light mode](chooser.png)](chooser.png) | [![Save a file in dark mode](save.png)](save.png) |
| [Editor](https://github.com/a5os-project/a5os-apps/blob/main/editor/README.md) | [Player](https://github.com/a5os-project/a5os-apps/blob/main/player/README.md) |
| [![Editing Markdown](editor.png)](editor.png) | [![Video timeline with a seek preview](player.png)](player.png) |

- **Work with files** · [Grid](https://github.com/a5os-project/harbor/blob/main/docs/grid.png) · [Thumbnails](https://github.com/a5os-project/harbor/blob/main/docs/thumbnails.png) · [File types](https://github.com/a5os-project/harbor/blob/main/docs/file-types.png) · [Properties](https://github.com/a5os-project/harbor/blob/main/docs/properties.png)
- **Use the editor** · [Window](windows.png) · [Actions](actions.png) · [Context menu](context.png) · [Save confirmation](confirm.png)
- **Manage the desktop** · [Settings](settings.png) · [Disks](disks.png) · [Calculator](calculator.png) · [a5snap](screen-capture.png) · [Flow](flow.png)
- **Respond to prompts** · [Permission](permission.png) · [Authorization](authorization.png) · [Unresponsive app](unresponsive.png) · [Error](error.png)

## System Monitor and terminal

Open [System Monitor](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md) with **Super+Ctrl+T**.
The thread view follows a disposable worker process. These captures illustrate
the interface and are independent of the [performance measurements](../../docs/performance.md).

| [Logical processors](monitor.png) | [Thread history](monitor-threads.png) |
| --- | --- |
| [![One minute of activity across 28 logical processors](monitor.png)](monitor.png) | [![A render worker selected in the Threads tab](monitor-threads.png)](monitor-threads.png) |
| [Mini Monitor](monitor-mini.png) | [Fastfetch in Ghostty](fastfetch.png) |
| [![Compact CPU, memory, GPU and network readings](monitor-mini.png)](monitor-mini.png) | [![Horizon system summary and resource bars](fastfetch.png)](fastfetch.png) |

## First login and power

After [sign-in](sign-in.png), Welcome saves your progress between sessions.
The Accounts page shows additional sign-in shortcuts when those apps are installed.

| [Welcome](welcome.png) | [Appearance](appearance.png) |
| --- | --- |
| [![Welcome with Get started and Skip setup](welcome.png)](welcome.png) | [![Choose light or dark mode and dock position](appearance.png)](appearance.png) |
| [Hardware](hardware.png) | [Accounts](accounts.png) |
| [![Display, network, driver, firmware and update tools](hardware.png)](hardware.png) | [![The offer to install Chromium, Online Accounts, My account and GitHub CLI](accounts.png)](accounts.png) |

[Finish setup](finish.png) · [Volume overlay](osd.png) · [Power menu](power.png) · [Screensavers](screensavers.png) · [Lock screen](lock.png) · [Desktop unlock](desktop-unlock.png)

The [boot splash](boot.png) and [disk unlock prompt](unlock.png) show Plymouth
rendering in QEMU. The unlock prompt uses a simulated request. The desktop
unlock example uses a test verifier.

## Installer preview

These four screens come from the [diskless UEFI preview](../../installer/README.md#diskless-uefi-preview)
running in QEMU. The disk and account are fictional. **F10** on Review
finishes the preview. On installation media the same key erases the selected
disk and installs A5OS, with disk encryption if you turned it on.

| [1 · Disk](installer-disk.png) | [2 · Region](installer.png) |
| --- | --- |
| [![A fictional 512 GiB Preview SSD](installer-disk.png)](installer-disk.png) | [![US English, US keyboard and UTC selected](installer.png)](installer.png) |
| [3 · Account](installer-account.png) | [4 · Review](installer-review.png) |
| [![Example login and display name with empty password fields](installer-account.png)](installer-account.png) | [![Reviewing the fictional disk and account before pressing F10](installer-review.png)](installer-review.png) |
