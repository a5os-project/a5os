<h1 align="center">A5OS</h1>

<p align="center">
  <strong>A keyboard-first desktop built on Ubuntu 26.10</strong><br>
  GNOME 51 · Wayland · Release <strong>Horizon</strong>
</p>

<p align="center">
  <a href="#install-a5os">Install</a> ·
  <a href="#first-login">First login</a> ·
  <a href="#desktop-tour">Desktop tour</a> ·
  <a href="#screen-capture">Screen Capture</a> ·
  <a href="#agent-tools">Agent tools</a> ·
  <a href="#updates">Updates</a> ·
  <a href="#recovery">Recovery</a> ·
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
  <a href="artwork/previews/unlock.png">Unlock prompt</a>
</p>

Press **Super** to launch an app, switch to your third workspace with **Super+3**, or choose **Show in Folder** to reveal a download in Harbor. A5OS brings those shortcuts, a native setup assistant and a matching desktop, login screen and boot splash to the Ubuntu GNOME session.

**Project status** · This is an experimental, source-built desktop for an installed Ubuntu system. The bootable ISO is planned. Ubuntu supplies the kernel, firmware, drivers, system identity and security updates. A5OS ships its own desktop and applications as Debian packages.

## Install A5OS

> [!WARNING]
> **Start with a disposable Ubuntu Desktop 26.10 VM and take a snapshot.** Applying A5OS changes the system for all users. It replaces Ubuntu Dock, changes boot and login defaults, installs Chromium Snap, sets Flow as the default BitTorrent client and **removes Firefox**. On supported NVIDIA systems it can also install proprietary graphics drivers. Back up browser data separately. Completed steps remain in place if a later step fails.

Use the standard **Ubuntu** session with GNOME 51, a running snapd, a network connection, sudo access and Ubuntu’s **main** and **universe** repositories enabled. For NVIDIA graphics, enable Ubuntu’s **restricted** component before refreshing package indexes. The transformation checks for Ubuntu 26.10 (`stonking`) and `ubuntu-session`. The current build requires **amd64** because the pinned Flow and Sculta packages target this architecture.

### 1. What gets installed

Every A5OS installation includes the desktop and development tools. The [desktop package](packages/a5os-desktop/control.in) lists the full set of dependencies.

| Area | Included by default |
| --- | --- |
| Desktop | A5OS Welcome, Harbor, Lumen, Screen Capture, Flow, Dash to Dock, Chromium, Fastfetch, wallpapers, icons, fonts, login and boot artwork |
| Development | Git, Git LFS, GitHub CLI, Lazygit, C/C++ compilers, CMake, Clang, Python, Node.js, Go, Rust and Cargo |
| Containers and automation | Rootless Podman tooling, Buildah, Podman Compose, ShellCheck, [Sculta for headless 3D modeling](#sculta) and [agent tools](#agent-tools) |
| Data and media | SQLite, PostgreSQL and Redis clients, FFmpeg, ImageMagick, Poppler and Tesseract OCR |

### 2. Install build tools and get the source

Open Terminal as your regular desktop user. The build uses the checked-in Cargo lockfiles for Rust dependencies and downloads pinned Flow and Sculta releases from GitHub. It checks each upstream package against its SHA-256 digest before unpacking it.

```sh
sudo apt-get update
sudo apt-get install git curl ca-certificates build-essential dpkg-dev desktop-file-utils \
  cargo rustc pkg-config libgtk-4-dev libadwaita-1-dev \
  python3-apt python3-gi ubuntu-drivers-common plymouth-theme-spinner snapd gnupg gpgv

git clone https://github.com/andershfranzen/a5os.git
cd a5os
```

### 3. Build and review the plan

```sh
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
./a5os plan
```

Review the desktop defaults, browser changes and APT simulation. Allow extra disk space for the development tools. APT shows the download size and disk space required before you confirm installation. The plan reads the current package indexes and uses `ubuntu-drivers-common` to check graphics hardware. It leaves installed packages and user settings alone.

#### NVIDIA graphics

`./a5os plan` checks the running machine for NVIDIA PCI display and 3D controllers and previews the driver choice. A5OS keeps a working NVIDIA driver. If one is needed, `./a5os apply` automatically installs Ubuntu’s recommended non-free NVIDIA desktop driver from **restricted**, preferring signed modules that match the kernel. A package ending in `-open` uses open kernel modules and still includes proprietary user-space components.

If Ubuntu has no recommendation or the GPU is unsupported, A5OS warns you and leaves the driver unchanged. On machines without NVIDIA graphics, A5OS makes no automatic driver changes.

### 4. Apply and sign back in

Close Firefox in every session. Run the following **without prefixing the script with sudo**. It requests privileges for system changes and sets browser, torrent and magnet associations for the account that launched it.

```sh
./a5os apply
```

The installer verifies the result automatically. When it finishes, start a new desktop session to open Welcome.

- **New NVIDIA driver installed** · Reboot to load the driver. With Secure Boot enabled, Ubuntu may ask you to set a one-time password for a Machine Owner Key (MOK) during installation. If prompted on reboot, choose **Enroll MOK**, confirm the enrollment with that password and reboot again.
- **No driver change** · Sign out and back in, or reboot to see the boot splash and login screen.

To check the installation again, including NVIDIA driver status, use the checkout matching the installed package version.

```sh
./a5os verify
fastfetch
```

<details>
<summary><strong>What changes during installation?</strong></summary>

- APT installs A5OS and its dependencies with `--no-remove`. The script rejects downgrades of the desktop, Harbor and Lumen and keeps a newer installed Flow. The [agent tools](#agent-tools) include system-wide limits.
- The [browser helper](packages/a5os-desktop/usr/share/a5os/browser.py) checks Chromium’s launcher and its HTTP, HTTPS, HTML and XHTML defaults for new profiles. It also updates the invoking user’s browser associations and replaces Firefox dock pins. Other users keep their personal settings.
- If Firefox Snap is installed, `snap save firefox` must succeed before the helper removes either Firefox package. The separate removal step uses `dpkg --remove firefox` and `snap remove firefox` as applicable. The snapshot covers Snap data only. Browser profiles do not migrate to Chromium.
- The [desktop package](packages/a5os-desktop/) installs GNOME defaults for the Ubuntu session and GDM. Existing personal settings can override them. A fresh account shows the full baseline.
- The [dock helper](packages/a5os-desktop/usr/share/a5os/dock.py) moves Ubuntu Dock out of GNOME’s extension paths with `dpkg-divert`. Ubuntu bundles it with other required extensions. The originals stay under `/usr/share/a5os/stock` for offline restoration. Package triggers handle Ubuntu updates.
- Plymouth registers the A5OS theme at priority 120 and requests an initramfs update. A previous manual theme choice takes precedence.

</details>

## First login

<p align="center">
  <img src="artwork/previews/welcome.png" width="78%" alt="A5OS Welcome with Get started and Skip setup buttons">
</p>

Welcome opens after GNOME initial setup for each Ubuntu desktop account. It skips system accounts and live media. You can close it at any step and resume later.

| Step | What you can do |
| --- | --- |
| [Appearance](artwork/previews/appearance.png) | Choose light or dark mode, reposition the dock and apply the day and dusk wallpapers. |
| [Hardware](artwork/previews/hardware.png) | Open display, network and update tools. Use **Additional drivers** to review optional recommendations for other devices. NVIDIA setup needs no separate Welcome step. |
| [Accounts](artwork/previews/accounts.png) | Sign in through Settings and installed apps. Credentials stay in those tools. |
| [Finish](artwork/previews/finish.png) | Review your appearance and dock position. |

**Skip setup** and **Finish setup** stop automatic launches. Search for **A5OS Welcome** to return at any time. The current page lives in `$XDG_STATE_HOME/a5os/welcome`, normally `~/.local/state/a5os/welcome`.

## Desktop tour

### Screen Capture

Press <kbd>Print Screen</kbd> or choose **Take Screenshot** in Quick Settings. A5OS freezes the display under your pointer. Drag to capture an area, click a window to capture its visible portion, or click empty desktop space for the whole display.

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
| <kbd>Super</kbd> | Open Lumen and type an app name or window title |
| <kbd>@</kbd> · <kbd>Shift</kbd> + <kbd>Enter</kbd> | Search only open windows · Request a new window for the selected app |
| <kbd>↑</kbd> / <kbd>↓</kbd> · <kbd>Enter</kbd> | Choose and launch a result |
| <kbd>Super</kbd> + <kbd>1</kbd> through <kbd>5</kbd> | Switch directly to a workspace |
| <kbd>Super</kbd> + <kbd>Home</kbd> | Return to workspace one |
| <kbd>Super</kbd> + <kbd>A</kbd> | Open GNOME’s app grid |

The dock and GNOME Shell release the first five app shortcuts. Workspace switching works independently of Lumen. On a customized account, check `gnome-extensions info lumen@local`. Use `gnome-extensions enable lumen@local` to opt in or `gnome-extensions disable lumen@local` to restore GNOME’s usual Super action.

### Harbor

[Harbor](harbor/README.md) opens folders, reveals selected files from other apps and supplies search results to GNOME Shell. It supports tabs, previews, batch renaming, archives and network locations through GIO. Existing folder associations take precedence. GNOME Files can stay installed.

| [Browse files](harbor/docs/grid.png) | [Filter a search](harbor/docs/search.png) |
| --- | --- |
| ![Harbor in grid view](harbor/docs/grid.png) | ![Harbor search controls](harbor/docs/search.png) |

### Flow

[Flow](https://github.com/andershfranzen/flow-torrent) opens **torrent files and magnet links** by default. Launch Flow from Lumen or open a `.torrent` file from Harbor. Chromium may ask before handing a magnet link to the desktop.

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

The 4K wallpapers follow light and dark mode. GDM uses a softened dusk scene. The interface pairs Lato with Ubuntu Sans Mono and uses custom application and folder icons with Yaru and Adwaita fallbacks. The login screen and Plymouth share the text-only [A5OS wordmark](packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg).

[Dash to Dock 111](packages/a5os-desktop/vendor/README.md) sits on the left with 44 px maximum icons, 85% fixed opacity, intelligent hiding across all windows and click to minimize. Mounted drives and Trash stay off the dock. A user-installed copy of the extension may override the system copy.

A5OS installs **Fastfetch** by default. The A5OS preset shows the release name **Horizon**, Ubuntu base and hardware. The desktop package also records the release name in `X-A5OS-Release`. [VERSION](VERSION) tracks Debian build revisions separately. The package links the preset to `/etc/xdg/fastfetch/config.jsonc` if that path is free and preserves personal configurations. To choose a preset explicitly, run one of these commands.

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
| Capture a browser screenshot | `agent-browser URL` |
| Check system limits and disk use | `agent-doctor`, `agent-clean` |

Graphical sessions use private Xvfb displays and D-Bus sessions. Each browser capture gets a fresh Chromium profile. The helpers run as your user, so they can still access your files. A5OS raises low limits for file watches and memory mappings while keeping AppArmor and sudo authentication in place. They never enable automatic login, remote control or telemetry. Run `a5os-agent --help` or read the [workspace guide](packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md) for examples.

## Updates

**Upgrading from an earlier release?** Starting with 0.8.0, upgrading `a5os-desktop` also installs the development tools and Sculta. If you use an older APT channel configuration, [regenerate the source](docs/updates.md#upgrading-from-an-earlier-release) before upgrading so APT can find `a5os-sculta`. The old `a5os-workstation` package can stay installed.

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

The preview shows installed and candidate versions and simulates the transaction. Apply reviewed updates through APT or Ubuntu’s Software Updater. Ubuntu 26.10 is an interim release with support scheduled to end **15 July 2027**. Check base-release compatibility before upgrading Ubuntu.

## Recovery

**For a complete rollback**, restore the VM snapshot. To remove the desktop defaults, review APT’s proposed changes before confirming.

```sh
sudo apt-get remove a5os-desktop
```

Removing `a5os-desktop` restores the Ubuntu Dock files, unregisters the Plymouth theme and requests an initramfs update. APT also removes the legacy `a5os-workstation` package if present. Installed applications, graphics drivers, dependencies, personal preferences, browser and torrent associations and any separately configured APT channel may remain. Sign out and back in or reboot.

<details>
<summary><strong>Restore a Firefox Snap snapshot</strong></summary>

Find the saved set number and reinstall the Snap.

```sh
sudo snap saved
sudo snap install firefox
```

Keep Firefox closed. Replace `ID` with the saved set number and run `sudo snap restore ID firefox`. Choose your preferred browser again in Settings. Restore any data from a non-Snap profile using your separate backup.

</details>

<details>
<summary><strong>Diagnose missing defaults or an interrupted install</strong></summary>

- **Missing wallpaper, dock or shortcut** · Verify you selected the Ubuntu session at login. Compare a fresh account with your usual account before changing personal settings.
- **Unexpected boot splash** · Run `update-alternatives --query default.plymouth`. Check the selected theme and the kernel’s `splash` option.
- **NVIDIA driver warning** · Check that Ubuntu’s **restricted** component is enabled, refresh the indexes with `sudo apt-get update` and review `./a5os plan`. After a driver installation, complete any Secure Boot enrollment and reboot before checking `./a5os verify` and `nvidia-smi`.
- **Browser step failed** · Check `snap list`, `sudo snap saved`, free space and network access. Close Firefox, resolve the reported error and rerun `apply`.
- **Verification reports a different version** · Compare `./a5os version` with `apt-cache policy a5os-desktop`. Use the source revision matching the installed build.

</details>

## Development

Start with the [agent and contributor guide](AGENTS.md) for the architecture, workflows and release process. The [transformation script](a5os) builds six packages into `dist/`. The `a5os-desktop` package is architecture-independent. Flow and Sculta target amd64 and each has its own version. The [Harbor](harbor/scripts/build-deb), [Lumen](lumen/scripts/build-deb) and [Screen Capture](screen-capture/scripts/build-deb) builders target the build machine’s architecture.

`plan` and `apply` rebuild the desktop package. They reuse matching native packages after checking their local SHA-256 sums, or build them when missing. Run `./a5os build` after changing a native app.

To reuse downloaded releases, point `A5OS_FLOW_DEB` and `A5OS_SCULTA_DEB` at the absolute paths of the original upstream debs. Both [Flow](packages/flow-torrent/build-deb) and [Sculta](packages/sculta/build-deb) still verify the pinned checksums. The signed APT archive authenticates releases. Before distributing Sculta binaries, follow the [GPL corresponding source guidance](docs/updates.md#sculta-source-distribution).

### Run the checks

Use a clean Ubuntu 26.10 Desktop environment with the build dependencies above, ShellCheck, rootless Podman, Xvfb, xauth, PyGObject, GTK 4, libadwaita, GNOME Shell 51, AT-SPI and GnuPG. Run as an ordinary user. On machines with `agent-job`, prefix heavy build and test commands with it.

```sh
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
bash tests/check.sh
bash tests/flow-default.sh
bash tests/sculta-default.sh
bash tests/harbor-default.sh
bash tests/lumen-default.sh
bash tests/screen-capture-default.sh
```

| Check | Coverage |
| --- | --- |
| [Integration](tests/check.sh) | Installation plan, repeatable builds, Welcome navigation and saved progress under Xvfb, package install and removal, browser backup failure, dock restoration and Plymouth selection |
| [Signed updates](tests/repository.sh) | Invoked by the integration suite with a disposable signing key. Checks promotion, channel metadata, version ordering and rejection of altered packages. |
| [Agent tools](tests/agent-defaults.sh) | Private desktop input, worktree isolation, resource settings and limits, also run during integration |
| [Flow](tests/flow-default.sh) | Offline launcher startup and torrent and magnet associations in both fresh and customized profiles |
| [Sculta](tests/sculta-default.sh) | Package contents, checksum rejection, offline GLB export, mesh inspection and PNG rendering from `dist/` |
| [Harbor](tests/harbor-default.sh) | Folder associations, file reveal, D-Bus activation, accessibility and search in a private Wayland session |
| [Screen Capture](tests/screen-capture-default.sh) | Print Screen, region, window and display capture, editing, clipboard, scrolling and disabling the integration in a private Wayland session |
| [Lumen](tests/lumen-default.sh) | Launcher activation, workspace shortcuts, app grid and extension behavior in a private Wayland session |

The integration suite expects the [desktop and development dependencies](packages/a5os-desktop/control.in) to be available locally. Include Git, ripgrep, fd-find, tmux, Xvfb, xauth, xdotool, Openbox, ImageMagick, dbus-daemon and xdg-utils for the agent and graphical tests. It may download `fastfetch`, `libyyjson0` and `wl-clipboard` before entering the network-disabled package test. It uses private package state and simulates snapd. Test real Snap changes, reboot, sign-in and upgrades in a disposable VM before deployment. Check NVIDIA driver loading and Secure Boot on a test system with an NVIDIA GPU.

<details>
<summary><strong>Artwork, packaging and optional setup</strong></summary>

- The desktop screenshots come from an isolated GNOME 51 session. The boot captures use Ubuntu’s kernel and Plymouth in QEMU. The unlock prompt is a rendering test with an empty field and no attached encrypted volume.
- Regenerate artwork with `python3 artwork/horizon.py` and `python3 artwork/boot.py`. These use NumPy, Pillow, PyGObject, GdkPixbuf and its SVG loader. The build copies six prompt graphics and the copyright notice from `plymouth-theme-spinner`. Use the same spinner version for comparable checksums.
- [GNOME defaults](packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override) ship separately from personal state. Harbor’s native package supplies the executable and launcher. `a5os-desktop` supplies the folder association, FileManager1 activation, dock pin and search defaults.
- The optional [P2 installer](p2-setup.sh) can change personal settings, download vendor software and set machine-wide policy. Inspect `bash p2-setup.sh --list` and preview selected components with `bash p2-setup.sh --dry-run files accounts`. Keep it out of unattended image builds.

</details>

## Roadmap

| Stage | Scope |
| --- | --- |
| 1 · Transformation | Versioned packages, installation plans, verification and upgrades |
| 2 · Desktop identity | Day and dusk artwork, icons, typography, dock, sign-in and boot |
| 3 · First run | A5OS Welcome, appearance, hardware setup and account shortcuts |
| 4 · Updates | [Signed APT archive tooling](release.py), testing and stable channels, version management |
| 5 · Bootable ISO | Planned live desktop and graphical installer using the same packages |

The next step toward install media is to validate an official Ubuntu base and record its digest, package sources and resolved versions. Distribution also needs a production archive, maintainer details and a review of licenses and branding. An automated install should trust the signed archive and install `a5os-desktop` with all its dependencies. Direct package installation bypasses the script’s Ubuntu release, browser and GPU checks. Handle the Chromium seed and Firefox removal explicitly and run NVIDIA detection on the installed target. Validate live and installed systems across UEFI, Secure Boot, storage, networking and updates.
