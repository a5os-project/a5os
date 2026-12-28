<h1 align="center">A5OS</h1>

<p align="center">
  <strong>A keyboard-first desktop built on Ubuntu 26.10</strong><br>
  GNOME 51 · Wayland · Release <strong>Horizon</strong>
</p>

<p align="center">
  <a href="#install-a5os">Install</a> ·
  <a href="#first-login">First login</a> ·
  <a href="#desktop-tour">Desktop tour</a> ·
  <a href="docs/shortcuts.md">Shortcuts</a> ·
  <a href="#everyday-apps">Apps</a> ·
  <a href="#screen-capture">Screen Capture</a> ·
  <a href="#agent-tools">Agent tools</a> ·
  <a href="#updates">Updates</a> ·
  <a href="#recovery">Recovery</a> ·
  <a href="docs/development.md">Development</a> ·
  <a href="AGENTS.md">Agent guide</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="artwork/previews/light.png">
  <img src="artwork/previews/dark.png" width="100%" alt="A5OS desktop with a mountain lake wallpaper, five workspaces and a compact dock on the left">
</picture>

<p align="center">
  <a href="artwork/previews/light.png">Day</a> ·
  <a href="artwork/previews/dark.png">Dusk</a> ·
  <a href="artwork/previews/boot.png">Boot splash</a> ·
  <a href="artwork/previews/unlock.png">Disk unlock</a> ·
  <a href="artwork/previews/sign-in.png">Sign-in</a> ·
  <a href="artwork/previews/desktop-unlock.png">Desktop unlock</a> ·
  <a href="artwork/previews/installer.png">Installer preview</a>
</p>

Press **Super** to launch an app, switch to your third workspace with **Super+3**, or choose **Show in Folder** to reveal a download in Files. A5OS brings those shortcuts, a native setup assistant and a matching desktop, login screen and boot splash to the Ubuntu GNOME session.

**Project status** · This is an experimental, source-built desktop for an installed Ubuntu system. Installable ISO builds are paused. You can [try the Rust installer](installer/README.md) with a fictional disk. Ubuntu supplies the kernel, firmware, drivers, system identity and security updates. A5OS ships its own desktop and applications as Debian packages.

## Install A5OS

> [!WARNING]
> **Start with a disposable Ubuntu Desktop 26.10 VM and take a snapshot.** Applying A5OS changes the system for all users. It replaces Ubuntu Dock, removes Nautilus and Desktop Icons, selects greetd for the next boot, changes boot defaults and sets Ghostty, Flathub Chromium and Flow as defaults. On supported NVIDIA systems it can install proprietary graphics drivers. **Confirming Snap removal uninstalls every Snap for every account.** Back up browser profiles, mail and other important data separately. Review the [migration](#moving-from-snap) and [package cleanup](#package-cleanup) before applying. Completed steps remain in place if a later step fails.

Use the standard **Ubuntu** session with GNOME 51, a network connection, sudo access and Ubuntu’s **main** and **universe** repositories enabled. For NVIDIA graphics, enable Ubuntu’s **restricted** component before refreshing package indexes. The transformation checks for Ubuntu 26.10 (`stonking`) and `ubuntu-session`. The current build requires **amd64** because the pinned Flow, Sculta and GNOME portal packages target this architecture.

### 1. What gets installed

Every A5OS installation includes the desktop and development tools. The [desktop package](packages/a5os-desktop/control.in) lists the full set of dependencies.

| Area | Included by default |
| --- | --- |
| Desktop | A5OS Welcome, Files, Lumen, Settings, Preview, Editor, Player, Calculator, Disks, Screen Capture, Flow, A5OS Dock, Ghostty, Chromium, Flatpak, GNOME Software, GNOME Firmware, Fastfetch, wallpapers, icons, fonts, login and boot artwork |
| Development | Git, Git LFS, GitHub CLI, Lazygit, C/C++ compilers, CMake, Clang, Python, Node.js, Go, Rust and Cargo |
| Containers and automation | Rootless Podman tooling, Buildah, Podman Compose, ShellCheck, [Sculta for headless 3D modeling](#sculta) and [agent tools](#agent-tools) |
| Data and media | SQLite, PostgreSQL and Redis clients, FFmpeg, ImageMagick, Poppler and Tesseract OCR |

### 2. Install build tools and get the source

Open Terminal as your regular desktop user. The build uses the checked-in Cargo lockfiles for Rust dependencies and downloads pinned Flow and Sculta releases from GitHub and the GNOME portal from Ubuntu. It checks each upstream package against its SHA-256 digest before unpacking it.

```sh
sudo apt-get update
sudo apt-get install git curl ca-certificates build-essential dpkg-dev desktop-file-utils \
  cargo rustc pkg-config libpam0g-dev libglib2.0-bin gtk-update-icon-cache libgtk-4-dev libadwaita-1-dev libegl-dev libgl-dev \
  python3-apt python3-gi ubuntu-drivers-common plymouth-theme-spinner gnupg gpgv

git clone https://github.com/andershfranzen/a5os.git
cd a5os
```

### 3. Build and review the plan

```sh
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
./a5os plan
```

Review the removal list, browser changes and APT simulation. Use `./a5os plan --defaults` to include the full desktop settings override. Allow extra disk space for the development tools. APT shows the download size and disk space required before you confirm installation. The plan reads the current package indexes and uses `ubuntu-drivers-common` to check graphics hardware. It leaves installed packages and user settings alone.

#### Moving from Snap

A5OS uses APT for the OS and its native apps. Open **Software** to install and update Flatpaks from Flathub. Use **Firmware** for device updates. **Settings → Updates** covers APT packages. You can also update system Flatpaks with `flatpak update --system`.

On a machine with Snap, review `snap list` and `sudo snap saved` before applying. Choose replacements for any apps you need. A5OS installs stable Chromium for the whole machine, checks its exported launcher and verifies HTTP, HTTPS, HTML and XHTML defaults for new accounts. It updates browser associations and matching dock pins for the user who launched the transformation.

The [migration helper](packages/a5os-desktop/usr/share/a5os/snap_migration.py) shows the installed snaps and affected Debian packages. Type **REMOVE SNAP** only if you want to proceed. It takes a snapshot of the installed snaps, checks it and all existing sets, and exports them to a private directory under `/var/backups/a5os-snap-*`. Allow space for both the snapshot and the exports. A failed backup stops removal. Snapshots can exclude files. Profiles and other app data do not transfer to Flatpak automatically.

After removal, A5OS blocks automatic reinstallation of `snapd` through an APT preference and moves Ubuntu’s bundled Snap extensions out of GNOME Shell’s search path. Ubuntu GNOME, audio and printing packages still require Snap client libraries. These supply no daemon or applications. Reboot to refresh the session and pick up Flatpak launchers.

#### Package cleanup

`./a5os plan` lists installed packages targeted for cleanup. `./a5os apply` purges those packages and their system configuration after setting up the desktop. Package removal affects every account. Review the list before applying it.

For the optional desktop apps and duplicate viewers below, A5OS uses APT’s automatic installation flag. It keeps manually installed apps and packages they require. Check `apt-mark showmanual` if you are unsure how Ubuntu recorded an app. To keep an automatic app, mark it manual before applying, for example with `sudo apt-mark manual libreoffice-writer`. The separate Snap migration, initial setup and system cleanup rules still apply.

| Omitted by default | What stays |
| --- | --- |
| LibreOffice, Transmission, Remmina, Rhythmbox, Shotwell, Calendar, Camera, Document Scanner, Backups and Startup Disk Creator | Flow, Calculator, Disks, Clocks and other core utilities |
| GNOME Text Editor, Loupe, Papers, Showtime and File Roller | Editor, Preview, Player and Files |
| Stock Ptyxis and GNOME Terminal | Ghostty and manually installed terminals |
| Snap applications, Ubuntu App Center and snapd | GNOME Software, its Flatpak plugin, Flathub, GNOME Firmware and fwupd |
| Ubuntu Insights | GNOME Shell dependencies, security updates and required system libraries |
| LLVM 22 headers, static libraries, IR interpreter, command-line tools and clang-tools-22 | Clang, clangd, Rust, the linker tools and shared libLLVM |
| Nautilus, its data and Send To utility, ubuntu-desktop and ubuntu-desktop-minimal | Files, Harbor file dialogs and the A5OS session base with GNOME Shell, ubuntu-session and the Ubuntu release upgrader |
| GNOME Initial Setup | A5OS Welcome and the existing desktop account |
| Sysprof and Openbox Configuration Manager | Openbox and ImageMagick for isolated agent sessions |
| Offline Node.js, GNOME and Ubuntu help content | Node.js and the Help viewer |
| Automatically installed, unused GTK4 VTE library | Shared libraries with an installed consumer or manual install flag |
| Unused Pinyin and Cangjie input packages | IBus, fonts, keyboard layouts and Chinese input when selected |

The [cleanup helper](packages/a5os-desktop/usr/share/a5os/cleanup.py) checks the system and invoking account's locale, GNOME input sources and installed Pinyin engine. It does not inspect other users' home directories. On shared machines, check everyone's input needs. A held package or dependency conflict stops cleanup. A5OS never runs a general autoremove.

Fresh A5OS installations leave kernel crash dumps optional. Install `kdump-tools`
and reboot if you need kernel memory dumps for debugging. Ubuntu reserves
RAM for the crash kernel at boot. The transformation leaves existing
installations and their configuration in place. See [idle measurements](docs/performance.md#idle-desktop).

#### NVIDIA graphics

`./a5os plan` checks the running machine for NVIDIA PCI display and 3D controllers and previews the driver choice. A5OS keeps a working NVIDIA driver. If one is needed, `./a5os apply` automatically installs Ubuntu’s recommended non-free NVIDIA desktop driver from **restricted**, preferring signed modules that match the kernel. A package ending in `-open` uses open kernel modules and still includes proprietary user-space components.

If Ubuntu has no recommendation or the GPU is unsupported, A5OS warns you and leaves the driver unchanged. On machines without NVIDIA graphics, A5OS makes no automatic driver changes.

### 4. Apply and sign back in

Close all Snap apps in every session. Run the following **without prefixing the script with sudo**. It requests privileges for system changes and sets browser, torrent and magnet associations for the account that launched it.

```sh
./a5os apply
```

If Ubuntu asks for a display manager, keep GDM selected during installation.
The transformation checks the GNOME lock adapter and selects greetd at the
end. It leaves GDM installed for recovery. Reboot when ready to try A5OS
sign-in and Welcome. The new lock screen uses private GNOME Shell interfaces.
Keep a working recovery console. Test local password accounts first.
Biometrics, directory accounts and fast user switching are unsupported.

- **New NVIDIA driver installed** · Reboot to load the driver. With Secure Boot enabled, Ubuntu may ask you to set a one-time password for a Machine Owner Key (MOK) during installation. If prompted on reboot, choose **Enroll MOK**, confirm the enrollment with that password and reboot again.
- **No driver change** · Reboot to see the new boot splash and sign-in screen.

To check the installation again, including NVIDIA driver status, use the checkout matching the installed package version.

```sh
./a5os verify
fastfetch
```

<details>
<summary><strong>What changes during installation?</strong></summary>

- APT installs A5OS and its dependencies with `--no-remove`. The script rejects downgrades of the desktop, Files and Lumen and keeps a newer installed Flow. The [agent tools](#agent-tools) include system-wide limits.
- Ghostty comes from Ubuntu Universe. **Ctrl+Alt+T**, the dock, Files’ **Open in Terminal** and Welcome use Ghostty by default. The [terminal helper](packages/a5os-desktop/usr/share/a5os/terminal.py) checks Ghostty and the Ubuntu terminal selection, then replaces stock Ptyxis pins for the invoking user and removes automatically installed Ptyxis. A manually installed Ptyxis keeps its pins. Explicit XDG terminal preferences and manual alternatives for other installed terminals take precedence. Ptyxis profiles stay on disk.
- The [browser helper](packages/a5os-desktop/usr/share/a5os/browser.py) enables the system Flathub remote using the bundled repository definition and installs Chromium. A conflicting or disabled remote needs administrator review.
- [Snap removal](#moving-from-snap) requires separate confirmation on an existing Snap installation. A clean target needs no Snap runtime.
- The [desktop package](packages/a5os-desktop/) installs GNOME defaults for the Ubuntu session and GDM. Existing personal settings can override them. A fresh account shows the full baseline.
- The [dock helper](packages/a5os-desktop/usr/share/a5os/dock.py) moves Ubuntu Dock out of GNOME’s extension paths with `dpkg-divert`. Ubuntu bundles it with other required extensions. The originals stay under `/usr/share/a5os/stock` for offline restoration. Package triggers handle Ubuntu updates.
- Plymouth registers the A5OS theme at priority 120 and requests an initramfs update. A previous manual theme choice takes precedence.

</details>

## First login

With one eligible local account, the password field has focus immediately.
Press **F2** for another account or **F1** for options. Multiple accounts
start at a username field. Ubuntu greetd and PAM authenticate the login.
**Super+Ctrl+L** opens the matching password prompt over your wallpaper.

![A5OS sign-in with a fictional account](artwork/previews/sign-in.png)

<p align="center">
  <img src="artwork/previews/welcome.png" width="78%" alt="A5OS Welcome with Get started and Skip setup buttons">
</p>

A5OS Welcome is the first-run wizard for each desktop account. The transformation checks for an existing local account and the Welcome service before removing GNOME Initial Setup. It skips system accounts and live media. You can close it at any step and resume later.

| Step | What you can do |
| --- | --- |
| [Appearance](artwork/previews/appearance.png) | Choose light or dark mode, reposition the dock and apply the day and dusk wallpapers. |
| [Hardware](artwork/previews/hardware.png) | Open display, network and update tools. Use **Additional drivers** to review optional recommendations for other devices. NVIDIA setup needs no separate Welcome step. |
| [Accounts](artwork/previews/accounts.png) | Sign in through Settings and installed apps. Credentials stay in those tools. |
| [Finish](artwork/previews/finish.png) | Review your appearance and dock position. |

**Skip setup** and **Finish setup** stop automatic launches. Search for **A5OS Welcome** to return at any time. The current page lives in `$XDG_STATE_HOME/a5os/welcome`, normally `~/.local/state/a5os/welcome`.

## Desktop tour

### A5OS Shell

<p align="center">
  <a href="artwork/previews/control-center.png"><img src="artwork/previews/control-center.png" width="48%" alt="Control Center with per-app volume, playback and privacy switches"></a>
  <a href="artwork/previews/calendar.png"><img src="artwork/previews/calendar.png" width="48%" alt="Calendar with a grouped inbox, a reminder and its actions"></a>
</p>

Click a workspace number at the top left or scroll over the numbers to
switch workspaces. A short underline in your accent color marks the active workspace.
If you use more than five workspaces, the strip follows the selection
and keeps the clock clear. A maximized window gives the bar a solid
background. Fullscreen hides it.

Right-click or long-press the wallpaper for **Wallpaper**, **Display Settings**,
**Terminal** and **Settings**. **Super+Ctrl+Space** opens the wallpaper editor
directly. The pulse icon in Control Center opens System Monitor.

Use **Super+Ctrl+W** to choose a Wi-Fi network or **Super+Ctrl+B** to pair
a Bluetooth device. For a removable drive, the notification lets you mount
it, open it in Files or safely eject it when supported. If other partitions
are mounted, use **Unmount** for the selected volume.

The **Desktop and Dialogs** switch in Appearance controls these desktop
actions, drive notifications and the styling of permission and application
error dialogs. The existing system agents still handle authentication,
crash reporting consent and the choice to wait for an unresponsive app.

| Open | Shortcut | What you can do |
| --- | --- | --- |
| Control Center | **Super+S** | Adjust individual app volumes, pause playback, check microphone and camera preferences or jump to Settings. |
| System Monitor | **Super+Ctrl+T** | Inspect live resource use and find processes by name or PID. |
| Notifications and Calendar | **Super+M** | Browse grouped notifications, open actions, toggle Do Not Disturb or check a date. |
| Workspace overview | **Super+Alt+↑** | Drag windows between workspaces or select one with Tab and move it with Shift+arrow. |
| Window switcher | **Alt+Tab** | Preview windows on the current workspace. Release Alt to switch or press Escape to cancel. |
| Power | **Super+Escape** | Lock immediately or confirm suspend, sign out, restart or shutdown. |
| Shortcuts | **Super+K** | Find, change or reset a shortcut for your account. |

Use **Settings → Appearance → Desktop Controls** to turn individual
components on or off. Sign out and back in once after upgrading to load
the updated session. Personal shortcuts can override the new defaults.

### Windows and workspaces

<p align="center">
  <a href="artwork/previews/overview.png"><img src="artwork/previews/overview.png" width="48%" alt="Five live workspace previews with a window selected in workspace four"></a>
  <a href="artwork/previews/switcher.png"><img src="artwork/previews/switcher.png" width="48%" alt="Alt+Tab switching between Files, a photo and a document"></a>
</p>

Open two windows and press **Super+J** to split the screen. Press it
again to rotate the split. **Super+arrow** moves focus and
**Super+Shift+arrow** swaps windows. **Super+T** restores the floating
window. You can also drag a title bar to an edge or corner and check
the size before you release. Set the gap in **Settings → Workspaces**.

**Super+Tab** cycles workspaces. **Super+Ctrl+Tab** returns to the previous
one. To move a window to workspace 3, press **Super+Shift+3**. Add **Alt**
to send it there while you stay where you are.

> [!IMPORTANT]
> **Super+Ctrl+L** locks the screen. **Super+L** changes the
> window layout. **Super+Ctrl+Escape** restores shortcuts captured by a
> Wayland app. See the [full shortcut guide](docs/shortcuts.md) for the
> Omarchy bindings and the differences on GNOME.

<p align="center">
  <a href="artwork/previews/power.png"><img src="artwork/previews/power.png" width="48%" alt="Power menu with Cancel focused"></a>
  <a href="artwork/previews/lock.png"><img src="artwork/previews/lock.png" width="48%" alt="A5OS wordmark above the lock screen clock"></a>
</p>

The power menu opens with **Cancel** focused. GNOME handles authentication
and checks for apps that need to finish work before shutdown. The
[volume, microphone and brightness indicators](artwork/previews/osd.png)
show a percentage or mute status. **Super+Mute** cycles audio outputs.

### Everyday apps

Press **Super** and type the name of an app. Settings, Preview, Editor, Player, Calculator, Disks and System Monitor use [shared GTK controls](apps/ui/README.md) and ship together in [one Rust app package](apps/scripts/build-deb). The [app guide](apps/README.md) covers commands, tests and launch measurements.

<p align="center">
  <a href="artwork/previews/settings.png"><img src="artwork/previews/settings.png" width="48%" alt="Searchable keyboard shortcuts in Settings"></a>
  <a href="artwork/previews/preview.png"><img src="artwork/previews/preview.png" width="48%" alt="Preview showing a PDF with Copy Area and page controls"></a><br>
  <a href="artwork/previews/editor.png"><img src="artwork/previews/editor.png" width="48%" alt="A Markdown draft in Editor with a live word count"></a>
  <a href="artwork/previews/player.png"><img src="artwork/previews/player.png" width="48%" alt="Player showing a timeline preview over a landscape video"></a><br>
  <a href="artwork/previews/calculator.png"><img src="artwork/previews/calculator.png" width="38%" alt="Calculator in dark and light mode with live results"></a>
  <a href="artwork/previews/disks.png"><img src="artwork/previews/disks.png" width="58%" alt="Disks showing a partition map and the space available on a simulated drive"></a><br>
  <a href="artwork/previews/monitor.png"><img src="artwork/previews/monitor.png" width="76%" alt="System Monitor showing one minute of CPU activity across 28 logical processors"></a>
</p>

| App | Try it |
| --- | --- |
| [Settings](apps/settings/README.md) | Search 19 sections with **Ctrl+F**. Choose wallpapers, edit shortcuts, pair devices, connect to saved VPNs, manage print jobs or arrange displays. |
| [Preview](apps/preview/README.md) | Open a photo or PDF, press **Ctrl+C** and drag to copy an area without exporting a file. |
| [Editor](apps/editor/README.md) | Edit plain text, Markdown, code or JSON. Use **Ctrl+F** to find text and **Ctrl+Shift+J** to format JSON. |
| [Player](apps/player/README.md) | Play local video or audio with libmpv. Press **Space** to pause or resume and **P** for compact view. |
| [Calculator](apps/calculator/README.md) | Type `(125+75)*1.25` for a live result. Reuse an earlier calculation from history. |
| [Disks](apps/disks/README.md) | Select a drive to see its partitions, available space and reported health. Open a mounted volume in Files. |
| [System Monitor](apps/monitor/README.md) | Press **Ctrl+F** to find a process and inspect its threads. Use **Ctrl+M** to keep Mini Monitor on top or **Ctrl+I** to see what’s using memory or blocking sleep. |
| [Files](harbor/README.md) | Open a ZIP, 7z, RAR or tar archive from another app. Review its contents before choosing where to extract. |

The Ubuntu session supplies [file associations](packages/a5os-desktop/usr/share/ubuntu/applications/ubuntu-mimeapps.list) for fresh accounts. Your explicit **Open With** choices and existing dock pins take precedence. Change individual handlers under **Settings → Default Apps**.

Disks handles storage information and removable media. It leaves formatting,
partition editing and unlocking to dedicated tools. The transformation keeps
existing GNOME disk-image tools available and routes the previous Calculator,
Disks and Resources launchers to the A5OS apps.

Ubuntu 26.10 requires the `gnome-control-center` package for GNOME Shell. A5OS redirects its launcher, command and panel requests to the native Settings app. Removing the desktop package restores the original command. See the [Settings guide](apps/settings/README.md) for panel coverage.

### Screen Capture

Press <kbd>Print Screen</kbd> or choose **Take Screenshot** in Control Center. A5OS freezes the display under your pointer. Drag to capture an area, click a window to capture its visible portion, or click empty desktop space for the whole display.

<p align="center">
  <img src="artwork/previews/screen-capture.png" width="82%" alt="Screen Capture editor with a red arrow and rectangle marking the Apply button in A5OS Welcome">
</p>

| In the picker | Action |
| --- | --- |
| <kbd>Shift</kbd> while finishing a selection | Annotate, crop or redact before saving or copying |
| <kbd>Tab</kbd> then <kbd>Enter</kbd> | Choose a window and capture it |
| <kbd>Ctrl</kbd> + <kbd>A</kbd> | Capture the whole display |
| <kbd>S</kbd> then drag | Select a scrolling area, scroll down slowly and choose **Done** |
| <kbd>Esc</kbd> | Cancel |

By default, Screen Capture copies the image to the clipboard and saves a PNG in **Pictures → Screenshots**. **Edit** in the notification opens a copy and keeps the original. For sensitive content, hold **Shift** during selection and redact before exporting.

The [Screen Capture guide](screen-capture/README.md) covers editor shortcuts, scrolling and how to restore the GNOME picker.

### Lumen and workspaces

[Lumen](lumen/README.md) is a native Rust launcher integrated with GNOME Shell. Five fixed workspaces give frequently used apps a predictable place to live.

| Shortcut | Action |
| --- | --- |
| <kbd>Super</kbd> or <kbd>Super</kbd> + <kbd>Space</kbd> | Open Lumen and type an app name or window title |
| <kbd>@</kbd> · <kbd>Shift</kbd> + <kbd>Enter</kbd> | Search only open windows · Request a new window for the selected app |
| <kbd>↑</kbd> / <kbd>↓</kbd> · <kbd>Enter</kbd> | Choose and launch a result |
| <kbd>Super</kbd> + <kbd>1</kbd> through <kbd>5</kbd> | Switch directly to a workspace |
| <kbd>Super</kbd> + <kbd>Home</kbd> | Return to workspace one |
| <kbd>Super</kbd> + <kbd>Ctrl</kbd> + <kbd>↑</kbd> | Open GNOME’s window picker |

Try these [quick actions](lumen/README.md#quick-actions) after pressing **Super**.

<p align="center">
  <img src="artwork/previews/lumen-files.png" width="70%" alt="Lumen showing three example invoices with Show in Files selected">
</p>

| Type | Press Enter to |
| --- | --- |
| `42 * 19` or `5 mi to km` | Copy the answer |
| `/invoice` | Open a matching file. Press **Tab** first to show it in Files. |
| `@chromium` | Switch to a matching window across workspaces |
| `bluetooth`, `printers` or `top bar` | Open the relevant Settings section |
| `update` | Check for updates. Choose separately whether to install them. |
| `restart` or `>docker ps` | Review a power request or terminal command. **Cancel** is selected first. |
| `clip` | Save clipboard text once, search saved snippets or clear them |

Lumen keeps up to 20 snippets in memory until you clear them or quit.
It only saves text you explicitly choose. Avoid saving secrets.

To pin an app, drag its search result onto the dock. Release it at the insertion marker. Press **Esc** or drop outside the dock to cancel. Lumen stays out of the dock while you search. The top-left indicator shows the five workspaces. Show Apps is hidden and Super+A is unassigned. The dock and GNOME Shell release the first five app shortcuts. Workspace switching works independently of Lumen. On a customized account, check `gnome-extensions info lumen@local`. Use `gnome-extensions enable lumen@local` to opt in or `gnome-extensions disable lumen@local` to restore GNOME’s usual Super action.

### Terminal

Ghostty follows the desktop’s light or dark appearance with two Horizon palettes, JetBrains Mono at 12 pt, 14 px padding and 50 MB of scrollback per surface. New tabs and splits inherit the working directory. Start typing right away, or run `fastfetch` for system information.

| Shortcut | Action |
| --- | --- |
| Ctrl+Alt+T or Super+Return | Open the default terminal |
| F12 | Show or hide a separate Ghostty window across the top half of the active monitor. Hiding keeps its shell running |
| Ctrl+Shift+T | Open a tab |
| Ctrl+Shift+D or Ctrl+Shift+E | Split to the right or below |
| Ctrl+R or Ctrl+T | Search Bash history or files with fzf |

Sign out and back in after upgrading for GNOME to load the terminal shortcuts. To give F12 back to applications, run `gsettings set org.a5os.terminal a5os-quick-terminal "[]"`. Restore it with `gsettings reset org.a5os.terminal a5os-quick-terminal`.

Interactive Bash shares up to 100,000 history entries between sessions. Starship shows the directory, Git changes, active Python environment, SSH host, failures and commands taking at least two seconds. Use `z` to jump to a frequent directory, `ll` and `la` for eza listings, and `bat` for highlighted files. Git uses Delta for diff and show unless a pager is already configured.

The [profile helper](packages/a5os-desktop/usr/share/a5os/terminal.py) runs once per account. It leaves existing Ghostty settings and custom Bash startup files alone. When the file starts with Ubuntu’s stock Bash configuration, it saves a copy at `~/.local/state/a5os/terminal/bashrc.before`, raises the stock history limits and adds a guarded include. To opt in from a custom Bash configuration, source `/usr/share/a5os/terminal/bashrc` in your interactive shell. Add Ghostty overrides to `~/.config/ghostty/local.ghostty` after setup, or replace the generated includes. A personal `~/.config/starship.toml` takes precedence. The GNOME login service skips system accounts and live sessions.

### Files

[Files](harbor/README.md) opens folders, reveals items selected in other apps and supplies search results to GNOME Shell. New profiles start in List view. Open **View Options** to switch to Grid. Press **Space** for a quick preview or **F8** to toggle the preview pane. It starts hidden and remembers your choice. Choose **Properties** for details such as folder size.

**Browse Network** lists local shares. Use its three-dot menu to connect to a server. Tailscale devices appear automatically when the local client is connected. Existing folder associations take precedence. Files handles **Show in Folder** and properties. Harbor provides Open, Save and Attach dialogs for apps that use the desktop portal. You can select local files and mounted folders. The document portal manages sandbox access. Apps with their own file pickers retain them. GNOME continues to provide screen sharing and the other GNOME portals.

The desktop has no icons or special Desktop folder. On sign-in, a new account skips creating that folder. Existing Desktop folders and everything in them stay in place as ordinary folders. Open one from Home or bookmark it. A custom XDG Desktop path stays configured.

| [Selection preview](harbor/docs/preview.png) | [Folder properties](harbor/docs/properties.png) |
| --- | --- |
| ![Files with the preview pane](harbor/docs/preview.png) | ![Folder size and details](harbor/docs/properties.png) |

### Flow

[Flow](https://github.com/andershfranzen/flow-torrent) opens **torrent files and magnet links** by default. Launch Flow from Lumen or open a `.torrent` file from Files. Chromium may ask before handing a magnet link to the desktop.

<p align="center">
  <img src="artwork/previews/flow.png" width="82%" alt="Flow dashboard with live transfer graphs and an empty queue">
</p>

A5OS uses the [official 0.1.2 Ubuntu package](https://github.com/andershfranzen/flow-torrent/releases/tag/v0.1.2). The [packaging script](packages/flow-torrent/build-deb) verifies its SHA-256, preserves the binary and licenses and omits the generated MIME cache. Ubuntu rebuilds the shared cache. Applying A5OS sets both associations for the invoking account. Other accounts keep any saved overrides. Check the handlers with the commands below. Each should print `io.flowtorrent.Flow.desktop`.

```sh
xdg-mime query default application/x-bittorrent
xdg-mime query default x-scheme-handler/magnet
```

### Sculta

[Sculta](https://sculta.app/) is a headless 3D modeling engine written in Rust. Try making a spacer 16 mm across and 3 mm thick with a 6 mm through-hole. Run these commands in an empty directory to export the model and a preview.

```sh
sculta eval --strict --out spacer.glb --render spacer.png <<'EOF'
units("mm")
spacer = cyl(8, 3) | cut(cyl(3, 5))
EOF
sculta inspect spacer.glb
```

Open `spacer.png` to see the result. Look for `WT=ok` in the inspection output to confirm the mesh is watertight. Rendering works without a GPU or a graphical session.

A5OS ships the CLI from [Sculta 0.5.1](https://github.com/wrong-nebula/sculta/releases/tag/v0.5.1) as `a5os-sculta`. The package includes no desktop app or MCP server. If you already have the full upstream `sculta` Debian package, A5OS keeps it and its MCP server in place.

### Appearance and system information

In **Settings → Appearance → Wallpaper**, choose the original Horizon mountain lake, the rocket launch in Ascent or the lighthouse in Beacon. Each 4K pair follows light and dark mode. You can also choose an image for each style separately.

Sign-in and desktop unlock use the same centered wordmark and password field. Sign-in uses a black background and unlock shows the desktop wallpaper. Ordinary startup shows a static, centered A5OS wordmark on pure black. Disk unlock and system updates still show their prompts and progress. On supported NVIDIA systems, dracut loads the display driver early so Plymouth can use it. Horizon uses flat app, file and folder icons and monochrome symbols for actions, devices and status indicators. The desktop and sign-in screen use the A5OS icon theme. Its only inherited theme is hicolor, where applications install their own artwork. The login screen and Plymouth share the text-only [A5OS wordmark](packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg).

Horizon pairs midnight windows and graphite menus in dark mode with porcelain
and white in light mode. Sunset orange highlights primary actions. Change the
desktop accent in **Settings → Appearance** to personalize workspace indicators,
selections and switches.

A5OS uses **Inter 11** for the interface, documents and login screen, with Inter SemiBold for window titles and Ubuntu Sans Mono for fixed-width text. GNOME defaults to grayscale antialiasing and slight hinting. A5OS enables FreeType stem darkening for fuller strokes in compatible apps unless you already set `FREETYPE_PROPERTIES`. Personal font settings still take precedence. Fractional glyph positioning depends on the app.

In A5OS apps, the focused window casts a slightly deeper shadow. Context menus align shortcut hints along the edge, and dialogs use the same spacing and rounded buttons. The desktop still handles permission requests and file access.

**Settings → About** shows the A5OS wordmark and **A5OS Horizon**. **Settings → Dock** controls dock hiding, icon size and position. All four edges are available. A5OS Tiling replaces Ubuntu Tiling Assistant in the session. Lumen hides the duplicate Chromium X app when the existing P2 launcher opens it. ImageMagick stays available on the command line. The session omits web search, Snap search and Snap prompts and hides the two stock wallpaper catalogs without deleting any pictures.

The login session is **A5OS**. Standard local console prompts show **A5OS Horizon**. Ubuntu remains the distribution ID in `/etc/os-release`, system diagnostics and package sources. The transformation relabels a matching active UEFI entry from Ubuntu to A5OS only when the mounted EFI partition, GRUB filesystem and standard shim path match. It keeps the entry number, loader and boot order. Run `sudo /usr/bin/python3 -I /usr/share/a5os/boot-label.py restore` before uninstalling to reverse that label. Custom and unsupported entries stay untouched.

In **Settings → Displays**, adjust resolution, refresh rate and scaling. For extended desktops, choose a primary display and arrange the screens side by side or stacked. Confirm the layout before the countdown ends or the previous layout returns. Mirrored layouts are read-only.

[A5OS Dock](lumen/crates/dock/README.md) runs as a Rust and GTK4 app. It starts on the left of the primary display with icons up to 44 px and an 85% opaque background. It hides when a window overlaps it. Move the pointer to that edge to bring it back. Welcome can move it to any edge.

Click to launch an app, restore its most recent window or minimize the active one. Drag icons to reorder pins. Right-click for **New Window**, **Pin to Dock**, **Unpin from Dock** or **Quit**. Mounted drives, Trash and Show Apps stay out of the dock. A [GNOME Shell bridge](packages/a5os-desktop/usr/share/gnome-shell/extensions/dock@a5os/) handles Wayland placement and window controls. Existing GNOME favorites and supported Ubuntu dock settings carry over.

A5OS installs **Fastfetch** by default. The A5OS preset shows **A5OS**, the release name **Horizon**, architecture and hardware. The desktop package also records the release name in `X-A5OS-Release`. [VERSION](VERSION) tracks Debian build revisions separately. The package links the preset to `/etc/xdg/fastfetch/config.jsonc` if that path is free and preserves personal configurations. To choose a preset explicitly, run one of these commands.

```sh
fastfetch --config /usr/share/fastfetch/presets/a5os.jsonc
# Optional, if you installed Neofetch separately
neofetch --config /usr/share/a5os/neofetch.conf
```

## Agent tools

A5OS includes tools for running builds and testing applications alongside a working desktop. They draw on ideas from [T3OS](https://github.com/pingdotgg/t3os). Start a named terminal or virtual desktop, use a separate Git worktree for concurrent edits and keep heavy builds within resource limits.

| Task | Commands |
| --- | --- |
| Start or reconnect | `agent-start NAME`, `agent-desktop NAME`, `agent-attach NAME` |
| Manage your sessions | `agent-list`, `agent-status`, `agent-stop NAME` |
| Separate concurrent work | `agent-worktree NAME` |
| Limit a build or prevent sleep during a long job | `agent-job COMMAND`, `agent-run COMMAND` |
| Capture a browser page or run an interaction test | `agent-browser URL`, `agent-playwright TEST.py` |
| Inspect a private screen | `agent-screen NAME windows`, `agent-screen NAME screenshot` |
| Watch locally or take control | `agent-view NAME`, `agent-view NAME --control` |
| Connect a coding client or check optional tools | `agent-mcp` (stdio), `agent-tools`, `agent-guide` |
| Check system limits and disk use | `agent-doctor`, `agent-clean` |

Graphical sessions use private Xvfb displays and D-Bus sessions. Each browser capture gets a fresh Chromium profile. The helpers run as your user, so they can still access your files. A5OS raises low limits for file watches and memory mappings while keeping AppArmor and sudo authentication in place. The viewer uses a private Unix socket with clipboard sharing off. Agent clients and sign-in are opt-in. The helpers enable no network listener, automatic login or telemetry. Run `a5os-agent --help` or read the [workspace guide](packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md) for examples.

## Updates

**Upgrading from an earlier release?** For APT channel configurations from before 0.15.0, [regenerate the source](docs/updates.md#upgrading-from-an-earlier-release) so APT can find the matching GNOME portal, greeter and session base. The old `a5os-workstation` package can stay installed.

**From source**, pull a newer version, rebuild and review the plan before applying the update.

```sh
git pull --ff-only
./a5os version
./a5os build
./a5os plan
./a5os apply
```

**With a signed APT archive**, follow the [update guide](docs/updates.md) to verify the publisher’s fingerprint and select **testing** or **stable**. Installing from source does not subscribe your machine to a hosted archive. Once you have configured a trusted channel, refresh the indexes and preview available A5OS upgrades.

```sh
sudo apt-get update
./a5os updates
```

The preview shows installed and candidate versions and simulates the transaction. In **Settings → Updates**, choose **Check for Updates** to refresh configured APT sources. Expand a package to compare versions. **Install Updates** asks for confirmation and shows progress and restart requirements. You can also use APT directly. Ubuntu 26.10 is an interim release with support scheduled to end **15 July 2027**. Check base-release compatibility before upgrading Ubuntu.

## Recovery

If sign-in fails, press **Ctrl+Alt+F3**, log in at the console and run
`sudo dpkg-reconfigure gdm3` if GDM is installed. Select **gdm3** and
reboot. Restore a working manager before removing any sign-in package.
See the [recovery guide](display-manager/TESTING.md#recovery) for systems
without GDM and the expected service selection.

**For a complete rollback**, restore the VM snapshot. To remove the desktop defaults, review APT’s proposed changes before confirming.

```sh
sudo apt-get remove a5os-desktop
```

Ubuntu’s crash reporter needs a terminal provider. To restore Ubuntu’s Terminal, run `sudo apt-get install ptyxis` before removing A5OS. Removal unregisters Ghostty from `x-terminal-emulator` and leaves personal dock pins in place.

Before removing the desktop defaults, reinstall Nautilus if you want Ubuntu Desktop Icons to work again. Removing A5OS leaves personal folders and the disabled XDG Desktop setting in place. To re-enable an existing folder, run `xdg-user-dirs-update --set DESKTOP "$HOME/Desktop"` as that user after removing the defaults. See [returning to Ubuntu](docs/updates.md#returning-to-ubuntu) before a base release upgrade.

Removing `a5os-desktop` restores the Ubuntu Dock and Desktop Icons files, unregisters the Plymouth theme and requests an initramfs update. APT also removes the legacy `a5os-workstation` package if present. Installed applications, graphics drivers, dependencies, personal preferences, browser and torrent associations and any separately configured APT channel may remain. Sign out and back in or reboot.

<details>
<summary><strong>Recover a Snap backup</strong></summary>

Keep the exported archives private. The `sets.json` file in the backup directory maps the original set numbers to app names and revisions. Use a separate Ubuntu system with snapd, reinstall the relevant apps and close them. Import the desired archive and use the **new** set number printed during import. For example, to restore Firefox data on that recovery system, substitute the actual file and set number.

```sh
sudo snap import-snapshot /path/to/42.tar
sudo snap saved
sudo snap restore NEW_ID firefox
```

For a complete rollback, restore your original VM snapshot. Removing the desktop package releases the managed APT preference and leaves the Flatpak installation and backups intact.

</details>

<details>
<summary><strong>Diagnose missing defaults or an interrupted install</strong></summary>

- **Missing wallpaper, dock or shortcut** · Verify you selected the Ubuntu session at login. After a dock upgrade, sign out and back in and check `gnome-extensions info dock@a5os`. If you see a second dock, disable any personal Dash to Dock extension. Compare a fresh account with your usual account before changing personal settings.
- **Unexpected boot splash** · Run `update-alternatives --query default.plymouth`. Check the selected theme and the kernel’s `splash` option.
- **NVIDIA driver warning** · Check that Ubuntu’s **restricted** component is enabled, refresh the indexes with `sudo apt-get update` and review `./a5os plan`. After a driver installation, complete any Secure Boot enrollment and reboot before checking `./a5os verify` and `nvidia-smi`.
- **Browser or Snap migration failed** · Check `flatpak remotes --system --show-disabled`, free space, network access and any reported package conflicts. If snapd is still installed, check `snap list` and `sudo snap saved`. Close Snap apps before retrying.
- **Verification reports a different version** · Compare `./a5os version` with `apt-cache policy a5os-desktop`. Use the source revision matching the installed build.

</details>

## Development

Follow the [development workflow](docs/development.md) to iterate without reinstalling your workstation. Use Rust for new components whenever possible, with C or C++ for platform constraints and a small JavaScript layer for GNOME Shell.

```sh
make quick
make greeter
make windows
make desktop
make candidate
make vm BASE=/absolute/path/to/ubuntu-26.10.qcow2
```

The last command needs an existing powered-off VM disk. It boots a disposable snapshot and exposes the tested packages read-only. Publishing and installation are separate operations.

Start with the [agent and contributor guide](AGENTS.md) for the architecture, workflows and release process. The [transformation script](a5os) builds ten packages into `dist/`. The `a5os-desktop` package is architecture-independent. Flow, Sculta and the GNOME portal target amd64 and have independent versions. The [Files](harbor/scripts/build-deb), [Lumen](lumen/scripts/build-deb), [Screen Capture](screen-capture/scripts/build-deb) and [desktop apps](apps/scripts/build-deb) builders target the build machine’s architecture.

`plan` and `apply` rebuild the desktop package. They reuse matching native packages after checking their local SHA-256 sums, or build them when missing. Run `./a5os build` after changing a native app.

To reuse downloaded releases, point `A5OS_FLOW_DEB`, `A5OS_SCULTA_DEB` and `A5OS_PORTAL_DEB` at the absolute paths of the original upstream debs. All three builders verify pinned checksums. Follow the [GNOME portal update and source requirements](docs/updates.md#gnome-portal-maintenance). The signed APT archive authenticates releases. Before distributing Sculta binaries, follow the [GPL corresponding source guidance](docs/updates.md#sculta-source-distribution).

### Experimental Rust sign-in

The [Rust sign-in frontend](display-manager/README.md) uses GTK4 on Wayland
with Cage, greetd and PAM. Run `display-manager/scripts/preview` for an
isolated keyboard test with fictional accounts. The [session base](display-manager/scripts/build-base)
provides the Ubuntu desktop dependencies and sign-in configuration.


### Run the checks

Two optional KVM checks cover the installer and migration. Run `agent-job bash installer/tests/vm.sh` for the [two-disk UEFI test](installer/README.md#check-a-build). Run `agent-job bash tests/snap-migration-vm.sh` for [Snap backup and recovery](tests/snap-migration-vm.sh). The latter downloads a signed Ubuntu 26.10 cloud image, uses a disposable guest disk and tests both snapshot sets with a disabled sample app. It uses a Flatpak fixture and needs QEMU, OVMF, Ubuntu’s cloud image keyring and 2 GiB of temporary space.

Use a clean Ubuntu 26.10 Desktop environment with the build dependencies above, ShellCheck, rootless Podman, Xvfb, xauth, PyGObject, GTK 4, libadwaita, GNOME Shell 51, AT-SPI and GnuPG. Include `python3-dbus`, `mutter-common-bin` (for `gdctl`), `accountsservice`, `cups-client` and `colord` for the Settings and desktop tests. Run as an ordinary user. On machines with `agent-job`, prefix heavy build and test commands with it.

```sh
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
bash tests/check.sh
bash tests/flow-default.sh
bash tests/sculta-default.sh
bash tests/harbor-default.sh
bash tests/file-portal.sh
bash tests/lumen-default.sh
bash lumen/tests/actions.sh
bash tests/screen-capture-default.sh
bash tests/apps-default.sh
```

| Check | Coverage |
| --- | --- |
| [Windows and session controls](docs/development.md#shell-integration) | `make windows` covers tiling, live previews, overlays, power confirmation and the simulated lock screen on private displays |
| [Integration](tests/check.sh) | Installation plan, repeatable builds, Welcome navigation and saved progress under Xvfb, package install and removal, browser backup failure, dock restoration and Plymouth selection |
| [Signed updates](tests/repository.sh) | Invoked by the integration suite with a disposable signing key. Checks promotion, channel metadata, version ordering and rejection of altered packages. |
| [Agent tools](tests/agent-defaults.sh) and [MCP checks](apps/agent/README.md) | Private desktop input, local viewing, worktree isolation, resource limits and separate MCP screens |
| [Flow](tests/flow-default.sh) | Offline launcher startup and torrent and magnet associations in both fresh and customized profiles |
| [Sculta](tests/sculta-default.sh) | Package contents, checksum rejection, offline GLB export, mesh inspection and PNG rendering from `dist/` |
| [File dialogs](tests/file-portal.sh) | Harbor file selection, GTK attachments, cancellation and document access in a private sandbox |
| [Files](tests/harbor-default.sh) | Folder associations, file reveal, D-Bus activation, accessibility and search in a private Wayland session |
| [Desktop apps](tests/apps-default.sh) | Packaged file associations, per-user choices, Settings activation, Editor saves, playback and logout on X11, plus [Wayland frame checks](tests/apps-wayland.sh) |
| [Shell integration](docs/development.md#shell-integration) | The Wayland test exercises the three desktop controls, individual opt-outs, restoration and timed display rollback on two virtual outputs |
| [Lumen actions](lumen/tests/actions.sh) | Calculations, clipboard, file search, Settings routes and confirmation with stand-ins for terminal, update and power commands |
| [Screen Capture](tests/screen-capture-default.sh) | Print Screen, region, window and display capture, editing, clipboard, scrolling and disabling the integration in a private Wayland session |
| [Lumen](tests/lumen-default.sh) | Launcher activation, workspace shortcuts, drag-to-pin, all four dock positions, smart hiding, minimize and restore, disabled app grid and extension behavior in a private Wayland session |

The integration suite expects the [desktop and development dependencies](packages/a5os-desktop/control.in) to be available locally. Include Git, ripgrep, fd-find, tmux, Xvfb, xauth, xdotool, x11-utils, Openbox, ImageMagick, dbus-daemon, xdg-utils, bubblewrap and working FUSE for the agent and graphical tests. It may download missing agent utilities, `libmpv2`, `gnome-online-accounts-gtk` and their dependencies, `fastfetch`, `libyyjson0`, `wl-clipboard`, `fonts-inter`, `ghostty`, `starship`, `fonts-jetbrains-mono`, `ptyxis` and `libgtk4-layer-shell0` before entering the network-disabled package test. It uses private package state and simulates Flatpak provisioning and Snap migration. Test real Snap changes, reboot, sign-in and upgrades in a disposable VM before deployment. Check NVIDIA driver loading and Secure Boot on a test system with an NVIDIA GPU.

<details>
<summary><strong>Artwork, packaging and optional setup</strong></summary>

- The desktop screenshots come from an isolated GNOME 51 session. The desktop unlock preview uses a simulated account and verifier. The boot captures use Ubuntu’s kernel and Plymouth in QEMU. The disk unlock prompt is a rendering test with an empty field and no attached encrypted volume.
- Regenerate artwork with `python3 artwork/horizon.py`, `python3 artwork/coast.py` and `python3 artwork/boot.py`. These use NumPy, Pillow, PyGObject, GdkPixbuf and its SVG loader. The build copies six prompt graphics and the copyright notice from `plymouth-theme-spinner`. Use the same spinner version for comparable checksums.
- [GNOME defaults](packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override) ship separately from personal state. The native Files package supplies the executable and launcher. `a5os-desktop` supplies the folder association, FileManager1 activation, dock pin and search defaults.
- The optional [P2 installer](p2-setup.sh) can change personal settings, download vendor software and configure system services. It uses Flatpak for Chromium, Discord and Spotify. Inspect `bash p2-setup.sh --list` and preview selected components with `bash p2-setup.sh --dry-run files accounts`. Keep it out of unattended image builds.

</details>

## Roadmap

Track future shell replacements and Lumen commands in the [desktop to-do list](TODO.md).

| Stage | Scope |
| --- | --- |
| 1 · Transformation | Versioned packages, installation plans, verification and upgrades |
| 2 · Desktop identity | Day and dusk artwork, icons, typography, dock, sign-in and boot |
| 3 · First run | A5OS Welcome, appearance, hardware setup and account shortcuts |
| 4 · Updates | [Signed APT archive tooling](release.py), testing and stable channels, version management |
| 5 · Bootable ISO | [Rust console installer](installer/README.md) with a dedicated boot target and no live desktop |
| 6 · Desktop applications | [Shared UI, Settings, Preview, Editor, Player, Calculator and Disks](#everyday-apps), plus archive handling in Files |
| 7 · Desktop shell | [Top bar, Control Center and notification calendar](#a5os-shell), Lumen actions and desktop customization |
| 8 · Windows and session controls | [Workspace overview, tiling, Alt+Tab, system overlays, power and lock screen](#windows-and-workspaces) |
| 9 · Desktop integration | [System Monitor](apps/monitor/README.md), Harbor file dialogs, desktop actions, system prompts, drive notifications, device pairing and native updates |

Run `make installer-preview` in a terminal or [build a diskless UEFI preview](installer/README.md#diskless-uefi-preview). The four steps are **Disk → Region → Account → Review**. The preview uses a fictional disk. Use invented credentials. F10 finishes the preview, Esc goes back and Ctrl+C cancels. The console adapts to the display and fits terminals as small as 60 × 18.

On installation media **F10 on Review erases the selected disk**. The layout is unencrypted. The [deployment tests](installer/README.md#check-a-build) cover a disposable two-disk VM and Secure Boot through GRUB. A full desktop installation and its [10-second timing goal](installer/README.md#time-a-desktop-candidate) still need validation.

[![A5OS console installer preview](artwork/previews/installer.png)](installer/README.md)

The next step toward install media is to validate an official Ubuntu base and record its digest, package sources and resolved versions. Distribution also needs a production archive, maintainer details and a review of licenses and branding. An automated install should trust the signed archive and install `a5os-desktop` with all its dependencies. Direct package installation bypasses the script’s release, browser, cleanup and GPU checks. Follow the [target image instructions](installer/README.md#desktop-package-selection) before compression. Provision the system Chromium Flatpak and its runtime before compression, exclude Snap from both roots, handle Ptyxis removal and run NVIDIA detection on the installed target. Validate the console installer and installed systems across UEFI, Secure Boot, storage, networking and updates.
