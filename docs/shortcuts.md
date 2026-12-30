# A5OS shortcuts

Press **Super+K** to open **Settings → Shortcuts**. Expand a group, select a
shortcut and press a new combination. **Reset** restores the shipped default.
Changes are per account. Existing personal bindings can take precedence after
an upgrade.

A5OS follows the [Omarchy window bindings](https://github.com/basecamp/omarchy/blob/f4378f0de5b44d331ee943746a97872b718a6c18/default/hypr/bindings/tiling-v2.conf)
and [system shortcuts](https://github.com/basecamp/omarchy/blob/f4378f0de5b44d331ee943746a97872b718a6c18/default/hypr/bindings/utilities.conf)
where the actions correspond. **Super** is the Windows or Command key.

> [!IMPORTANT]
> Use **Super+Ctrl+L** to lock. **Super+L** changes the window layout.
> Press **Super+Ctrl+Escape** to restore shortcuts captured by a Wayland app.
> **Super+Shift+Escape** still cancels input capture.

## Move around

| Keys | Action |
| --- | --- |
| Super or Super+Space | Open the centered [Lumen Start menu](https://github.com/a5os-project/lumen/blob/main/README.md#start-menu) and type to search. The A5 symbol in the top bar opens the same menu. |
| F6 / Shift+F6 in Start | Move between search and the controls in All Apps or Pinned. |
| Ctrl+1 / Ctrl+2 / Ctrl+3 in Start | Choose All Apps, Windows or Files with the search field empty. |
| Ctrl+G · Alt+letter | Toggle the optional grid in All Apps or Pinned · Jump by initial in All Apps. |
| Menu or Shift+F10 on a result | Show actions such as New Window, Pin to Dock and Show in Files. |
| Super+1 through Super+5 | Switch to a workspace |
| Super+Shift+number | Move the active window to a workspace and follow it |
| Super+Shift+Alt+number | Send the window without leaving your current workspace |
| Super+Tab or Super+Shift+Tab | Cycle workspaces forward or backward |
| Super+Ctrl+Tab | Return to your last workspace |
| Super+Alt+↑ | Open the [live workspace overview](../tests/overview/README.md) |
| Super+Ctrl+↑ | Open GNOME's window picker |
| Alt+Tab or Alt+Shift+Tab | Cycle [windows on this workspace](../tests/switcher/README.md). Hold Alt and use arrows to navigate the grid or Page Up and Page Down to jump by a screenful |
| Super+arrow | Focus the neighboring window |
| Super+Shift+arrow | Swap tiles in that direction |

Five workspaces are available by default. If you add more in **Settings →
Workspaces**, keys 6 through 9 and 0 address workspaces 6 through 10.
The overview shows up to five at once. Drag a window to another workspace
or use Tab to select a window and Shift+arrow to move it. Escape cancels.

## Arrange windows

New windows open floating. Press **Super+J** with two windows open to
split the work area, or drag a title bar to an edge or corner to snap it.
Press **Escape** before releasing to cancel. The [tiling guide](../tests/tiling/README.md)
covers pointer placement, minimum sizes and multiple monitors.

| Keys | Action |
| --- | --- |
| Super+J | Split with the most recent neighbor or rotate their split |
| Super+T | Switch between tiled and floating |
| Super+L | Switch the layout between splits and columns |
| Super+P | Center a window at its floating size within the tile |
| Super+O | Toggle a floating, pinned window |
| Super+Shift+Backspace | Toggle gaps |
| Super+− or Super+= | Adjust width |
| Super+Shift+− or Super+Shift+= | Adjust height |
| Super+left drag or Super+right drag | Move or resize |
| Super+F | Toggle fullscreen |
| Super+Alt+F | Toggle maximized |
| Super+W or Alt+F4 | Ask the focused window to close |

Choose **Settings → Workspaces → Window Tiling** to change the gap size.
Resize uses the physical positions of minus and equals on a US keyboard.
Columns fit the available monitor area. Maximizing uses Mutter's work
area and respects the desktop panel.

## Open tools

| Keys | Action |
| --- | --- |
| Super+Enter | Open Terminal |
| F12 | Toggle the quick terminal |
| Super+Shift+F | Open Files |
| Super+Shift+B or Super+Shift+Enter | Open [Chromium](../README.md#software-and-flatpak), or your other browser while Chromium is not installed. Without any browser, offer to install it |
| Super+Shift+N | Open Editor |
| Super+Ctrl+T | Open [System Monitor](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md) |
| Calculator key | Open Calculator |
| Super+Ctrl+A, Super+Ctrl+B or Super+Ctrl+W | Open sound, Bluetooth or Wi-Fi settings |
| Super+Ctrl+Space | Open the [wallpaper picker](../artwork/previews/wallpaper.png). Use arrows to browse and hold Space for a full preview. Enter keeps, Shift+Enter applies the pair and Esc cancels. F10 opens options. |
| Super+Ctrl+H or Super+S | Open Control Center |
| Ctrl+F9 | Open clipboard history in Control Center |
| Super+M | Show floating notifications |
| Super+Escape | Open [Power](../tests/power/README.md) with Cancel focused |
| Print Screen | Open a5snap |
| Super+Mute | Switch audio outputs |
| Alt+Brightness or Alt+Volume | Adjust brightness by one percentage point or volume by two |
| Super+Shift+Space | Switch the keyboard input source |

## In System Monitor

| Keys | Action |
| --- | --- |
| Ctrl+F | Find a process by name or ID, or focus the current search |
| Ctrl+1 or Ctrl+2 | Switch to Processes or Performance |
| Enter | Inspect the selected process, including its threads, files and connections |
| Ctrl+M | Toggle Mini Monitor. Use its pin button to keep it above other windows. |
| Ctrl+I | Review memory use, throttling and sleep inhibitors in Resource Insights |
| Ctrl+P | Pause or resume the main graphs, process list and Mini Monitor |

See the [process inspector](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md#inspect-a-busy-thread)
for an example. The inspector continues sampling while the main view is paused.

## Differences on GNOME

A5OS uses **Super+Alt+↑** for the overview and **Super+S** for Control
Center. It keeps **Super+Shift+Space** for input languages. Hyprland
window groups, scratchpads and scrolling columns are unavailable here.
You can open Lumen with bare Super and use F12 for the quick terminal.
Alt+Volume uses GNOME’s two-point step. Shift+Brightness targets the
current monitor. GNOME handles accessibility keys, session authentication,
power-button policy and device-specific brightness behavior. The [overlay
guide](../tests/osd/README.md) covers the hardware keys. The bindings do
not install Omarchy, Hyprland, their helper programs or their web apps.
