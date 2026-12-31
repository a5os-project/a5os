<h1 align="center">
  <img src="https://raw.githubusercontent.com/a5os-project/.github/main/profile/assets/banners/a5os.webp" width="100%" alt="A5OS, a keyboard-first GNOME desktop on Debian 14">
</h1>

<p align="center">
  <a href="#install-a5os">Install</a> ·
  <a href="#desktop-tour">Desktop tour</a> ·
  <a href="docs/shortcuts.md">Shortcuts</a> ·
  <a href="#everyday-apps">Apps</a> ·
  <a href="#ai-agents-on-the-desktop">AI agents</a> ·
  <a href="#updates">Updates</a> ·
  <a href="docs/development.md">Development</a>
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
  <a href="#offline-installer">Offline installer</a>
</p>

Press **Super** to find an app or file, **Super+3** to switch workspaces and **Super+J** to tile two windows. A5OS brings its own launcher, dock, native apps and sign-in screen to Debian. Debian supplies the kernel, drivers and base security updates.

**Horizon** runs GNOME 51 on Wayland in its own [A5OS Session](desktop/session/README.md). Rust handles the dock, tray protocols, window layouts and dictation status. GNOME Shell handles the panel, input and window management.

A5OS uses [Flathub for desktop software](#software-and-flatpak). **The installation has no web browser.** Welcome offers Chromium once you are online. APT delivers the OS and native A5OS apps.

| What you want to do | Where to start |
| --- | --- |
| Install A5OS | Use the [ISO](#install-a5os) on a spare computer or a virtual machine. The project is experimental. |
| Move from A5OS 0.18 on Ubuntu | Back up your files and reinstall from the ISO. There is no in-place upgrade. |
| Explore the installer | Run `make installer-preview` with fictional details. See [release downloads](docs/updates.md#standard-release-downloads) for the ISO. |
| Check the build | See [VERSION](VERSION), [development checks](docs/development.md) and [signed archive tooling](docs/updates.md). |

## Install A5OS

A5OS installs from its [ISO](#offline-installer). It does not convert an
existing Debian or Ubuntu desktop. Back up your files first. The current build
requires **amd64**.

**Preview status** — Debian 14 is still in testing. The signed 0.19 update
channels are live. There is no public Debian installation image yet. Earlier
0.18 downloads install a different base system. See the [release checklist](docs/first-release.md)
for the remaining checks.

### 1. What gets installed

Every A5OS installation includes the desktop and development tools. The [desktop package](packages/a5os-desktop/control.in) lists the full set of dependencies.

| Area | Included by default |
| --- | --- |
| Desktop | A5OS Welcome, Files, Lumen, A5OS Dock, Ghostty, Fastfetch, wallpapers, icons, fonts, sign-in and boot artwork |
| Apps | Settings, Preview, Editor, Player, Calculator, Disks, System Monitor, a5top, a5snap and Flow |
| Software and devices | Flatpak with Flathub ready to use, an offer to install Chromium, A5OS Software, GNOME Firmware and fwupd |
| Development | Git, Git LFS, Lazygit, C/C++ compilers, CMake, Clang, Python, Node.js, Go, Rust and Cargo |
| Containers and automation | Rootless Podman tooling, Buildah, Podman Compose, ShellCheck, [Sculta for headless 3D modeling](#sculta) and [agent tools](#agent-tools) |
| Data and media | SQLite, PostgreSQL and Redis clients, FFmpeg, ImageMagick, Poppler and Tesseract OCR |

### 2. Install build tools and get the source

Build on Debian 14 as an ordinary user, or use the [disposable roots](tests/debian/README.md) on another Linux system. The build uses the checked-in Cargo lockfiles for Rust dependencies and downloads pinned Flow, Sculta, GitHub CLI and Hyperfine releases from GitHub, Ghostty and its build tools, and the GNOME portal from Debian. It checks each upstream package against its SHA-256 digest before unpacking it.

```sh
sudo apt-get update
sudo apt-get install git curl ca-certificates build-essential dpkg-dev desktop-file-utils \
  make cargo rustc pkg-config libpam0g-dev libglib2.0-bin libglib2.0-dev-bin gtk-update-icon-cache libgtk-4-dev libadwaita-1-dev libegl-dev libgl-dev \
  python3-apt python3-gi plymouth-themes gnupg gpgv

git clone --single-branch https://github.com/a5os-project/a5os.git
cd a5os
make sources
```

The [repository guide](docs/repositories.md) lists the five application repositories. `make sources` retrieves and verifies the exact revisions in [components.lock](components.lock). The build also runs this step automatically. The [signed APT archive](https://apt.a5os.dev/) and matching sources are hosted on the [A5OS release server](docs/repositories.md#archive-hosting).

If you cloned the original repository, check `git remote -v`. For an HTTPS checkout with `origin` pointing to `andershfranzen/a5os`, run `git remote set-url origin https://github.com/a5os-project/a5os.git`.

### 3. Build and check

```sh
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
bash tests/check.sh
```

`build` writes the packages and their checksums to `dist/`. The checks install,
upgrade and remove them in a disposable root and leave your computer alone.

#### NVIDIA graphics

The installer checks the graphics cards of the computer in front of it. If every NVIDIA card is supported, it installs **NVIDIA's own driver**, version 620, also without a network. That covers GeForce GTX 16, RTX 20 and newer. Older cards use the open source **nouveau** driver, and A5OS says why. Intel and AMD graphics need nothing extra.

Run `nvidia-smi` to see the active driver, GPU utilization, temperature and memory use. For a live view, open System Monitor or run `a5top --gpu`. Search for **NVIDIA X Server Settings** to open NVIDIA’s control panel. Wayland manages display modes in **Settings → Displays**.

NVIDIA's files are unmodified and have [their own license](https://www.nvidia.com/en-us/drivers/nvidia-license/linux/). The installed copy is `/usr/share/doc/nvidia-driver/copyright`. A5OS builds the driver's open kernel module for the shipped kernel. For later kernels it is compiled on your computer, which takes a few minutes.

**With Secure Boot on**, you confirm the driver once. Write down the 8-digit code, restart, choose **Enroll MOK** on the blue screen and enter it. Until then, A5OS uses nouveau.

**If the driver does not start**, for example after a kernel update, A5OS switches to nouveau before sign-in and tells you the reason. An update that brings a driver which does not build stops before it changes anything. **Settings → About** shows the driver in use. To repeat the check, open **NVIDIA Driver** there or run `python3 -I /usr/share/a5os/nvidia.py review`.

### 4. Verify an installed system

New installations subscribe to the signed **Stable** channel and check daily.
Installing updates stays manual unless you change it in **Settings → Updates**.

To check an installation, use the checkout that matches the installed version.

```sh
./a5os verify
fastfetch
```

<details>
<summary><strong>What do the packages set up?</strong></summary>

- [GNOME defaults](packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override), [file and link handlers](packages/a5os-desktop/usr/share/applications/a5os-mimeapps.list), the terminal and dock pins apply to the A5OS session. Personal choices always win.
- Ghostty opens for **Ctrl+Alt+T**, the dock, Files’ **Open in Terminal** and Welcome. The [terminal profile](packages/a5os-desktop/usr/share/a5os/terminal.py) runs once per account.
- The [browser helper](packages/a5os-desktop/usr/share/a5os/browser.py) adds the system Flathub remote from the bundled repository definition while the image is prepared, without a network. The image contains no Flatpak. Until a browser is installed, [its launcher](packages/a5os-desktop/usr/share/applications/org.chromium.Chromium.desktop) answers links and the dock pin with an offer to install Chromium. A conflicting or disabled remote needs administrator review.
- The [system identity](packages/a5os-desktop/usr/share/a5os/identity.py) and boot splash replace Debian's through dpkg diversions. Removing the desktop package restores them.
- The [agent tools](#agent-tools) include system-wide limits.
- New installations use [compressed swap](packages/a5os-desktop/usr/share/a5os/zram.conf) in RAM. On an older installation, run `sudo apt install systemd-zram-generator` and restart to enable it. A5OS preserves an existing `/etc/systemd/zram-generator.conf`. To customize the default, replace the link at that path with your own file. An empty file turns it off.

</details>

## First login

A5OS is designed for one desktop account. The password field has focus
immediately. Press **F1** for options. Debian's greetd and PAM authenticate
the login. Change your password in **Settings → System → Change Password**.
The sign-in screen requests the highest refresh rate available at its
current resolution. **F6** moves the prompt to the next display. Your
desktop keeps its own display settings.
**Super+Ctrl+L** opens the matching password prompt over your wallpaper.

![A5OS sign-in with a fictional account](artwork/previews/sign-in.png)

<p align="center">
  <img src="artwork/previews/welcome.png" width="78%" alt="A5OS Welcome with Get started and Skip setup buttons">
</p>

A5OS Welcome is the first-run wizard for each desktop account. It skips system accounts and live media. You can close it at any step and resume later.

| Step | What you can do |
| --- | --- |
| [Appearance](artwork/previews/appearance.png) | Choose light or dark mode, reposition the dock and apply the day and dusk wallpapers. |
| [Hardware](artwork/previews/hardware.png) | Open display and network settings, **Firmware** for device updates or **Software Updater** for system packages. **Additional drivers** offers an optional driver review. |
| [Accounts](artwork/previews/accounts.png) | Install Chromium from Flathub, which most sign-ins need, and sign in through Online Accounts and installed apps. Credentials stay in those tools. |
| [Finish](artwork/previews/finish.png) | Review your appearance and dock position. |

**Skip setup** and **Finish setup** stop automatic launches. Search for **A5OS Welcome** to return at any time. The current page lives in `$XDG_STATE_HOME/a5os/welcome`, normally `~/.local/state/a5os/welcome`.

## Desktop tour

### Software and Flatpak

Choose **Start → Install** to open [A5OS Software](https://github.com/a5os-project/a5os-apps/blob/main/software/README.md).
Search Flathub or compare saved apps. Open an app to review its source, access and installation scope before confirming.
Use **Start → Remove** to manage installed apps and **Start → Update → App Updates** to check Flatpaks.
**Update History** lists recent Flatpak changes. **Ctrl+5** opens the optional Labs collection.

<p align="center">
  <a href="artwork/previews/software.png"><img src="artwork/previews/software.png" width="82%" alt="A5OS Software showing the Labs collection of Rust and Blood projects"></a>
</p>

**A new installation has no web browser**, and installing one needs a network.
Choose **Install** on the Accounts page of Welcome, or press **Super+Shift+B**,
click a link or use **Web Browser** in the dock at any time. Each leads to the
same offer. It shows the size, about 770 MB with its runtimes and more with
NVIDIA graphics, and installs Chromium for every account. That takes 2 GB on disk. The download continues when you close the window. A
standard account needs an administrator's approval. If you install another
browser from Software, A5OS uses that one and stops asking.

**Super+Shift+B** opens Chromium. Its default GTK theme uses Horizon colors
for tabs, the toolbar, the address bar and menus. Switch between light and
dark in **Settings → Appearance** and open windows update immediately.
Chromium keeps your own theme choice. To return to the desktop theme, open
`chrome://settings/appearance` and choose **Use GTK**.

To check an installed Chromium, run the commands below. The first should print `flathub`. The second lists the applications available to every account.

```sh
flatpak info --system --show-origin org.chromium.Chromium stable
flatpak list --system --app
```

Use the [update guide](docs/updates.md#choose-the-right-updater) to keep Flatpaks, APT packages and device firmware current. A5OS provides [Files](#files) for apps that use the desktop portal to open or save documents.

### Games

Open **Gaming Setup** from Start. It lists what this computer needs for games, asks once and then installs

- **Steam** from Flathub, for every account. The Flathub community packages it, not Valve. It includes the
  32-bit graphics driver that matches yours. Allow about 2 GB, before any games.
- **Controller access** with Debian's `steam-devices`.
- **ntsync** with Debian's `ntsync-autoload`. Proton uses it to run Windows games.

Steam fetches Proton by itself. Some games with anti-cheat refuse to run on Linux. Look a game up on
[ProtonDB](https://www.protondb.com/) before you buy it.

**If games stop starting after a graphics driver update**, open Gaming Setup again. It checks that Steam has
the same driver version as the computer and fetches it if not. Steam from Debian or Valve stays in use if you
installed it yourself. For a read-only check, run `python3 -I /usr/share/a5os/gaming.py check`.

### A5OS Shell

<p align="center">
  <a href="artwork/previews/control-center.png"><img src="artwork/previews/control-center.png" width="48%" alt="Control Center with volume, playback and Keep Awake"></a>
  <a href="artwork/previews/notifications.png"><img src="artwork/previews/notifications.png" width="48%" alt="Floating notification cards under the clock"></a>
</p>

Click the A5 symbol at the top left or tap **Super** to open the centered [Lumen Start menu](https://github.com/a5os-project/lumen/blob/main/README.md#start-menu).
The focused app’s name appears beside the logo when there is room.
Click it for **New Window**, **Minimize**, **Hide** and **Quit** when supported.
**Hide** minimizes the app’s windows on the current workspace.
Click a workspace number or scroll over the numbers to switch workspaces.
A rounded highlight and short accent underline mark the active workspace.
The strip follows the active workspace and shows up to five numbers.
On narrow displays or with larger text, it shows fewer numbers and the
clock can show just the time to leave room for status icons.
The translucent bar adjusts its tint to the wallpaper behind it.
Maximized windows and high contrast switch it to a solid background.
Fullscreen hides it.

Turn on **Auto-hide Top Bar** under **Settings → Appearance → Desktop Controls**
to give windows the full work area. Move the pointer to the top edge of the
primary display to reveal the bar. Keyboard shortcuts still open its menus.
Privacy alerts and agent requests keep the bar visible until they clear.
Running a workspace on its own leaves auto-hide active.
**Settings → Power → Battery Percentage** shows the charge beside the battery.

Right-click or long-press the wallpaper for **Wallpaper**, **Display Settings**,
**Terminal** and **Settings**. **Super+Ctrl+Space** opens the
[wallpaper picker](artwork/previews/wallpaper.png).
The [A5OS tray](desktop/tray/README.md) gives each app its own
button beside Control Center. Click for the app’s default action or
right-click for its menu. In the Control Center header, use the bell to
toggle Do Not Disturb, the clipboard to open history and the pulse icon
to open System Monitor. The three dots beside Settings reveal shortcuts
to Network, Displays, Sound and Privacy.

Hold **Alt** over the bar to customize it in place. Drag an icon left or
right within the tray or system indicators. Drag down a full bar height
past the bottom edge and release to hide an icon. **Alt+click** hides an icon
or restores a dimmed one. **Alt+right-click** moves a tray app behind
the chevron or brings it back. Press **Escape** during a drag to cancel.
When space runs out, click the chevron to cycle through tray icons.
They return automatically when space allows.

Recording, privacy and agent indicators stay protected. Click the camera or
microphone indicator to see which apps PipeWire can identify, or focus
Control Center and press the **Menu** key. Some apps access devices directly
or through a portal, so their names may be unavailable.

The top-right clock shows the weekday, date and time, for example **Wed 30 Dec 08.30**.
Choose which parts to show in **Settings → System → Clock**.
Click the clock or press **Super+M** to see floating notification cards.
Select a stack to read its messages. Hover over a card or focus it with
the keyboard to reveal its controls. Press **Right** to expand a message
or reach an action and **Left** to go back. Move the pointer just below
the last card or use **Tab** to reach **Clear** and **Do Not Disturb**.

Right-click the clock or search for **Calendar** in Lumen to [open
Calendar](artwork/previews/calendar.png) in its own window.

Open **Control Center** with **Super+S**. Select the arrow on **Power Mode**
to choose a profile supported by your computer. **Keep Awake** temporarily
prevents idle screen blanking and automatic suspend. Manual lock and suspend
still work. Turn it off to resume your usual idle settings. Locking the
screen or signing out also ends Keep Awake.

Select **Clipboard history** in Control Center or press **Ctrl+F9**.
Choose **Enable history** to remember the last 20 distinct
text copies up to 64 KiB each. Select an entry to copy it again. **Clear**
empties the list without changing the current clipboard. History stays in
memory and clears when you lock the screen, disable history or sign out.
Apps can mark copies as sensitive, but unmarked passwords can appear here.

Use **Super+Ctrl+W** to choose a Wi-Fi network or **Super+Ctrl+B** to pair
a Bluetooth device. For a removable drive, the notification lets you mount
it, open it in Files or safely eject it when supported. If other partitions
are mounted, use **Unmount** for the selected volume.

The **Desktop and Dialogs** switch in Appearance controls these desktop
actions, drive notifications and the styling of permission and application
error dialogs. The existing system agents still handle authentication
and the choice to wait for an unresponsive app.

When an app closes unexpectedly, a window offers to open it again and shows
the technical details. The record stays on your computer. Nothing is sent.

| Open | Shortcut | What you can do |
| --- | --- | --- |
| Control Center | **Super+S** | Adjust app volumes, pause playback, change Power Mode or turn on Keep Awake. |
| System Monitor | **Super+Ctrl+T** | Inspect live resource use and find processes by name or PID. |
| Notifications | **Super+M** | Read floating cards, open actions or toggle Do Not Disturb. |
| Workspace overview | **Super+Alt+↑** | Drag windows between workspaces or select one with Tab and move it with Shift+arrow. |
| Window switcher | **Alt+Tab** | Use the arrow keys to navigate live previews on the current workspace. Release Alt to switch or press Escape to cancel. |
| Power | **Super+Escape** | Lock, restart or shut down immediately. Suspend and Log Out ask first. |
| Shortcuts | **Super+K** | Find, change or reset a shortcut for your account. |

Use **Settings → Appearance → Desktop Controls** to turn individual
components on or off. Sign out and back in once after upgrading to load
the updated session. Personal shortcuts can override the new defaults.

### Windows and workspaces

<p align="center">
  <a href="artwork/previews/overview.png"><img src="artwork/previews/overview.png" width="48%" alt="Five live workspace previews with Settings selected in workspace three"></a>
  <a href="artwork/previews/switcher.png"><img src="artwork/previews/switcher.png" width="48%" alt="Alt+Tab showing eight windows in two rows with System Monitor selected"></a>
</p>

A thin border in your accent color follows the [focused window](artwork/previews/windows.png),
whether floating or tiled. It hides in fullscreen and, by default, when maximized.

Open two windows and press **Super+J** to split the screen. Press it
again to rotate the split. **Super+arrow** moves focus. **Super+Shift+arrow**
moves a floating window or swaps neighboring tiles. Add **Ctrl** to move
to the next display. Press **Super+U** to undo a move or **Super+T** to
switch between tiled and floating.

Drag a title bar to an edge or corner to snap, or drop a tile on the center
of another to swap. Drag the gap between tiles to resize them together.
**Settings → Workspaces** lets you preview seven layouts, adjust the gaps
and focus border, and turn on automatic tiling for selected workspaces.
New windows open floating by default.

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
  <a href="artwork/previews/lock.png"><img src="artwork/previews/lock.png" width="48%" alt="split A5 mark above the lock screen clock"></a>
</p>

The power menu opens with **Cancel** focused. **Restart** and **Shut Down**
send the request to GNOME as soon as you choose them, including in Start.
Save your work first. GNOME still checks for apps blocking the request and
handles authorization. A5OS skips GNOME’s routine confirmation by default.
This also applies to logout requests from other apps. Start and the power
menu keep their own **Log Out** confirmation. You can [restore the GNOME
prompt for your account](tests/power/README.md#session-preference).

Open **Super+Escape → [Screensavers](artwork/previews/screensavers.png)** or
press **S** in the power menu. Switch scenes with **←** and **→**.
In **Raid** (MMO), a party dodges dragon attacks and wins treasure under
the A5 guild banner. In **Outpost** (RTS), harvesters bring crystals to
the A5 command center to fund a turret and an airstrike. In **Arena** (FPS),
an A5 blaster takes on drone squadrons and an armored carrier at dusk.
Press **Enter** to start, then move the pointer or press a key to return.

Automatic playback starts after two minutes of inactivity or halfway to
screen blanking, whichever comes first. Clear the checkbox to keep manual
playback only. **Keep Awake**, fullscreen apps and **Blank Screen After →
Never** prevent automatic starts. Reduced motion shows a still frame.
A screensaver leaves the normal lock schedule in place. Press **Super+Ctrl+L**
to lock immediately.

The [volume, microphone and brightness indicators](artwork/previews/osd.png)
show a percentage or mute status. **Super+Mute** cycles audio outputs.

### Everyday apps

Press **Super** and type the name of an app. Settings, Mail, Preview, Editor, Player, Calculator, Disks and System Monitor use [shared GTK controls](https://github.com/a5os-project/a5os-ui/blob/main/README.md) and ship together in [one Rust app package](packages/a5os-apps/build-deb). The [app guide](https://github.com/a5os-project/a5os-apps/blob/main/README.md) covers commands, tests and launch measurements.

<p align="center">
  <a href="artwork/previews/settings.png"><img src="artwork/previews/settings.png" width="48%" alt="Searchable keyboard shortcuts in Settings"></a>
  <a href="artwork/previews/preview.png"><img src="artwork/previews/preview.png" width="48%" alt="Preview showing a PDF with Copy Area and page controls"></a><br>
  <a href="artwork/previews/editor.png"><img src="artwork/previews/editor.png" width="48%" alt="A Markdown draft in Editor with a live word count"></a>
  <a href="artwork/previews/player.png"><img src="artwork/previews/player.png" width="48%" alt="Player showing a timeline preview over a landscape video"></a><br>
  <a href="artwork/previews/calculator.png"><img src="artwork/previews/calculator.png" width="38%" alt="Calculator in dark and light mode with live results"></a>
  <a href="artwork/previews/disks.png"><img src="artwork/previews/disks.png" width="58%" alt="Disks showing a partition map and the space available on a simulated drive"></a><br>
  <a href="artwork/previews/monitor.png"><img src="artwork/previews/monitor.png" width="76%" alt="System Monitor showing CPU activity for 28 logical processors, with performance and efficiency cores labeled"></a>
</p>

| App | Try it |
| --- | --- |
| [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/README.md) | Search all sections with **Ctrl+F**. Edit shortcuts, add keyboard layouts and input methods, pair devices, connect to saved VPNs, manage print jobs or arrange displays. |
| [Mail](https://github.com/a5os-project/a5os-apps/blob/main/mail/README.md) | Read and answer mail from an account in Online Accounts, or open a saved `.eml` file without one. Email links start a draft, and nothing is sent before you confirm it. |
| [Preview](https://github.com/a5os-project/a5os-apps/blob/main/preview/README.md) | Open a photo or PDF, press **Ctrl+C** and drag to copy an area without exporting a file. |
| [Editor](https://github.com/a5os-project/a5os-apps/blob/main/editor/README.md) | Edit plain text, Markdown, code or JSON. Use **Ctrl+F** to find text and **Ctrl+Shift+J** to format JSON. |
| [Player](https://github.com/a5os-project/a5os-apps/blob/main/player/README.md) | Play local video or audio with libmpv. Press **Space** to pause or resume and **P** for compact view. |
| [Calculator](https://github.com/a5os-project/a5os-apps/blob/main/calculator/README.md) | Type `(125+75)*1.25` for a live result. Reuse an earlier calculation from history. |
| [Disks](https://github.com/a5os-project/a5os-apps/blob/main/disks/README.md) | Select a drive to see its partitions, available space and reported health. Open a mounted volume in Files. |
| [Terminal monitor](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md#terminal-monitor) | Run `a5top` or `btop` in Ghostty. Press **/** to filter by name or PID, then **Enter** to see individual threads. |
| [System Monitor](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md) | Press **Ctrl+F** to find a process and [inspect its threads](artwork/previews/monitor-threads.png). Use **Ctrl+M** to open [Mini Monitor](artwork/previews/monitor-mini.png) or **Ctrl+I** to see what’s using memory or blocking sleep. |
| [Files](https://github.com/a5os-project/harbor/blob/main/README.md) | Open a ZIP, 7z, RAR or tar archive from another app. Review its contents before choosing where to extract. |

The session supplies [file associations](packages/a5os-desktop/usr/share/applications/a5os-mimeapps.list) for fresh accounts. Your explicit **Open With** choices and existing dock pins take precedence. Change individual handlers under **Settings → Default Apps**.

Disks handles storage information and removable media. It leaves formatting,
partition editing and unlocking to dedicated tools. A5OS keeps
existing GNOME disk-image tools available and routes the previous Calculator,
Disks and Resources launchers to the A5OS apps.

GNOME Shell requires the `gnome-control-center` package. A5OS redirects its launcher, command and panel requests to the native Settings app. Removing the desktop package restores the original command. See the [Settings guide](https://github.com/a5os-project/a5os-apps/blob/main/settings/README.md) for panel coverage.

### a5snap

Press <kbd>Print Screen</kbd> or search for **a5snap**. A5OS freezes the display under your pointer. Drag to capture an area, click a window to capture its visible portion, or click empty desktop space for the whole display.

<p align="center">
  <img src="artwork/previews/screen-capture.png" width="82%" alt="a5snap editor with a red arrow and rectangle marking the accent colors in Settings">
</p>

| In the picker | Action |
| --- | --- |
| <kbd>Shift</kbd> while finishing a selection | Annotate, crop or redact before saving or copying |
| <kbd>Tab</kbd> then <kbd>Enter</kbd> | Choose a window and capture it |
| <kbd>Ctrl</kbd> + <kbd>A</kbd> | Capture the whole display |
| <kbd>S</kbd> then drag | Select a scrolling area, scroll down slowly and choose **Done** |
| <kbd>Esc</kbd> | Cancel |

By default, a5snap copies the image to the clipboard and saves a PNG in **Pictures → Screenshots**. **Edit** in the notification opens a copy and keeps the original. For sensitive content, hold **Shift** during selection and redact before exporting.

The [a5snap guide](https://github.com/a5os-project/a5snap/blob/main/README.md) covers editor shortcuts, scrolling and how to restore the GNOME picker.

### Lumen and workspaces

Click the **Start** button or tap **Super** to open [Lumen](https://github.com/a5os-project/lumen/blob/main/README.md).
The menu opens as a single list with **Apps** selected. Choose **Apps**
for all applications, dock pins and frequently used apps. Choose **Windows**
to switch windows, or **Files** for file search, recent documents and folders.
**Setup** opens Settings and its individual sections. **System** holds the power
and session controls. The five numbered workspaces remain beside Start.

Type immediately to search apps, windows and actions. Try `do not disturb`
or `touchpad`. Press **Esc** to clear the query and see the list again.
**Frequent** and **Recent** read existing history only when selected and
follow your privacy settings.

| Shortcut | Action |
| --- | --- |
| <kbd>F6</kbd> · <kbd>Shift</kbd> + <kbd>F6</kbd> | Move between search and the layout controls in All Apps or Pinned |
| <kbd>Ctrl</kbd> + <kbd>1</kbd> / <kbd>2</kbd> / <kbd>3</kbd> | Browse All Apps, search Windows or search Files |
| <kbd>Ctrl</kbd> + <kbd>G</kbd> · <kbd>Alt</kbd> + letter | Toggle the optional grid in All Apps or Pinned · Jump by initial in All Apps |
| <kbd>Shift</kbd> + <kbd>F10</kbd> | Open the result’s action menu |
| <kbd>Super</kbd> or <kbd>Super</kbd> + <kbd>Space</kbd> | Open or dismiss the [Lumen Start menu](https://github.com/a5os-project/lumen/blob/main/README.md#start-menu) |
| <kbd>Super</kbd> + <kbd>Alt</kbd> + <kbd>↑</kbd> | Open the workspace overview |
| <kbd>@</kbd> · <kbd>Shift</kbd> + <kbd>Enter</kbd> | Search only open windows · Request a new window for the selected app |
| <kbd>↑</kbd> / <kbd>↓</kbd> · <kbd>Enter</kbd> | Choose and launch a result |
| <kbd>Super</kbd> + <kbd>1</kbd> through <kbd>5</kbd> | Switch directly to a workspace |
| <kbd>Super</kbd> + <kbd>Home</kbd> | Return to workspace one |
| <kbd>Super</kbd> + <kbd>Ctrl</kbd> + <kbd>↑</kbd> | Open GNOME’s window picker |

Try these [quick actions](https://github.com/a5os-project/lumen/blob/main/README.md#quick-actions) after pressing **Super**.

<p align="center">
  <img src="artwork/previews/lumen-start.png" width="80%" alt="Lumen’s single-column Start menu with Apps selected and System at the bottom">
</p>

| Type | Press Enter to |
| --- | --- |
| `42 * 19` or `5 mi to km` | Copy the answer |
| `/invoice` | Open a matching file. Press **Tab** first to show it in Files. |
| `@chromium` | Switch to a matching window across workspaces |
| `bluetooth`, `printers` or `top bar` | Open the relevant Settings section |
| `updates` | Open **Settings → Updates** to check APT packages. Installation requires confirmation. |
| `restart`, `reboot`, `shutdown` or `shut down` | Restart or shut down immediately by default. |
| `log out` or `>docker ps` | Review a logout request or terminal command. **Cancel** is selected first. |
| `clip` | Open saved text. Type `clip:` or `clip:meeting` to enter this mode directly. |

Lumen keeps up to 20 snippets in memory until you clear them or quit.
It only saves text you explicitly choose. Avoid saving secrets.

Right-click an app, long-press it or press **Menu** to pin or unpin it, open a
new window or look it up in Software. You can also drag a result onto the dock. Release it at the insertion marker. Press **Esc** or drop outside the dock to cancel. Lumen stays out of the dock while you search. Show Apps is hidden and Super+A is unassigned. The dock and GNOME Shell release the first five app shortcuts. Workspace switching works independently of Lumen. On a customized account, check `gnome-extensions info lumen@local`. Use `gnome-extensions enable lumen@local` to opt in or `gnome-extensions disable lumen@local` to restore GNOME’s usual Super action and the Activities button.

### Terminal

Ghostty follows the desktop’s light or dark appearance with two Horizon palettes, JetBrains Mono at 12 pt, 14 px padding and 50 MB of scrollback per surface. New tabs and splits inherit the working directory. Run `fastfetch` for system information.

With the stock Ghostty profile and shortcut enabled, A5OS starts Ghostty
after login without creating a window or running a shell. **Super+Return**
opens a new window with a fresh shell. Closing the last window ends
its shell and keeps the application ready until you quit Ghostty or
sign out. See [startup and idle measurements](docs/performance.md#superreturn).

A5OS skips preparation if you change the generated profile, add
`~/.config/ghostty/local.ghostty`, disable the shortcut or choose another
default terminal. The shortcut follows your default terminal.

| Shortcut | Action |
| --- | --- |
| Ctrl+Alt+T or Super+Return | Open the default terminal |
| F12 | Show or hide a separate Ghostty window across the top half of the active monitor. Hiding keeps its shell running |
| Ctrl+Shift+T | Open a tab |
| Ctrl+Shift+D or Ctrl+Shift+E | Split to the right or below |
| Ctrl+R or Ctrl+T | Search Bash history or files with fzf |

Sign out and back in after upgrading for GNOME to load the terminal shortcuts. To give F12 back to applications, run `gsettings set org.a5os.terminal a5os-quick-terminal "[]"`. Restore it with `gsettings reset org.a5os.terminal a5os-quick-terminal`.

GitHub CLI (`gh`) and Hyperfine (`hyperfine`) are available offline. Separate installations take precedence.

Interactive Bash shares up to 100,000 history entries between sessions. A5OS includes [Starship](packages/starship/stage) for the prompt, so the first terminal works offline. A separate Starship installation on your `PATH` takes precedence. The prompt shows the directory, Git changes, active Python environment, SSH host, failures and commands taking at least two seconds. Use `z` to jump to a frequent directory, `ll` and `la` for eza listings, and `bat` for highlighted files. Git uses Delta for diff and show unless a pager is already configured.

The [profile helper](packages/a5os-desktop/usr/share/a5os/terminal.py) runs once per account. It leaves existing Ghostty settings and custom Bash startup files alone. When the file starts with Debian’s stock Bash configuration, it saves a copy at `~/.local/state/a5os/terminal/bashrc.before`, raises the stock history limits and adds a guarded include. To opt in from a custom Bash configuration, source `/usr/share/a5os/terminal/bashrc` in your interactive shell. Add Ghostty overrides to `~/.config/ghostty/local.ghostty` after setup, or replace the generated includes. A personal `~/.config/starship.toml` takes precedence. The GNOME login service skips system accounts and live sessions.

### Files

[Files](https://github.com/a5os-project/harbor/blob/main/README.md) opens folders, reveals items selected in other apps and supplies search results to GNOME Shell. New profiles start in List view. Open **View Options** to switch to Grid. Press **Space** for a quick preview or **F8** to toggle the preview pane. It starts hidden and remembers your choice. Choose **Properties** for details such as folder size.

**Browse Network** lists local shares. Use its three-dot menu to connect to a server. Tailscale devices appear automatically when the local client is connected. Existing folder associations take precedence. Files handles **Show in Folder** and properties. Harbor provides Open, Save and Attach dialogs for apps that use the desktop portal. You can select local files and mounted folders. The document portal manages sandbox access. Apps with their own file pickers retain them. GNOME continues to provide screen sharing and the other GNOME portals.

The desktop has no icons or special Desktop folder. On sign-in, a new account skips creating that folder. Existing Desktop folders and everything in them stay in place as ordinary folders. Open one from Home or bookmark it. A custom XDG Desktop path stays configured.

<p align="center">
  <a href="artwork/previews/files.png"><img src="artwork/previews/files.png" width="48%" alt="Files with the optional preview pane open"></a>
  <a href="https://github.com/a5os-project/harbor/blob/main/docs/properties.png"><img src="https://raw.githubusercontent.com/a5os-project/harbor/main/docs/properties.png" width="48%" alt="Folder properties showing storage and size"></a><br>
  <a href="artwork/previews/chooser.png"><img src="artwork/previews/chooser.png" width="48%" alt="Open File dialog in light mode"></a>
  <a href="artwork/previews/save.png"><img src="artwork/previews/save.png" width="48%" alt="Save dialog in dark mode"></a>
</p>

### Flow

[Flow](https://github.com/andershfranzen/flow-torrent) opens **torrent files and magnet links** by default. Launch Flow from Lumen or open a `.torrent` file from Files. Chromium may ask before handing a magnet link to the desktop.

<p align="center">
  <img src="artwork/previews/flow.png" width="82%" alt="Flow dashboard with live transfer graphs and an empty queue">
</p>

A5OS builds [Flow 0.1.2](https://github.com/andershfranzen/flow-torrent/releases/tag/v0.1.2) from its release commit. The [packaging script](packages/flow-torrent/build-deb) verifies its SHA-256, preserves the binary and licenses and omits the generated MIME cache. Debian rebuilds the shared cache. A5OS provides both associations as desktop defaults. Other accounts keep any saved overrides. Check the handlers with the commands below. Each should print `io.flowtorrent.Flow.desktop`.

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

A5OS installs the [Sculta 0.5.1](https://github.com/wrong-nebula/sculta/releases/tag/v0.5.1) CLI and MCP server by default through `a5os-sculta`. If you already have the upstream `sculta` Debian package, A5OS keeps it in place.

To use Sculta with an MCP client, add a **stdio** server with `/usr/bin/sculta-mcp` as the command and no arguments. The client starts the server on demand. A5OS leaves your client settings unchanged.

### Appearance and system information

Press **Super+Ctrl+Space** or choose **Style → Wallpaper** in Lumen.
Use the arrow keys, scroll or click a side card to preview the Horizon
landscapes, the A5 letter designs and the live wallpapers. Hold **Space**
to hide the cards and see the full picture.
Press **Enter** or click the center card to keep it for the current style.
**Esc** cancels. **Shift+Enter** applies the matching day and dusk pair.
Type to filter by name, or press **Ctrl+O** to open a local image.
Right-click or press **F10** for placement and style options.

All eleven day and dusk pairs ship at 3840 × 2160 and 3440 × 1440. With **Crop**
selected, A5OS automatically uses the wider view on supported ultrawide displays.

**Live** wallpapers show the A5 logo in white on one of twelve moving backgrounds.
Type **live** to see only these. Choose a color set or your own three colors below
the cards, along with the speed and the size of the logo. Set the speed to zero for
a still background. The motion pauses while windows cover the desktop, in Power
Saver, on battery power and when animations are off or reduced. The lock
screen keeps your chosen picture. Pick any picture to turn the live wallpaper off.

The [split A5 mark](packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg) is white in the top bar. The 5 uses your accent color in Welcome, on the lock and unlock screens and in Settings. Before login, boot and sign-in use the default sunset orange. The system name stays **A5OS** in text and screen readers.

Sign-in and desktop unlock use the same centered mark and password field. Sign-in uses a black background and unlock shows the desktop wallpaper. Ordinary startup shows the A5 mark on pure black. Disk unlock and system updates still show their prompts and progress. On supported NVIDIA systems, dracut loads the display driver early so Plymouth can use it.

Horizon uses flat app, file and folder icons and monochrome symbols for actions, devices and status indicators. The desktop and sign-in screen use the A5OS icon theme. Its only inherited theme is hicolor, where applications install their own artwork.

The A5OS pointer is a black arrow with a white outline and a small shadow.
The [cursor generator](packages/a5os-desktop/icons/cursors.py) renders 15 sizes
from 16 to 128 pixels, including animated wait and progress indicators.
The A5OS icon theme covers applications such as Steam, Firefox, Discord,
Spotify, X (the P2 launcher), Blender, OBS Studio, LibreOffice and VS Code.
The [application icon list](packages/a5os-desktop/icons/app-aliases) maps
native and Flatpak icon names to shared artwork. For custom launchers, use
a listed name such as `Icon=google-gemini`, `Icon=notebooklm` or
`Icon=github-copilot`. Launchers that specify an absolute image path bypass
the icon theme. Extensions inside an editor use the editor's own artwork.

A5OS styles GTK 3 and GTK 4 windows using the toolkits’ built-in resources.
Shell uses GNOME’s base styles and the A5OS extensions style the panel, menus,
dialogs and overlays. The A5OS sound theme pairs soft taps for frequent
actions with brighter alerts and rising or falling cues for connections.
It falls back to the freedesktop theme for other events. The [sound generator](artwork/sounds.py)
uses NumPy and FFmpeg to render the original sounds offline.

Personal preferences still take precedence. To restore the A5OS themes
for your account, run

```sh
gsettings reset org.gnome.desktop.interface icon-theme
gsettings reset org.gnome.desktop.interface cursor-theme
gsettings reset org.gnome.desktop.interface gtk-theme
gsettings reset org.gnome.desktop.sound theme-name
```

Horizon pairs midnight windows and graphite menus in dark mode with porcelain
and white in light mode. Choose one of ten accents in **Settings → Appearance**.
A5OS apps use darker shades in light mode and pastel shades in dark mode.
The color updates immediately in Files, the file chooser, Lumen, the dock,
Welcome and a5snap. The A5OS icon theme also colors folders and the
Files tile in Lumen and the dock. Custom folder icons keep their own artwork.
The panel marker and Control Center sliders follow the same palette.
Sunset orange is the default and the fallback for GTK controls without
access to the desktop accent. Apps that supply their own styles can differ.

A5OS uses **Geist 11** for the interface, documents and sign-in screen, Geist
SemiBold for window titles and JetBrains Mono for fixed-width text. The
[session package](packages/a5os-session/fonts/README.md) includes regular
and italic variable fonts. Grayscale antialiasing and unhinted outlines
preserve the shapes of letters at different scales. Personal font settings
still take precedence. Apps can supply their own fonts and rendering.

In A5OS apps, the focused window casts a slightly deeper shadow. Context menus align shortcut hints along the edge, and dialogs use the same spacing and rounded buttons. The desktop still handles permission requests and file access.

**Settings → About** shows the computer model, A5OS release and hardware details. **Settings → Dock** previews all four positions, icon size and opacity. You can also adjust hiding, slide timing and app badges. The desktop hides Debian's wallpaper catalogs and keeps the images.

The login session is **A5OS**. Standard local console prompts show **A5OS Horizon**. The system identifies as `a5os` in `/etc/os-release`, with `ID_LIKE=debian` and the Debian code name, so tools that support Debian derivatives keep working. Package sources and the package vendor stay Debian's.

GRUB shows **A5OS GNU/Linux**, including its advanced and recovery entries. The
desktop package refreshes the generated menu on installation and removal, and
kernel updates reuse the same defaults. Custom distributor names take precedence.
The signed boot files stay under `EFI/debian`, the only directory in which
Debian's signed GRUB looks for its configuration.

In **Settings → Displays**, adjust resolution, refresh rate and scaling. Drag the screens to arrange them, choose a primary display or mirror compatible monitors. Confirm the layout before the countdown ends or the previous layout returns. The **Color** tab manages ICC profiles. Find print queues under **Hardware → Printers**.

In **Settings → Appearance**, choose the multicolor swatch to preview a custom accent. Settings, Calculator, Editor, Disks, Player, Preview and System Monitor use your custom color. Shell and other apps that use the GNOME palette follow the closest preset.

[A5OS Dock](https://github.com/a5os-project/lumen/blob/main/crates/dock/README.md) runs as a Rust and GTK4 app. It starts on the left of the primary display with icons up to 44 px and an 85% opaque background. It hides when a window overlaps it. Move the pointer to that edge to bring it back. Welcome can move it to any edge.

Hover over a running app to see live previews of its windows. A number on the icon shows when there’s more than one. Click a preview to switch to that window, or use its controls to minimize, restore or close it. Scroll over the app icon to cycle through its windows.

Click the icon itself to launch an app, restore its most recent window or minimize the active one. Drag icons to reorder pins. Right-click for **New Window**, **Pin to Dock**, **Unpin from Dock** or **Quit**. Mounted drives, Trash and Show Apps stay out of the dock. A [GNOME Shell bridge](packages/a5os-desktop/usr/share/gnome-shell/extensions/dock@a5os/) handles Wayland placement and window controls. Existing GNOME favorites carry over.

Run `fastfetch` in Ghostty to see the split A5 mark, kernel, desktop, hardware and memory and storage bars. [VERSION](VERSION) tracks the Debian build revision. The desktop package records the release name in `X-A5OS-Release`.

<p align="center">
  <a href="artwork/previews/fastfetch.png"><img src="artwork/previews/fastfetch.png" width="82%" alt="Fastfetch in Ghostty with the Horizon sunset, split A5 mark and resource bars"></a>
</p>

The package links the preset to `/etc/xdg/fastfetch/config.jsonc` if that path is free and preserves personal configurations. To choose a preset explicitly, run one of these commands.

```sh
fastfetch --config /usr/share/fastfetch/presets/a5os.jsonc
# Optional, if you installed Neofetch separately
neofetch --config /usr/share/a5os/neofetch.conf
```

## AI agents on the desktop

A5OS ships no AI model, account or client. Everything here is off until you turn it on.

- **Settings → AI** installs Claude Code or Codex from their publishers, opens their own sign-in and connects them. Every connection has a switch that removes it again.
- **Ask in Lumen.** Tap Super, type `?` and a request, for example `? turn off Bluetooth and open my latest invoice`. Lumen shows what it sends. The client answers with a plan, and nothing runs until you choose **Run**. File names found on your computer are never sent.
- **Top bar.** An icon appears while agents run and counts those waiting for you. View or stop an agent from its menu.
- **Permission dialogs.** A connected client asks before it searches file names, lists windows or opens an app. Revoke access under Settings → AI.
- **Sandboxed workspaces.** `agent-start NAME --sandbox --client claude`, run in a Git project, gives the agent a copy of the project, a private home and only the network hosts it needs. Take the result over with `agent-sandbox export NAME`.

A client that runs outside a sandbox can use your files and session directly. The dialogs guard against mistakes there, not against a hostile program. See [what an agent can reach](docs/design/agents/trust.md).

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

Graphical sessions use private Xvfb displays and D-Bus sessions. The browser helpers use the system Chromium Flatpak, once [you install it](#software-and-flatpak), with sandboxing and a fresh profile. The helpers run as your user, so they can still access your files. A5OS raises low limits for file watches and memory mappings while keeping AppArmor and sudo authentication in place. The viewer uses a private Unix socket with clipboard sharing off. Agent clients and sign-in are opt-in. The helpers enable no network listener, automatic login or telemetry. Run `a5os-agent --help` or read the [workspace guide](packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md) for examples.

## Updates

| What needs updating | Where to check |
| --- | --- |
| Chromium and other Flatpaks | **Software → Updates**. For system installations, run `flatpak update --system`. For personal installations, run `flatpak update --user`. |
| Debian and A5OS packages | **Settings → Updates** or APT. New installations use Stable by default. |
| Device firmware | **Firmware** uses fwupd to check supported devices. Follow the device's power and restart instructions. |

**Settings → Updates → A5OS Channel** offers **Stable**, **Testing** and **Off**. A daily check sends a notification when new A5OS packages are available. Open it to review updates in Settings. Enable **Install A5OS Updates Automatically** for unattended upgrades on the selected channel. Switching channels turns automatic installation off. An update that needs another package waits for your review, and the notification says so. Debian’s security fixes install automatically, without restarting, unless you switch that off on the same page. Other Debian updates are announced daily and wait for you.

**With an APT subscription**, you can preview available A5OS upgrades from a checkout. See the [update guide](docs/updates.md) for channel selection, public key verification and recovery.

```sh
sudo apt-get update
./a5os updates
```

The preview shows installed and candidate versions and simulates the transaction. In **Settings → Updates**, choose **Check for Updates** to refresh configured APT sources. A Horizon release can show **What’s New**, fixes and an estimated download size. Expand **Package Details** to compare versions. Find [installed release notes](docs/updates.md#whats-new-in-a-release) under **What’s New in This Version**. **Install Updates** asks for confirmation and shows progress and restart requirements. You can also use APT directly.

A5OS 0.18 for Ubuntu does not update to this version. Back up and install from the ISO.

**Before each update, A5OS takes a snapshot of the system** if it was installed on Btrfs. See [how to go back](#go-back-to-the-system-before-an-update).

## Recovery

### Go back to the system before an update

If an update broke something, return to the snapshot from before it. This also works when the
desktop does not start. It needs an installation on Btrfs. Older installations use ext4 and
have no snapshots.

1. Restart. When the boot menu appears, press an arrow key within five seconds.
2. Choose **Go back to an earlier system**, then the date and time.
3. Choose **Go back to …**. On an encrypted computer, enter the disk passphrase.

| Goes back | Stays as it is now |
| --- | --- |
| Programs, updates, the kernel and drivers | Files in home folders |
| Settings for the whole computer, **including sudo rules** | Accounts, with their passwords and groups |
| **All files in `/srv`, `/opt`, `/root` and `/var`**, such as databases and the virtual machines in `/var/lib/libvirt` | Saved networks, Bluetooth devices, fingerprints and SSH keys |
| Passwords that Samba, databases and other services keep themselves | Logs and Flatpak apps |

**You can undo it.** The system that you left stays in the same menu as a snapshot, with all
its files. A5OS never deletes that one by itself. If you saved something outside your home
folder since the snapshot, find it in `/.snapshots/NUMBER/root`, for example with
`sudo ls /.snapshots/13/root/srv`. Delete the snapshot when you need nothing from it any more.

Automatic updates pause for seven days, so that the same update does not return at once. Look
for a newer version in **Settings → Updates**.

In a terminal or in [recovery mode](#start-without-the-desktop), use the number from the list.

```sh
sudo a5os-snapshot list
sudo a5os-snapshot restore 12
sudo a5os-snapshot create "Before trying a new driver"
sudo a5os-snapshot keep 12
sudo a5os-snapshot delete 12
```

A5OS deletes old snapshots by itself, but never the newest one, one that you created or kept,
or a system that you left. When the disk is nearly full, `list` shows how much space those take.
On an encrypted computer, the oldest of those can leave the boot menu to make room for new
kernels. `restore` still works with them.
**A snapshot is not a backup.** It is on the same disk and does not contain home folders.
The [snapshot guide](docs/snapshots.md) explains the limits.

### Start without the desktop

**If the screen stays black or the desktop does not start**, use recovery mode. It
starts without the sign-in screen and without the graphics driver.

1. Restart. When the boot menu appears, press an arrow key within five seconds.
2. Choose **Advanced options for A5OS GNU/Linux**, then the first entry that ends in
   **(recovery mode)**. On an encrypted computer, enter the disk passphrase or the
   recovery key.
3. At `login:`, sign in with your own login and password. Then use `sudo` for repairs,
   such as the commands below. There is no root password.
4. Run `sudo systemctl reboot` to start normally again.

A network cable works right away. For Wi-Fi, run
`sudo nmcli --ask device wifi connect "NAME"`. If a kernel update caused the problem,
choose an older kernel in the same menu.

**If the computer stops in emergency mode**, it could not mount a disk. It says that the
root account is locked and offers no shell, because anyone at the keyboard could use
it. Start another system on the computer or the A5OS stick to check that the disk is
still found, and repair it from another Linux system. A new entry in `/etc/fstab` for a
disk that is missing now is a common cause.

### Interrupted installation

If the power fails while A5OS installs beside another system, that system still starts and
its files are unchanged. Half-finished partitions take up the free space, so remove them
before you try again. In the other system, set the disk that you chose in setup. The second
command deletes only partitions named `A5OS` and `A5OS boot`. The third deletes the startup
files only if they belong to an unfinished installation.

```sh
disk=/dev/nvme0n1
for n in $(seq 128); do case "$(sudo sfdisk --part-label $disk $n 2>/dev/null)" in A5OS|"A5OS boot") sudo sfdisk --no-reread --delete $disk $n ;; esac; done
sudo sh -c '[ ! -e /boot/efi/EFI/debian/a5os-setup ] || rm -r /boot/efi/EFI/debian'
sudo sfdisk --list --output Device,Size,Name $disk
```

"Re-reading the partition table failed" is normal while that system uses the disk. The list
must not show A5OS any more. Restart, then start setup again. In Windows, delete the partitions
in Disk Management. As an administrator, run `mountvol S: /S`, then `rmdir /s S:\EFI\debian`.

If the interrupted installation had the disk to itself, start setup again and erase the disk.
Setup asks you to type `ERASE`, because the disk is not empty any more.

### Sign-in and packages

If only sign-in fails, press **Ctrl+Alt+F3**, log in at the console and restore the
sign-in packages. Press **Ctrl+Alt+F7** to try again.

```sh
sudo dpkg --configure -a
sudo apt-get update
sudo apt-get install --reinstall a5os-greeter a5os-session-base a5os-session
/usr/lib/a5os-greeter/session --health
sudo systemctl reset-failed greetd
sudo systemctl restart greetd
```

See the [recovery guide](display-manager/TESTING.md#recovery) if the check
still reports a problem. On an encrypted computer, enter the disk passphrase
or the [recovery key](installer/README.md#recovery-key) first. Nobody can recover
the files without one of them.

To remove just the desktop defaults, review APT’s proposed changes before confirming.

```sh
sudo apt-get remove a5os-desktop
```

This restores Debian's os-release, boot splash, GNOME Settings and wallpaper
catalogs and rebuilds the initrd. A5OS sign-in and its session stay installed, and
you sign in to a plain GNOME desktop. Applications, drivers, dependencies,
personal preferences and a separately configured APT channel remain. To use a
Desktop folder again, run `xdg-user-dirs-update --set DESKTOP "$HOME/Desktop"`.

<details>
<summary><strong>Diagnose missing defaults or an interrupted install</strong></summary>

- **Missing wallpaper, dock or shortcut** · Check that `echo $XDG_CURRENT_DESKTOP` prints `A5OS:GNOME`. After a dock upgrade, sign out and back in and check `gnome-extensions info dock@a5os`. If you see a second dock, disable any personal Dash to Dock extension. Compare a fresh account with your usual account before changing personal settings.
- **Unexpected boot splash** · Run `/usr/bin/python3 -I /usr/share/a5os/splash.py verify`. Check `/etc/plymouth/plymouthd.conf` for another theme and the kernel’s `splash` option.
- **NVIDIA driver not in use** · Open **Settings → About → NVIDIA Driver**. It names the reason and the next step. A new Linux version that the driver does not support yet waits under **Advanced options** in the boot menu, while the previous one keeps starting. To choose yourself, set `GRUB_DEFAULT` in `/etc/default/grub`. The build log is `/var/log/a5os-nvidia-build.log` after a stopped update, or `/var/lib/dkms/nvidia/` otherwise.
- **Browser missing** · A new installation has none. Press **Super+Shift+B** to install Chromium. If that fails, check `flatpak remotes --system --show-disabled`, free space and network access. If the `flathub` remote is missing, restore it with `sudo python3 -I /usr/share/a5os/browser.py remote`.
- **Verification reports a different version** · Compare `./a5os version` with `apt-cache policy a5os-desktop`. Use the source revision matching the installed build.

</details>

## Development

[A5OS Project](https://github.com/a5os-project) maintains this source tree.
The [MIT license](LICENSE) covers original A5OS work to the extent contributors
hold the rights. Third-party code, artwork and packaged software retain their
own licenses and redistribution requirements. See the [security policy](SECURITY.md)
to report sensitive issues privately.

Use the [repository guide](docs/repositories.md) to find the right place for an app, dependency or packaging change. Follow the [development workflow](docs/development.md) to iterate without reinstalling your workstation. Use Rust for new components whenever possible, with C or C++ for platform constraints and a small JavaScript layer for GNOME Shell.

```sh
make quick
make greeter
make windows
make desktop
make candidate
make vm BASE=/absolute/path/to/debian-14.qcow2
```

The last command needs an existing powered-off VM disk. It boots a disposable snapshot and exposes the tested packages read-only. Publishing and installation are separate operations.

Start with the [agent and contributor guide](AGENTS.md) for the architecture, workflows and release process. The [`a5os` command](a5os) builds thirteen packages into `dist/`. The `a5os-desktop` package is architecture-independent. Flow, Sculta, Ghostty and the GNOME portal target amd64 and have independent versions. [Ghostty](docs/updates.md#ghostty-maintenance) is built from source and downloads about 125 MB of pinned inputs into `dist/ghostty` the first time. The [Files](packages/a5os-harbor/build-deb), [Lumen](packages/a5os-lumen/build-deb), [a5snap](packages/a5os-screen-capture/build-deb) and [desktop apps](packages/a5os-apps/build-deb) builders target the build machine’s architecture.

To reuse downloads, point `A5OS_FLOW_SOURCE` at Flow's source archive and `A5OS_SCULTA_DEB` and `A5OS_PORTAL_DEB` at the original packages. Every builder verifies pinned checksums. Follow the [GNOME portal update and source requirements](docs/updates.md#gnome-portal-maintenance). The signed APT archive authenticates releases. Before distributing any binaries, follow the [source and notices procedure](docs/updates.md#source-and-notices).

### Rust sign-in

The [Rust sign-in frontend](display-manager/README.md) uses GTK4 on Wayland
with Cage, greetd and PAM. Run `display-manager/scripts/preview` for an
isolated keyboard test with fictional accounts. `bash display-manager/tests/desktop-vm.sh`
signs in, locks, suspends and recovers in a disposable Debian 14 guest. The
[session base](display-manager/scripts/build-base) provides Debian's desktop
dependencies and the sign-in configuration.


### Run the checks

Two optional checks need KVM. Run `agent-job bash installer/tests/vm.sh "$OUT"` with a finished [image build](installer/README.md#build-the-image) for the [two-disk UEFI test](installer/README.md#check-a-build) and `agent-job bash tests/session-vm.sh dist` to boot the installed desktop, sign in and boot again after removing it.

The [integration checks](tests/debian/README.md) need only rootless Podman and an ordinary user on any Linux host. Session tests run in the same disposable roots with `tests/debian/run`. On machines with `agent-job`, prefix heavy build and test commands with it.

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
| [Integration](tests/check.sh) | Lint and unit tests, repeatable builds, Welcome navigation and saved progress under Xvfb, and an offline install, upgrade and removal that must leave the root as it was |
| [Signed updates](tests/repository.sh) | Invoked by the integration suite with a disposable signing key. Checks promotion, channel metadata, version ordering and rejection of altered packages. |
| [Agent tools](tests/agent-defaults.sh) and [MCP checks](desktop/agent/README.md) | Private desktop input, local viewing, worktree isolation, resource limits and separate MCP screens |
| [Flow](tests/flow-default.sh) | Offline launcher startup and torrent and magnet associations in both fresh and customized profiles |
| [Sculta](tests/sculta-default.sh) | Package contents, checksum rejection, offline CLI and MCP exports, mesh inspection and PNG rendering from `dist/` |
| [File dialogs](tests/file-portal.sh) | Harbor file selection, GTK attachments, cancellation and document access in a private sandbox |
| [Files](tests/harbor-default.sh) | Folder associations, file reveal, D-Bus activation, accessibility and search in a private Wayland session |
| [Desktop apps](tests/apps-default.sh) | Packaged file associations, per-user choices, Settings activation, Editor saves, playback and logout on X11, plus [Wayland frame checks](tests/apps-wayland.sh) |
| [Shell integration](docs/development.md#shell-integration) | The Wayland test exercises the three desktop controls, individual opt-outs, restoration and timed display rollback on two virtual outputs |
| [Start](https://github.com/a5os-project/lumen/blob/main/tests/home.sh) and [result actions](https://github.com/a5os-project/lumen/blob/main/tests/interaction.sh) | Pins, keyboard and pointer access, privacy settings, configured folders, assistive technology and large-text review |
| [Lumen actions](https://github.com/a5os-project/lumen/blob/main/tests/actions.sh) | Calculations, clipboard, file search, Settings routes and confirmation with stand-ins for terminal, update and power commands |
| [a5snap](tests/screen-capture-default.sh) | Print Screen, region, window and display capture, editing, clipboard, scrolling and disabling the integration in a private Wayland session |
| [Lumen](tests/lumen-default.sh) | Pointer and keyboard access to Start, launcher activation, workspace shortcuts, drag-to-pin, all four dock positions, smart hiding, minimize and restore, disabled app grid and extension behavior in a private Wayland session |

The first run downloads the desktop's dependencies and keeps them. The package test itself has no network and simulates an installed Chromium. Test reboot, sign-in and upgrades in a disposable VM before deployment. Check NVIDIA driver loading and Secure Boot on a test system with an NVIDIA GPU.

<details>
<summary><strong>Artwork, packaging and optional setup</strong></summary>

- Browse the [screenshot gallery](artwork/previews/README.md) for the desktop, apps, installer and test conditions. The [capture guide](docs/development.md#refresh-screenshots) covers private sessions, sample data and image review.
- Run `python3 artwork/horizon.py` with NumPy and Pillow to regenerate all three wallpaper pairs at both resolutions and the greeter image. Add `--output dist/artwork` to export JPEGs and lossless PNGs separately without changing the package. Regenerate the boot artwork with `python3 artwork/boot.py` using PyGObject, GdkPixbuf and its SVG loader. The theme links to the prompt graphics of Debian's `plymouth-themes`.
- [GNOME defaults](packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override) ship separately from personal state. The native Files package supplies the executable and launcher. `a5os-desktop` supplies the folder association, FileManager1 activation, dock pin and search defaults.

</details>

## Roadmap

Track future shell replacements and Lumen commands in the [desktop to-do list](TODO.md).

| Stage | Scope |
| --- | --- |
| 1 · Transformation | Versioned packages, installation plans, verification and upgrades |
| 2 · Desktop identity | Day and dusk artwork, icons, typography, dock, sign-in and boot |
| 3 · First run | A5OS Welcome, appearance, hardware setup and account shortcuts |
| 4 · Updates | [Signed APT archive tooling](release.py) for OS packages and [Software](#software-and-flatpak) for Flathub apps |
| 5 · Bootable ISO | [Offline Rust installer](#offline-installer) with a dedicated console boot target. Complete media validation remains open. |
| 6 · Desktop applications | [Shared UI, Settings, Preview, Editor, Player, Calculator and Disks](#everyday-apps), plus archive handling in Files |
| 7 · Desktop shell | [Top bar, Control Center and notifications](#a5os-shell), Lumen actions and desktop customization |
| 8 · Windows and session controls | [Workspace overview, tiling, Alt+Tab, system overlays, power and lock screen](#windows-and-workspaces) |
| 9 · Desktop integration | [System Monitor and a5top](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md), Harbor file dialogs, desktop actions, system prompts, drive notifications, device pairing and native updates |

## Offline installer

The ISO is the way to install A5OS. It can [erase a disk](installer/README.md#try-the-wizard-safely)
or [use free space](installer/README.md#use-free-space) beside another system, and works without a network.
[One command](installer/README.md#build-the-image) builds it from pinned Debian packages.
[Release preparation](docs/updates.md#standard-release-downloads) covers
verifying the ISO. The previews below are for testing.

Run `make installer-preview` in a terminal of at least 60 × 18 characters or [boot the diskless UEFI preview](installer/README.md#diskless-uefi-preview). The wizard takes you through [Disk → Region → Encrypt → Account → Review](artwork/previews/README.md#installer-preview). It uses a fictional disk and never scans or changes physical drives. Use invented account details.

Press **Enter** to accept the regional defaults, or **1**, **2** or **3** to search for a language, keyboard or time zone. On Review the same number keys return to Disk, Region or Account. Going back clears the password. Press **Esc** to go back one step, **Ctrl+C** to cancel or **F10** on Review to finish the preview.

<p align="center">
  <a href="artwork/previews/installer.png"><img src="artwork/previews/installer.png" width="48%" alt="Region step showing the language, keyboard and time zone defaults"></a>
  <a href="artwork/previews/installer-review.png"><img src="artwork/previews/installer-review.png" width="48%" alt="Review step showing the fictional SSD, example account and F10 to finish the preview"></a>
</p>

> [!WARNING]
> On installation media, **F10 on Review erases the entire selected disk** unless you chose [free space](installer/README.md#use-free-space). Review says which of the two will happen. Turn on [disk encryption](installer/README.md#disk-encryption) during setup to protect a laptop. A5OS cannot add it later.

The [Rust engine](installer/src/backend/engine.rs) checks the desktop image and disk identity, writes the filesystem offline, configures the first account and installs Debian's signed UEFI boot files. The build [proves where every package and file came from](installer/README.md#what-goes-in) and rejects anything from Ubuntu.

The [two-disk UEFI test](installer/README.md#check-a-build) covers cancellation, rejection of corrupted media, deployment of a small test filesystem and Secure Boot through GRUB. A [replica of a dual boot PC](installer/README.md#check-a-build) proves that the other system stays identical, even after a power cut. The [full ISO test](installer/README.md#time-a-full-iso) measures the time from F10 through sync and unmount on fresh virtual disks. It can also boot the installed desktop with the ISO detached and sign in to Welcome. Check the ten-second goal separately on each target machine. Follow the [release checklist](TODO.md#installation-and-updates) before distributing media.
