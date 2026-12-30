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
| Super+Shift+arrow | Move a floating window 64 logical pixels or swap neighboring tiles |
| Super+Ctrl+Shift+arrow | Move the focused window to the adjacent monitor |

Five workspaces are available by default. If you add more in **Settings →
Workspaces**, keys 6 through 9 and 0 address workspaces 6 through 10.
The overview shows up to five at once. Drag a window to another workspace
or use Tab to select a window and Shift+arrow to move it. Escape cancels.

## Arrange windows

New windows open floating by default. Press **Super+J** with two windows open to
split the work area, or drag a title bar to an edge or corner to snap it.
Drop a tile on the center of another to swap them. Drag the gap between
tiles to resize both. Press **Escape** before releasing to cancel.
The [tiling guide](../tests/tiling/README.md)
covers pointer placement, minimum sizes and multiple monitors.

Hold **Super+Shift+arrow** to keep moving a floating window up to the edge
of its display. **Super+U** undoes the entire held move.
With one tile, the same movement shortcut places it in the chosen
half of the work area. Use **Super+Ctrl+Shift+arrow** to cross displays.
A tile joins the destination layout if it fits. Otherwise it floats.
**Super+Ctrl+↑** opens the window picker.

| Keys | Action |
| --- | --- |
| Super+J | Split with the most recent neighbor or rotate their split |
| Super+T | Switch between tiled and floating |
| Super+L | Switch the layout between splits and columns |
| Super+Shift+L | Cycle through all layouts, including master and stack, centered master, three columns, monocle and scrolling columns |
| Super+U | Undo a move, swap, resize or layout change on the current workspace |
| Super+Z | Zoom the focused tile or restore its split |
| Super+Shift+S | Assign the focused window to this workspace’s scratchpad and hide it, then show or hide it |
| Super+Ctrl+S | Release this workspace’s scratchpad window |
| Super+R | Resize with arrow keys. Press Enter to keep the size or Escape to cancel |
| Super+P | Center a window at its floating size within the tile |
| Super+O | Toggle a floating, pinned window |
| Super+Shift+Backspace | Toggle gaps |
| Super+− or Super+= | Adjust width |
| Super+Shift+− or Super+Shift+= | Adjust height |
| Super+left drag or Super+right drag | Move or resize |
| Super+F | Toggle fullscreen |
| Super+Alt+F | Toggle maximized |
| Super+W or Alt+F4 | Ask the focused window to close |

Choose **Settings → Workspaces → Window Tiling** to set gaps, preview a
layout, turn on automatic tiling by workspace or choose apps to keep
floating. The **Focus Border** controls are below it. Use **Super+K** to
change the shortcuts. **Super+Shift+L** skips layouts that would make a
window smaller than its minimum size.

In resize mode, Left and Right adjust width and Up and Down adjust height
in 25-pixel steps. Hold Shift for 5-pixel steps. The separate 100-pixel
shortcuts use the physical positions of minus and equals on a US keyboard.

While zoomed, press **Super+arrow** to zoom the neighboring tile. Opening
a dialog keeps its parent zoomed. Focusing a different app restores the
previous tile. Zoom leaves the panel visible.

Each workspace has one scratchpad slot. **Super+Shift+S** brings its window
to the front if another window has focus. Release the slot before choosing
a different window. Pinned windows stay out of the scratchpad.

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
| A shortcut you choose in Start → Apps → Install Web App | Return to the [web app](https://github.com/a5os-project/lumen/blob/main/README.md#web-apps) or open it |
| Super+Ctrl+A, Super+Ctrl+B or Super+Ctrl+W | Open sound, Bluetooth or Wi-Fi settings |
| Super+Ctrl+Space | Open the [wallpaper picker](../artwork/previews/wallpaper.png). Use arrows to browse and hold Space for a full preview. Enter keeps, Shift+Enter applies the pair and Esc cancels. F10 opens options. |
| Super+Ctrl+H or Super+S | Open Control Center |
| Ctrl+F9 | Open clipboard history in Control Center |
| Super+M | Show floating notifications |
| Super+Escape | Open [Power](../tests/power/README.md) with Cancel focused |
| S in Power | Open [Screensavers](../artwork/previews/screensavers.png). Choose with ← and →, press Enter to start, then move the pointer or press a key to dismiss. |
| Print Screen | Open a5snap |
| Super+Mute | Switch audio outputs |
| Alt+Brightness or Alt+Volume | Adjust brightness by one percentage point or volume by two |
| Super+Shift+Space | Switch to the next keyboard layout or input method. Add them in **Settings → Keyboard**. |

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
window groups are unavailable here.
You can open Lumen with bare Super and use F12 for the quick terminal.
Alt+Volume uses GNOME’s two-point step. Shift+Brightness targets the
current monitor. GNOME handles accessibility keys, session authentication,
power-button policy and device-specific brightness behavior. The [overlay
guide](../tests/osd/README.md) covers the hardware keys. The bindings do
not install Omarchy, Hyprland, their helper programs or their web apps.
