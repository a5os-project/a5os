# Working on A5OS

A5OS turns a clean Ubuntu Desktop installation into a consistent desktop for
everyday use, software development and agent workflows. A user should be able
to transform a machine today, receive signed updates and eventually install
from an ISO that delivers the same experience. Keep **one set of packages**
shared by the transformation, the update archive and future installation media.

Read [the installation guide](README.md) for user-facing behavior and
[the update guide](docs/updates.md) before touching release infrastructure.
This file explains the design decisions and how to verify changes. It grants
no access to a user's machine, accounts, repository or signing keys.

## Project scope

The current base is **Ubuntu Desktop 26.10, Stonking Stingray**, with the
Ubuntu GNOME 51 session. Ubuntu supplies the kernel, firmware, bootloader,
installer, base identity, security updates and release upgrades. Preserve
Ubuntu's package sources and `/etc/os-release`. A5OS owns its packages,
applications, desktop defaults, branding, first-run flow and update channels.

| Stage | Deliverable | What to preserve |
| --- | --- | --- |
| 1. Transformation | [`a5os`](a5os) and Debian packages | A dry run, repeatable installation, upgrade checks and removal |
| 2. Desktop identity | GNOME defaults, original art, GDM and Plymouth | A coherent experience for fresh accounts, editable by each user |
| 3. First run | A5OS Welcome | Per-user progress, appearance, optional driver review and sign-in through the relevant app |
| 4. Updates | [`release.py`](release.py) and signed APT channels | Immutable package versions and promotion of the exact tested artifacts |
| 5. Installation media | [Rust console installer](installer/README.md) | Boot directly into the wizard and validate the installed desktop separately |
| 6. Applications | [Shared Rust GTK workspace](apps/Cargo.toml) and Harbor archive handling | Desktop IDs, per-user handlers, file integrity and explicit extraction |
| 7. Desktop shell | [Top bar, Control Center and notification calendar](docs/development.md#shell-integration) | Keyboard access, individual opt-outs, tray privacy and restoration |
| 8. Windows and session controls | [Shortcuts](docs/shortcuts.md), overview, tiling, Alt+Tab, system overlays, power and lock | Workspace isolation, safe cancellation, device policy and native authentication |
| 9. Desktop integration | System Monitor, file and system dialogs, Bluetooth, Wi-Fi, removable media and Updates | Portal grants, system authorization, device policy and explicit confirmation |

Report local archive builds, public hosting and installable media separately.
Describe only what is actually deployed and tested.

## Engineering principles

Each app should make a specific everyday task easier. Start with one action
that saves a user steps, such as copying a PDF region directly from Preview.
Keep the main view simple, make shortcuts discoverable and leave advanced
controls out of the way until needed. Avoid extra services or background
work for features that only run on demand. Check empty, error, cancellation
and recovery paths before adding more controls.

For performance, keep the UI thread free during file operations, decoding,
formatting and service calls. Bound memory and concurrency, avoid polling
when event notifications are available and measure with real inputs. Report
the operation timed, test conditions and any limitations. During parallel
UI work, share an early capture from an isolated session, then show the
working interaction and the result of its checks as they become available.

Build new applications, services and performance-sensitive logic in Rust whenever
possible. Use C or C++ when required by platform constraints. Keep GNOME Shell
and GDM integration in small GJS modules, and use existing packaging and test
tools for their native tasks. Keep shell callbacks nonblocking. Measure startup,
input latency, steady CPU and memory in release builds. Record the test hardware,
display scale and cold and warm runs before claiming a performance improvement.

[The development workflow](docs/development.md) covers the test loop. Use
`make quick` for focused changes, `make desktop` for the packaged session and
`make candidate` to validate and retain a complete versioned package set.
Use `make vm BASE=/path/to/ubuntu.qcow2` for disposable UEFI boots. An ISO
rebuild is unnecessary for normal desktop iteration.

## Start a task

1. Inspect the working directory, branch and existing edits. Use
   `git status --short --branch` and `git diff` where available. Inspect the
   relevant package manifests and tests before deciding where to edit.
2. The public checkout includes Harbor source under `harbor/`. A development
   workspace can have a separate Git checkout there. Compare
   `git rev-parse --show-toplevel` and `git -C harbor rev-parse --show-toplevel`.
   Inspect and commit changes within the repository that owns each file.
   Preserve that boundary when preparing a public source snapshot. A gitlink
   pointing to a private or unavailable repository breaks fresh builds.
3. For concurrent work, use a dedicated worktree when the repository supports
   it. On a workstation with `agent-worktree`, use a unique short name and
   the path it prints. A new worktree starts at HEAD and excludes uncommitted
   changes. Agree which files each task owns. Preserve other people's work,
   branches, worktrees, sessions and build artifacts.
4. Work as an ordinary user. Use `agent-job` for intensive commands when
   available, e.g. `agent-job bash tests/check.sh`. The standard commands below
   also work directly. Keep test services on loopback. Clean up only the
   temporary files, processes and containers you created.

### Protect the development machine

Think of the checkout, a running target and a release machine as different
environments. A change to this repository does not imply authorization to
install it on the machine editing it.

- Use isolated tests or a snapshot of a disposable Ubuntu Desktop VM for
  system changes. `./a5os apply` can install packages, change the boot splash,
  replace the dock, set browser associations, remove Firefox and install
  NVIDIA drivers and kernel modules on supported hardware.
  `./a5os channel ... --apply` changes the system's APT configuration.
- Never run package maintainer scripts directly for a smoke test. They act
  on absolute system paths. Use the rootless package test described below.
- Test UI changes with a temporary home, private D-Bus session, isolated
  display and separate XDG state. Use memory or temporary keyfile GSettings.
  Keep the human session, clipboard, browser profile and personal accounts
  out of tests. Use a fresh sandboxed Chromium profile when a browser is
  needed. Do not copy a configured home directory into a package or image.
- Keep secrets out of source, logs, screenshots, package payloads and
  artifacts. Real credentials belong in the application's sign-in process.
  Keep production signing material outside the checkout and archive tree.
- The standalone [P2 workstation installer](p2-setup.sh) is optional. Its
  personal setup, vendor downloads and policy changes do not belong in
  unattended builds or maintainer scripts.

## Agent tools on an installed system

A5OS includes the agent helpers by default. The dispatcher lives at
`/usr/bin/a5os-agent`. Check `type -a agent-job agent-browser` before
debugging an installed system. A previous P2 setup can put personal
launchers earlier on `PATH`. Preserve those files and invoke the packaged
commands under `/usr/bin` explicitly when testing the system versions.

| Need | Command |
| --- | --- |
| Limit a heavy job | `agent-job COMMAND [ARGS...]` |
| Keep a long job awake | `agent-job agent-run COMMAND [ARGS...]` |
| Work on a separate branch | `agent-worktree NAME` inside the owning repository |
| Keep a terminal or isolated graphical session | `agent-start NAME --detach` or `agent-desktop NAME --detach` |
| Inspect or resume your session | `agent-list`, `agent-status`, `agent-attach NAME` |
| Capture or test a local web page | `agent-browser URL` with a loopback URL or `agent-playwright TEST.py` |
| Inspect your own virtual desktop | `agent-screen NAME windows`, `agent-screen NAME screenshot` |
| Read local usage and client setup | `agent-guide`, `agent-tools` |
| Check storage, file watches and workstation health | `agent-clean` and `agent-doctor` |
| Finish your session | `agent-stop NAME` |

The dispatcher in `packages/a5os-desktop/usr/bin/a5os-agent` uses the
`a5osagents.slice` user slice for shared resource limits. A persistent
workspace runs in its own systemd user unit and tmux session. Inspect a
detached session with `tmux -L a5os-NAME capture-pane -pt work`, substituting
your unique name. The private D-Bus session and XDG directories isolate app
state. Processes still run with the user's filesystem permissions.

`agent-desktop` supplies Xvfb and Openbox. `agent-browser` uses headless
Chromium with a fresh profile and prints a PNG path under `~/Agents/screenshots`.
Keep the Chromium sandbox enabled. A screenshot alone cannot verify an
interaction. Exercise the affected controls, then inspect the output. Use
the native GNOME tests for GTK and Shell behavior.

The [MCP bridge](apps/agent/README.md) allocates one disposable desktop per
stdio connection on first use. Check two connections and teardown when
changing it. The human can use `agent-view NAME` locally. Keep input opt-in
and the viewer on a private Unix socket with clipboard transfer disabled.
Use `tests/agent-view.sh` through the agent defaults test on a second Xvfb
display. Keep client installations and updates explicit and per account.

The boot service runs `agent-limits.py` to raise low inotify and virtual
memory map limits. Preserve higher existing values. Test changes with a
temporary directory passed to `apply_minimums` or a disposable target. Keep
the helpers local and user-controlled. They require no blanket passwordless
sudo, relaxed AppArmor profiles, automatic login, remote control service or
telemetry.

## Where changes belong

| Area | Source and responsibility |
| --- | --- |
| Transformation | [`a5os`](a5os) dispatches commands, checks the target, assembles packages, calls APT and verifies installed files |
| Desktop and development tools | [`packages/a5os-desktop/control.in`](packages/a5os-desktop/control.in) declares the desktop, compilers, runtimes, CLI tools and rootless container dependencies. Its adjacent `usr/` tree mirrors installed system paths |
| Harbor | [`harbor/`](harbor/README.md) contains the file manager, search provider and desktop integration. Its Debian builder is `harbor/scripts/build-deb` |
| Lumen | [`lumen/`](lumen/README.md) contains the Rust launcher and GNOME extension. `lumen/scripts/build-deb` supplies the launcher, service, extension and enablement default |
| A5OS Dock | [Rust GTK4 client](lumen/crates/dock/README.md) in `a5os-lumen` and [Wayland bridge](packages/a5os-desktop/usr/share/gnome-shell/extensions/dock@a5os/) in `a5os-desktop` |
| Flow | [Debian builder](packages/flow-torrent/build-deb), [upstream packaging version](packages/flow-torrent/VERSION) and [association helper](packages/a5os-desktop/usr/share/a5os/flow.py) |
| Desktop apps | [Shared controls](apps/ui/README.md), [Settings](apps/settings/README.md), [Preview](apps/preview/README.md), [Editor](apps/editor/README.md), [Player](apps/player/README.md), [Calculator](apps/calculator/README.md), [Disks](apps/disks/README.md) and [System Monitor](apps/monitor/README.md) ship through [one builder](apps/scripts/build-deb) |
| Screen Capture | [Capture and editor](screen-capture/README.md) include the Rust app and GNOME Shell extension for the Ubuntu session |
| Sculta | [CLI builder](packages/sculta/build-deb), [independent Debian version](packages/sculta/VERSION), [copyright and source information](packages/sculta/copyright) and [CLI test](tests/sculta-default.sh) |
| Agent workspaces | [Dispatcher](packages/a5os-desktop/usr/bin/a5os-agent), [boot limits](packages/a5os-desktop/usr/share/a5os/agent-limits.py) and [installed guide](packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md) |
| First run | [`welcome.py`](packages/a5os-desktop/usr/share/a5os/welcome/welcome.py), adjacent `style.css`, `org.a5os.Welcome.desktop` and the [systemd user unit](packages/a5os-desktop/usr/lib/systemd/user/a5os-welcome.service) |
| Console installer | [Rust wizard, media guards and Subiquity integration](installer/README.md) |
| Sign-in | [Rust greeter, greetd configuration and isolated tests](display-manager/README.md) |
| GNOME and GDM | [`90_a5os.gschema.override`](packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override) and [`check-defaults.py`](check-defaults.py) |
| Lifecycle | [`postinst`](packages/a5os-desktop/postinst), [`prerm`](packages/a5os-desktop/prerm), [`triggers`](packages/a5os-desktop/triggers) and [`dock.py`](packages/a5os-desktop/usr/share/a5os/dock.py) |
| Package cleanup | [`cleanup.py`](packages/a5os-desktop/usr/share/a5os/cleanup.py) shares the named purge list between the transformation and installer. Exercise [its tests](tests/cleanup.py) and the offline package transaction |
| Browser | [`browser.py`](packages/a5os-desktop/usr/share/a5os/browser.py) and [Ubuntu MIME defaults](packages/a5os-desktop/usr/share/ubuntu/applications/ubuntu-mimeapps.list) |
| Release | [`VERSION`](VERSION), [`release.py`](release.py), the package builders and [repository tests](tests/repository.sh) |

Keep a single installation path. Every build ships `a5os-desktop`,
`a5os-harbor`, `a5os-lumen`, `a5os-screen-capture`, `a5os-apps`, `a5os-greeter`,
`a5os-session-base`, `flow-torrent`, `a5os-sculta` and `xdg-desktop-portal-gnome`. The first seven use [`VERSION`](VERSION). Flow, Sculta and the GNOME portal each have an independent
package version. Declare the common desktop and development dependencies
in `a5os-desktop`. Keep installation commands free of profile arguments.

The legacy `a5os-workstation` metapackage can remain installed on older
machines. Test upgrades with and without it. Verify the upgraded desktop
keeps the tools installed when the old metapackage is removed. See the
[migration guide](docs/updates.md#upgrading-from-an-earlier-release).

### Packaging rules

- Use Bash for the CLI, POSIX shell for Debian maintainer scripts, the
  system Python for Ubuntu APIs and the checked-in Cargo lockfiles for Rust.
  `/usr/bin/python3 -I` isolates packaged Python entry points from user modules.
  `python3-apt` provides `apt_pkg`. PyGObject supplies GTK and GIO bindings.
- Keep dependency changes in the package that needs them. A new binary,
  service or launcher must be present in the staged package, have the right
  permissions and work from its installed location. The builder normalizes
  file modes. Explicitly install executable files as executable.
- Keep the package trees clean. Files under `usr/` can enter the Debian
  archive. Avoid Python bytecode, test logs, editor backups and local paths.
  Preserve the Welcome unit symlink in `gnome-session.target.wants/`.
- Use the build's fixed `SOURCE_DATE_EPOCH` and root-owned archive entries.
  Compare builds from identical sources and environments. A change to a
  vendored asset, a system dependency such as Plymouth or a compiler can
  affect output. Capture tool versions when investigating differences.
- Make configure, upgrade, trigger and removal paths safe to repeat.
  Preserve administrator files and explicit manual choices. Avoid depending
  on an active desktop, real user, interactive prompt or network in those
  paths. A package can be installed into a target image before users exist.

## Desktop behavior to preserve

### Name, appearance and boot

Use **A5OS** as the text-only wordmark. Keep Welcome, installer-facing
branding, boot, unlock and sign-in free of release suffixes and brand icons.
**Horizon** is the release name, shown in release metadata and system
information. The Debian build number is a separate value in `VERSION`.
Leave internal artwork filenames alone unless all references move together.

- [`artwork/horizon.py`](artwork/horizon.py) renders the 3840 × 2160 day
  and dusk backgrounds and greeter artwork. The GNOME wallpaper catalog
  pairs the two variants. Dusk is the default.
- [`artwork/boot.py`](artwork/boot.py) uses the [wordmark SVG](packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg)
  to generate the Plymouth watermark. Center it on pure black. Ordinary boot,
  reboot and shutdown have no dots or animation. Keep password entry, keyboard
  state, update progress and firmware warnings visible.
  Rebuild generated assets when their inputs change and inspect them
  at boot and login sizes. Keep screenshots under `artwork/previews/` current.
- The builder includes Plymouth spinner prompt assets and their copyright
  notice. The splash registers at priority 120 and requests an initramfs
  update. A manual selection wins. Check automatic selection, removal,
  manual selection and the unlock prompt when changing boot behavior.
- [Early NVIDIA display support](packages/a5os-desktop/usr/lib/dracut/dracut.conf.d/90-a5os-nvidia.conf)
  requests the existing NVIDIA KMS driver in a host-only dracut image for a
  supported boot display. Keep the simpledrm fallback and administrator opt-outs.
  Run `bash tests/dracut-nvidia.sh` and inspect a rebuilt initramfs. A QEMU
  screen capture cannot establish physical display handoff timing.
- [The experimental Rust sign-in frontend](display-manager/README.md) is a
  standard package with greetd and Cage. Test activation in a disposable guest.
  Run its own `tests/check.sh` and diskless `tests/vm.sh` from that directory.
  The VM launches a session probe. A full desktop trial must cover logind,
  real GNOME startup, keyring, lock and unlock, suspend, accessibility and
  console recovery before changing the default display manager.
- The [GDM extension](packages/a5os-desktop/usr/share/gnome-shell/extensions/greeter@a5os/)
  selects a single eligible local account once and hides Back only for that
  initial prompt. Escape returns to GDM. Preserve GDM authentication and the
  fallback chooser for multiple accounts or unsupported Shell versions.
  Run `make greeter` with private test accounts before changing the layout.
- Fastfetch ships by default. Keep [its preset](packages/a5os-desktop/usr/share/fastfetch/presets/a5os.jsonc)
  consistent with the [optional Neofetch config](packages/a5os-desktop/usr/share/a5os/neofetch.conf).
  Installation creates the system Fastfetch link only when available.
  Removal deletes only the matching managed symlink.

### Settings and boot identity

- [Settings integration](packages/a5os-desktop/usr/share/a5os/settings.py)
  redirects Shell requests to the native Rust application. Keep the original
  application available through its dpkg diversion, remove obsolete resource
  overlays on upgrade and check restoration offline. Exercise
  About and Dock on a private display, including dock position, size and
  auto-hide. Keep the shared dock schema and the original diagnostic data.
- Keep the Wayland session ID and underlying Ubuntu metadata intact. Divert
  only the stock wallpaper catalogs. Test console notices and custom sessions
  with [the identity fixtures](tests/identity.py). The web and Snap store
  search providers stay outside the session. Preserve Snap permission prompts.
- [The firmware helper](packages/a5os-desktop/usr/share/a5os/boot-label.py)
  handles only a matching active local Ubuntu shim on GPT. Never write firmware
  from package scripts, image builds or tests. The installer enables a service
  on the installed target for its first boot. Test the data parser on fixtures
  and keep the restore command documented.

### GNOME, applications and input

- The [session generator](packages/a5os-desktop/usr/share/a5os/dock.py)
  enables `panel@a5os`, `controls@a5os` and `calendar@a5os`. Shell owns
  the status buttons, tray delivery, grabs, accessibility and lock policy.
  Keep the three components independent, including during a session mode
  change. Disconnect signals, destroy only added actors and restore native
  behavior on disable. Keep test observers out of packages.
- The session also loads `shortcuts@a5os`, `overview@a5os`, `tiling@a5os`,
  `switcher@a5os`, `osd@a5os` and `power@a5os`. Omit Ubuntu Tiling Assistant
  from the generated mode and disable Mutter edge tiling. Keep stock files
  for restoration. The [lock decoration](tests/lock/README.md) runs only
  in unlock-dialog mode. Keep it alongside Lumen in the 92 schema override,
  since GNOME drops the Ubuntu mode list while locked. Never take over
  authentication or replace an explicit personal extension list.
- Match the [documented Omarchy shortcuts](docs/shortcuts.md) where GNOME
  has corresponding actions. Super+Ctrl+L locks, Super+L changes layouts
  and Super+Ctrl+Escape releases inhibited shortcuts. Keep Super+Space in
  Lumen and Super+K routed to Rust Settings. Update the schema, Settings,
  [conflict checks](tests/shell/bindings.py) and guide together. Physical
  resize keys use XKB codes. Resolve them through GDK in the editor.
- [Appearance](apps/settings/src/desktop/shell.rs) uses per-account overrides.
  Never replace the user's entire extension list or enable these components
  on the login screen. Check the [combined menu test](tests/shell/session.py)
  after editing any of them, including the case where only one is disabled.
- Set defaults through GNOME schemas and Ubuntu session data. Existing
  personal settings normally win. Check a fresh account and a customized
  one. In-memory schema verification checks defaults independently of
  someone's saved preferences.
- Ubuntu 26.10 bundles Ubuntu Dock with required extensions. Keep the
  shared package. The desktop package diverts the stock dock files,
  settings override and session definition, then derives a session using
  **A5OS Dock**. Keep the original files under `/usr/share/a5os/stock` for
  offline restoration. Refresh the GLib schema cache after diversion.
  Replace both legacy dock UUIDs in the Ubuntu mode with `dock@a5os`.
- Build the [Rust dock](lumen/crates/dock/README.md) alongside Lumen. Keep
  rendering, pinning, menus and launch in Rust. Mutter requires the GNOME
  bridge for window management and placement. Check the supervised client
  before assigning the dock window type. Validate senders of action requests.
  Restore the overview dash on failure and stop retries after repeated crashes.
- Keep GNOME favorites and Ubuntu’s shared dock settings schema. The default
  dock sits on the primary display’s left edge with a 44 px icon limit, 85%
  opacity, auto-hide, intelligent hiding, click to minimize, no mounts and
  no Trash. Check all four edges, maximized windows and edge reveal.
- Keep five fixed workspaces. Super+1 through Super+5 switch workspaces.
  Release the conflicting app shortcuts. Bare Super opens Lumen. Exclude
  both Lumen and the dock from the running app list and from visible pins.
  Dragging an installed app transfers its desktop ID via GTK. The dock
  validates the ID and saves the pin on drop. Verify Escape, off-dock
  release, reordering and duplicate prevention. Preserve unavailable pins.
  Show Apps is hidden, Super+A is unassigned, and the overview stops at the
  window picker. Keep the top-left workspace indicator. Disabling Lumen
  restores the normal Super action and the previous overview range.
- Keep Harbor's desktop ID, folder MIME association, FileManager1 activation,
  application service, search provider and dock favorite consistent. Test
  **Show in Folder**, Open With, archives and existing handler overrides.
  Keep Nautilus, its data and Send To out of transformed systems and images.
  Preserve the session base's Ubuntu seed checks and release upgrader.
  Follow [portal maintenance](docs/updates.md#gnome-portal-maintenance)
  for Ubuntu fixes. Run `bash tests/file-portal.sh` for native and sandboxed
  requests through Harbor's FileChooser backend. Run the focused
  [portal tests](harbor/tests/portal.sh) for multi-selection, overwrite
  and cancellation. Keep GNOME's other portal interfaces available.
- Divert bundled Desktop Icons alongside Ubuntu Dock and omit DING from
  the session. Restore both on removal. Test `user-dirs.py` before Ubuntu's
  user folder update on new and existing accounts. Preserve personal paths,
  bookmarks, overrides and all files. Never move or delete a Desktop folder.

### Desktop application workspace

- Run `cargo test --locked --workspace --manifest-path apps/Cargo.toml` and
  each app’s isolated UI checks. Use `bash apps/ui/tests/gallery.sh` to see
  shared light, dark, narrow and high-contrast layouts after a style change.
- Keep the installed executable, GTK application ID, scalable icon and launcher
  aligned. The session override for GNOME Shell opens A5OS Settings. Keep the
  original GNOME binary diverted for rollback. Ubuntu 26.10 requires its
  package. Route its command and launch-panel action to the same Rust window.
  Keep native panels independent of GNOME Settings and avoid invoking
  gnome-control-center from inside them.
- Check every session default against the advertised MIME types. Do not write
  personal associations from package scripts. Test existing user choices and
  fresh accounts. Keep HTML in Chromium and retain Files for archives.
- `system@a5os` extends the user session. Keep the desktop menu reversible,
  Polkit and keyring input in Shell, and crash consent in Apport. Exercise
  [prompt](tests/prompts/README.md), [drive](tests/drives/README.md) and
  [error](tests/errors/README.md) fixtures on private buses.
- Test Bluetooth and PackageKit through the [Settings service fixture](apps/settings/tests/services.sh).
  The [Wi-Fi fixture](apps/settings/tests/wifi.sh) runs separately. Never
  run a live update, pair devices or store real passwords in tests.
- Run [System Monitor checks](apps/monitor/README.md) with disposable test
  processes. Keep ownership checks, pidfd signaling and confirmation for
  process controls. Recheck thread membership before scheduling changes.
  Test CPU hotplug, thread identity, minimization and dialog closure.
  Keep thread inspection read-only. Share the main sampler with Mini Monitor
  and check pinning in the private Wayland session. Measure release builds
  with `agent-job bash apps/monitor/tests/speed.sh`. Keep optional column
  probes off while hidden. Use the private systemd fixture and
  temporary autostart entries for management actions. Review captures
  for private process names before sharing.
- Check Calculator with exact decimal input, invalid expressions and a
  private clipboard. Test Disks with a mock UDisks2 service on a private
  bus. Never perform storage actions on the developer machine during tests.
  Verify legacy launcher redirects, the physical Calculator key binding and
  that dock pin changes preserve other favorites.
- Exercise canceled and conflicting saves, document conversion failures and
  unavailable media. Check Player on an accelerated display with audio and
  subtitles separately from virtual display tests. Changes to runtime tools
  or dynamically loaded libraries must update the app package dependencies.

### Sculta

- Install the headless Rust engine from [Sculta](https://sculta.app/) by
  default. The `a5os-sculta` payload consists of `/usr/bin/sculta` and
  `/usr/share/doc/a5os-sculta/copyright`. Exclude the MCP server and desktop
  integration. Preserve an installed upstream `sculta` package, which already
  supplies the CLI and includes the MCP server. Keep the two packages as
  alternatives and avoid overwriting the shared executable.
- Verify the pinned SHA-256 of the [upstream amd64 deb](https://github.com/wrong-nebula/sculta/releases/tag/v0.5.1)
  before extracting the CLI. Keep this check when `A5OS_SCULTA_DEB` points
  to a local copy. Version `0.5.1-1+a5os1` packages upstream 0.5.1.
  Update the version, asset, hash, notices and matching source together.
- Run the [spacer example](README.md#sculta) in a temporary directory.
  The mesh should be watertight and the preview should render headlessly.
  Follow the [GPL source distribution requirements](docs/updates.md#sculta-source-distribution)
  before publishing binaries.

### NVIDIA graphics

- [Detect NVIDIA PCI display and 3D controllers](packages/a5os-desktop/usr/share/a5os/nvidia.py)
  on the running target.
  `./a5os plan` previews the decision, `./a5os apply` installs the recommended
  driver when needed and `./a5os verify` checks driver status. Neither plan
  nor verify should change the installed drivers. Keep automatic driver
  selection out of package builds, maintainer scripts and Welcome.
- Use Ubuntu’s recommended non-free NVIDIA desktop driver from **restricted**.
  Prefer signed modules matching the target kernel. The `-open` variant
  uses open kernel modules with proprietary user-space components.
  Preserve a working driver. Warn if the GPU is unsupported or Ubuntu has
  no recommendation. Skip automatic driver changes on other hardware.
- Preserve interactive Secure Boot prompts. If Ubuntu requests Machine
  Owner Key (MOK) enrollment, the user confirms it during reboot. A driver
  installed on disk can require a reboot before its modules load.
- Test the decision with fixtures for non-NVIDIA systems, hybrid graphics,
  unsupported GPUs, missing recommendations and existing working drivers.
  Verify module loading after reboot on authorized NVIDIA hardware. Report
  physical GPU and Secure Boot coverage separately from simulated results.

### Flow, browser and first run

- Keep Flow as the default for `application/x-bittorrent` and
  `x-scheme-handler/magnet` in the Ubuntu MIME list. The launcher ID is
  `io.flowtorrent.Flow.desktop`. Applying the transformation updates
  both associations for the invoking desktop user. The offline test uses
  a fresh account, a fixture overriding both handlers and the empty UI.
- The amd64 Flow package has its own Debian version. Pin the upstream asset
  and SHA-256 together. The repack drops the shared MIME cache and retains
  the executable, icon, launcher and license files. If testing from a local
  asset, set `A5OS_FLOW_DEB` to the absolute path of the original deb.
  Keep the package name in both the APT archive and client allowlist.
  For another architecture, first provide a compatible build and verify it.

- Keep Ghostty in the desktop dependencies and preserve its terminal alternative.
  Verify the new terminal and desktop entry before switching a user's dock pins
  or removing Ptyxis. Restore a terminal provider before testing package removal.
  Exercise the [terminal fixtures](tests/terminal.py) and Welcome terminal actions.
- The transformation checks Chromium Snap, its launcher and the HTTP,
  HTTPS, HTML and XHTML defaults for a fresh account before removal of
  Firefox. It updates browser associations and Firefox favorites for the
  invoking non-root user. Other users' personal choices remain theirs.
- Preserve the Firefox Snap snapshot check before removing either Firefox
  package when the Snap exists. Verify the new set before removal. Suppress
  the automatic second backup and forget only the identified temporary
  Firefox set after browser verification. Preserve prior sets and retain
  the temporary backup on failure. See [the fixtures](tests/browser-snapshots.py).
  APT uses `--no-remove` for installation. The separate browser operation
  uses targeted removals on a running target. Standalone Debian installation
  does not provision the Snap or remove Firefox. Package removal does not
  reverse the browser migration.
- Keep the [cleanup list](packages/a5os-desktop/usr/share/a5os/cleanup.py)
  explicit. Exclude absent recommendations from APT. Preview exact dpkg
  removals and fail on holds, partial installs or dependency conflicts.
  Keep App Center, Clang, clangd, shared runtimes and IBus. Respect selected
  Chinese input and provide the installer language packages offline.
  Never purge software or Snap backups in package maintainer scripts.
  See [target preparation](installer/README.md#desktop-package-selection).
- A5OS Welcome replaces GNOME Initial Setup. Check that the Welcome service
  and a local account exist before removing the stock wizard. Installer
  images use the account created by Subiquity. Preserve
  the live-session and system-account guards. Closing it saves the page
  in `$XDG_STATE_HOME/a5os/welcome`, normally `~/.local/state/a5os/welcome`.
  Skip and Finish record `done`. A manual launch remains available.
- Keep the order **Welcome → Appearance → Hardware → Accounts → Finish**.
  An older saved `Software` page resumes at Accounts. Finish summarizes
  the appearance and dock position. Keep app selection out of Welcome.
  Define the preinstalled software in the package manifest. The former
  optional apps stay as they were on the target machine.
- Appearance changes are per user. Hardware’s **Additional drivers** action
  offers an optional review for other devices. Preserve confirmation before
  it installs drivers system-wide. Hand off authentication to Settings or
  the installed application.
- Exercise [Welcome's tests](tests/welcome.py) through `tests/check.sh`.
  Check forward navigation, saved progress including the retired page,
  Skip, Finish and manual reopening. Refresh the five first-run previews
  in `artwork/previews/` when the navigation or page content changes.

## Build and verification

Run commands from the A5OS root unless a component guide says otherwise.
Use Ubuntu Desktop 26.10 with the build and test dependencies listed in
[README.md](README.md). Install `ubuntu-drivers-common` before running
`./a5os plan` if it is missing. Check desktop-specific failures against the
actual session, GNOME versions, enabled Ubuntu archives and APT indexes.

```sh
./a5os --help
./a5os version
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
./a5os plan
```

`build` recompiles native packages. `plan` and `apply` can reuse native
packages in `dist/` after checksum verification. Rebuild after editing
native application code. An older archive with a matching version can otherwise
mask a source change. Use `dist/SHA256SUMS` to identify the current build.
The directory can also contain older versions.

For a quick package inspection without installing anything, use the
versioned archive directly.

```sh
deb="dist/a5os-desktop_$(./a5os version)_all.deb"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb"
```

### Test selection

| Command | What it exercises |
| --- | --- |
| `bash tests/check.sh` | Lint, desktop entry and unit validation, installation plan, Welcome navigation and saved progress under Xvfb, repeated builds, signed channels, offline package install, upgrade, removal and restoration |
| `bash tests/agent-defaults.sh` | Isolated worktree, virtual desktop, limits, diagnostic commands and systemd validation |
| `bash tests/apps-default.sh` | File handlers, packaged GTK activation, file editing, user choices, Player logout and [Wayland rendering](tests/apps-wayland.sh) |
| `make windows` | Source-level desktop checks, including simulated device levels, recording power actions and an isolated lock prompt. Also run `bash tests/apps-wayland.sh` after building the packages |
| [Shell checks](docs/development.md#shell-integration) | Panel accessibility, media controls, notification actions, keyboard access, individual opt-outs and timed rollback on virtual displays |
| `bash lumen/tests/actions.sh` | Lumen actions with private clipboard, file provider and argument-recording fixtures for power, updates and command execution |
| `bash tests/flow-default.sh` | Offline Flow launch and fresh and customized torrent and magnet associations |
| `bash tests/screen-capture-default.sh` | Capture, annotation and GNOME shortcuts in a private Wayland session |
| `bash tests/sculta-default.sh` | Offline CLI, GLB export and PNG preview from the package in `dist/` |
| `bash tests/harbor-default.sh` | Packaged Harbor in a private Wayland session, folder association, D-Bus activation, file selection, properties, search, accessibility and user overrides |
| `bash tests/lumen-default.sh` | Packaged Lumen and A5OS Dock in a private GNOME session, drag-to-pin, edge reveal, minimize and restore, app launch, window switching, workspace shortcuts, hidden launcher and grid, disable and re-enable |
| `(cd harbor && cargo test --locked)` | Harbor unit tests. Use [the Harbor guide](harbor/README.md) for component-specific graphical and integration checks |
| `(cd lumen && cargo test --workspace --locked --release)` | Launcher and search tests. See [the Lumen guide](lumen/README.md) for benchmarks and GNOME input tests |

Build first for the packaged session tests. Run the tests relevant to the
change, add coverage for failure paths and run the complete integration
suite for package, installer or release changes. Keep Rust formatting and
Clippy checks aligned with the component guides.

`tests/check.sh` runs as an ordinary user. It prepares its own temporary
tree, signing home, APT configuration and rootless Podman transaction.
Run `tests/repository.sh` through that harness. The repository test modifies
fixture files deliberately to check rejection of corrupted metadata and
packages. The integration test expects the combined desktop and development
dependencies locally. It may download `libmpv2`, `gnome-online-accounts-gtk` and dependencies, `fastfetch`, `libyyjson0`, `wl-clipboard`, `fonts-inter`, Ghostty, its layer shell library and Ptyxis before the offline phase. Keep the host package database
read-only.

The Snap fixture simulates snapd. A private GNOME session exercises the GUI
without a real login. Neither proves physical device compatibility, Secure
Boot, a real encrypted-volume unlock or live Snap migration. For changes to
those flows, use a throwaway VM or authorized test hardware and state what
you actually exercised. For UI work, try the interaction and inspect captured
screens at normal and narrow sizes. Keep personal data out of screenshots.

## Release management

See [docs/updates.md](docs/updates.md) for operator procedures. The release
script manages a local archive. Hosting it and granting clients trust are
separate actions.

1. Choose a newer version in Debian ordering when preparing a changed build
   for distribution. `./a5os version` prints the current value.
   `./a5os version NEW_VERSION` changes it. Preserve the Ubuntu 26.10 suffix.
   APT can skip a package whose installed version matches the proposed one.
2. Build and verify the complete set from one source snapshot. Keep the
   architecture, names and versions consistent across manifests, index
   generation and client package selection. Local SHA-256 sums detect
   corruption. Authenticate releases with the expected OpenPGP certificate.
3. `repo publish` targets testing. `repo promote` requires the exact tested
   version and reuses its package bytes for stable. Never replace a
   published version with different bytes. Ship fixes under a newer version.
4. `repo status` checks signed metadata, package indexes and payloads.
   Monitor the 14-day metadata expiry. `repo refresh` renews signatures
   without a package version change. Keep old by-hash indexes and package
   files available to clients using earlier metadata.
5. The client takes an independently verified full fingerprint and public
   key. Preserve scoped `Signed-By` and package selection. Preview the source
   without `--apply`. A failed channel change must leave the previous
   configuration usable. A pre-0.13 source omits the greeter and session base. A pre-0.10 source omits `a5os-apps`. A pre-0.8 source includes the retired Workstation
   package and lacks `a5os-sculta`. Regenerate the managed source with
   the current client before upgrading. Returning to stable can leave
   newer packages installed until stable catches up.
6. `./a5os updates` simulates upgrades of installed A5OS packages against
   cached APT indexes. `./a5os verify` compares an installation to the
   matching checkout. A later checkout or an already upgraded system may
   legitimately fail that exact comparison.

Use disposable keys and local file repositories for tests. Never ship
test trust, disable APT verification or infer release approval from a
passing build. Review third-party redistribution rights and notices before
distributing packages or installation media.

## Future ISO and handoff

For stage 5, pin the Ubuntu image digest, package sources and A5OS package
versions. Use the [dedicated installer target](installer/README.md) with no live
desktop. Run `make installer-preview` with fictional details for UI work.
Keep the boot guards, stable disk identity checks and typed confirmation.
The actual initial layout erases one whole disk without encryption. Use only
disposable virtual disks for integration and test cancellation before writing. Provision
Chromium and omit Firefox on the installed target, or arrange the browser
step on a booted target with snapd. Run NVIDIA detection on the installed
system so the build machine’s hardware cannot select its driver.
Check first boot, second-user login, networking, storage, UEFI, Secure Boot,
upgrades and removal. Revalidate
desktop schemas, extension compatibility and package relationships before
changing the supported Ubuntu release.

Before handing off, inspect the final diff and new files in every affected
repository. Keep lockfiles, intentional generated artwork and vendor notices
with the changes that require them. Exclude build outputs, temporary homes,
signing keys, local snapshots and private logs. Check that the instructions
work from a clean checkout. Report what changed, tests run, any remaining
gaps and whether anything was installed or published.
