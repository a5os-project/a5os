# Working on A5OS

A5OS is a keyboard-first desktop built on Debian 14 (forky). The offline
installer and the signed update archive share the same packages. Existing
systems on another base require a backup and a fresh installation.

Read [the installation guide](README.md) for user-facing behavior and
[the update guide](docs/updates.md) before touching release infrastructure.
This file explains the design decisions and how to verify changes. It grants
no access to a user's machine, accounts, repository or signing keys.

## Project scope

Debian supplies the kernel, firmware, bootloader, GNOME 51 and base package
updates. Keep the Debian vendor and package sources. A5OS owns the installer,
session, applications, identity, defaults and signed update channels.

| Stage | Deliverable | What to preserve |
| --- | --- | --- |
| 1. Packages | [`a5os`](a5os) and Debian packages | Reproducible builds, upgrade checks and removal |
| 2. Desktop identity | GNOME defaults, original art, sign-in and Plymouth | A coherent experience for fresh accounts, editable by each user |
| 3. First run | A5OS Welcome | Per-user progress, appearance, optional driver review and sign-in through the relevant app |
| 4. Updates | [`release.py`](release.py) and signed APT channels | Immutable package versions and promotion of the exact tested artifacts |
| 5. Installation media | [Rust console installer](installer/README.md) | Boot directly into the wizard and validate the installed desktop separately |
| 6. Applications | [Shared Rust GTK workspace](https://github.com/a5os-project/a5os-apps/blob/main/Cargo.toml) and Harbor archive handling | Desktop IDs, per-user handlers, file integrity and explicit extraction |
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
integration in small GJS modules, and use existing packaging and test
tools for their native tasks. Keep shell callbacks nonblocking. Measure startup,
input latency, steady CPU and memory in release builds. Record the test hardware,
display scale and cold and warm runs before claiming a performance improvement.

[The development workflow](docs/development.md) covers the test loop. Use
`make quick` for focused changes, `make desktop` for the packaged session and
`make candidate` to validate and retain a complete versioned package set.
Use `make vm BASE=/path/to/debian.qcow2` for disposable UEFI boots. An ISO
rebuild is unnecessary for normal desktop iteration.

## Start a task

1. Inspect the working directory, branch and existing edits. Use
   `git status --short --branch` and `git diff` where available. Inspect the
   relevant package manifests and tests before deciding where to edit.
2. Run `make sources` to prepare [the five pinned application repositories](docs/repositories.md).
   The ignored directories `apps/`, `a5os-ui/`, `harbor/`, `lumen/` and
   `a5snap/` are verified build inputs. Work on apps in separate clones,
   commit there and update `components.lock` with `packages/components.py --pin`.
   Keep the desktop helpers in `desktop/` and Debian builders in `packages/`.
   Preserve existing worktrees and modified exports.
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

- Use isolated tests or a disposable VM for system changes. The packages
  change the system identity, boot splash, sign-in and Settings when installed.
  `./a5os channel ... --apply` changes the system's APT configuration.
- Never run package maintainer scripts directly for a smoke test. They act
  on absolute system paths. Use the rootless package test described below.
- Test UI changes with a temporary home, private D-Bus session, isolated
  display and separate XDG state. Use memory or temporary keyfile GSettings.
  Set a private `XDG_RUNTIME_DIR` **before** starting `dbus-run-session`.
  Otherwise a second document portal can replace the login session’s
  mount and prevent Flatpak apps from starting. For headless tests that
  need D-Bus, use `bash tests/private-session.sh COMMAND [ARGS...]`. Run
  `/usr/bin/python3 -I tests/icons.py` directly. It needs no display or bus.
  Check both cases with `bash tests/portal-isolation.sh`.
  Keep the human session, clipboard, browser profile and personal accounts
  out of tests. Use a fresh sandboxed Chromium profile when a browser is
  needed. Do not copy a configured home directory into a package or image.
- Keep secrets out of source, logs, screenshots, package payloads and
  artifacts. Real credentials belong in the application's sign-in process.
  Keep production signing material outside the checkout and archive tree.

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

The [MCP bridge](desktop/agent/README.md) allocates one disposable desktop per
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
| Build and verification | [`a5os`](a5os) dispatches commands, assembles the packages and verifies an installed system |
| Desktop and development tools | [`packages/a5os-desktop/control.in`](packages/a5os-desktop/control.in) declares the desktop, compilers, runtimes, CLI tools and rootless container dependencies. Its adjacent `usr/` tree mirrors installed system paths |
| Harbor | [`harbor/`](https://github.com/a5os-project/harbor/blob/main/README.md) contains the file manager, search provider and desktop integration. Its Debian builder is `packages/a5os-harbor/build-deb` |
| Lumen | [`lumen/`](https://github.com/a5os-project/lumen/blob/main/README.md) contains the Rust launcher and GNOME extension. `packages/a5os-lumen/build-deb` supplies the launcher, service, extension and enablement default |
| A5OS Session | [Session package](packages/a5os-session/) with the Shell mode, sign-in entry and portal preferences, and its [verifier](desktop/session/README.md) |
| A5OS Dock | [Rust GTK4 client](https://github.com/a5os-project/lumen/blob/main/crates/dock/README.md) in `a5os-lumen` and [Wayland bridge](packages/a5os-desktop/usr/share/gnome-shell/extensions/dock@a5os/) in `a5os-desktop` |
| Flow | [Debian builder](packages/flow-torrent/build-deb), [upstream packaging version](packages/flow-torrent/VERSION) and [default handler check](packages/a5os-desktop/usr/share/a5os/flow.py) |
| Desktop apps | [Shared controls](https://github.com/a5os-project/a5os-ui/blob/main/README.md), [Settings](https://github.com/a5os-project/a5os-apps/blob/main/settings/README.md), [Preview](https://github.com/a5os-project/a5os-apps/blob/main/preview/README.md), [Editor](https://github.com/a5os-project/a5os-apps/blob/main/editor/README.md), [Player](https://github.com/a5os-project/a5os-apps/blob/main/player/README.md), [Calculator](https://github.com/a5os-project/a5os-apps/blob/main/calculator/README.md), [Disks](https://github.com/a5os-project/a5os-apps/blob/main/disks/README.md) and [System Monitor](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md) ship through [one builder](packages/a5os-apps/build-deb) |
| a5snap | [Capture and editor](https://github.com/a5os-project/a5snap/blob/main/README.md) include the Rust app and GNOME Shell extension for the A5OS session |
| Ghostty | [Source builder](packages/ghostty/build-deb), [pinned inputs](packages/ghostty/sources) and [update steps](docs/updates.md#ghostty-maintenance). Only `fetch` uses the network |
| Sculta | [CLI and MCP builder](packages/sculta/build-deb), [independent Debian version](packages/sculta/VERSION), [copyright and source information](packages/sculta/copyright) and [offline test](tests/sculta-default.sh) |
| Agent workspaces | [Dispatcher](packages/a5os-desktop/usr/bin/a5os-agent), [boot limits](packages/a5os-desktop/usr/share/a5os/agent-limits.py) and [installed guide](packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md) |
| Agent status and prompts | [Extension](packages/a5os-desktop/usr/share/gnome-shell/extensions/agents@a5os/), [state helper](desktop/agent-state/), [design](docs/design/agents/presence.md) and [checks](tests/agents/README.md). The prompt is a safety control. Test it with real input after every change |
| Desktop actions for agents | [Catalog and argument checks](https://github.com/a5os-project/a5os-apps/blob/main/actions), [broker and MCP server](desktop/broker/README.md) and the Shell bridge `desktop.js` in `agents@a5os`. Run `bash desktop/broker/tests/session.sh` and `bash tests/agents/desktop.sh` |
| First run | [`welcome.py`](packages/a5os-desktop/usr/share/a5os/welcome/welcome.py), adjacent `style.css`, `org.a5os.Welcome.desktop` and the [systemd user unit](packages/a5os-desktop/usr/lib/systemd/user/a5os-welcome.service) |
| Console installer | [Rust wizard, media guards and offline UEFI deployment](installer/README.md) |
| Sign-in | [Rust greeter, greetd configuration and isolated tests](display-manager/README.md) |
| GNOME defaults | [`90_a5os.gschema.override`](packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override) and [`check-defaults.py`](check-defaults.py) |
| Lifecycle | [`postinst`](packages/a5os-desktop/postinst), [`prerm`](packages/a5os-desktop/prerm), [`triggers`](packages/a5os-desktop/triggers) and the [session check](packages/a5os-desktop/usr/share/a5os/dock.py) |
| System identity | [`os-release`](packages/a5os-desktop/usr/share/a5os/os-release.in) and [`identity.py`](packages/a5os-desktop/usr/share/a5os/identity.py), with the [GRUB override](packages/a5os-desktop/usr/share/a5os/grub.cfg) that depends on them |
| Snapshots and swap | [`a5os-snapshot`](desktop/snapshot), its APT hook, dracut module, GRUB entry and service in `packages/a5os-desktop`, and the [guide](docs/snapshots.md). [`zram.conf`](packages/a5os-desktop/usr/share/a5os/zram.conf) sets the size of compressed swap |
| Browser and file types | [`browser.py`](packages/a5os-desktop/usr/share/a5os/browser.py) and [MIME defaults](packages/a5os-desktop/usr/share/applications/a5os-mimeapps.list) |
| Games | [`gaming.py`](packages/a5os-desktop/usr/share/a5os/gaming.py) with its launcher `org.a5os.Gaming.desktop` and [`tests/gaming.py`](tests/gaming.py) |
| Release | [`VERSION`](VERSION), [`release.py`](release.py), the package builders, [source collection](packages/sources.py) and [release tests](docs/updates.md#tests) |

Keep a single installation path. Every build ships `a5os-desktop`,
`a5os-harbor`, `a5os-lumen`, `a5os-screen-capture`, `a5os-apps`, `a5os-greeter`,
`a5os-session-base`, `a5os-session`, `flow-torrent`, `a5os-sculta`, `xdg-desktop-portal-gnome`,
`ghostty` and `a5os-nvidia`. The first eight use [`VERSION`](VERSION). The others each have an
independent package version. Declare the common desktop and development dependencies
in `a5os-desktop`. Keep installation commands free of profile arguments.

### Packaging rules

- Use Bash for the CLI, POSIX shell for Debian maintainer scripts, the
  system Python for Debian APIs and the checked-in Cargo lockfiles for Rust.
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

Use **A5OS** in text and accessible names. The compact logo is the split **A5**
with an accent-colored 5. Use the default orange before login. Keep Welcome,
the installer logo, boot, unlock and sign-in free of release suffixes.
**Horizon** is the release name, shown in release metadata and system
information. The Debian build number is a separate value in `VERSION`.
Leave internal artwork filenames alone unless all references move together.

- [`artwork/horizon.py`](artwork/horizon.py) renders every day and dusk
  pair at 3840 × 2160 and 3440 × 1440, plus the greeter artwork. The letter
  designs take their outline from the wordmark SVG. Keep the
  4K paths in the GNOME catalog and GSettings. The [Shell selector](display-manager/packaging/wallpaper.js)
  chooses the matching texture. Horizon at dusk is the default.
- [`artwork/boot.py`](artwork/boot.py) uses the [wordmark SVG](packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg)
  and [accent palette](https://github.com/a5os-project/a5os-ui/blob/main/accent/src/palette.rs) to generate the Start icon,
  account marks and Plymouth watermark. Center the watermark on pure black. Ordinary boot,
  reboot and shutdown have no dots or animation. Keep password entry, keyboard
  state, update progress and firmware warnings visible.
  Rebuild generated assets when their inputs change and inspect them
  at boot and login sizes. Keep screenshots under `artwork/previews/` current.
- The splash links its prompt artwork to the installed Plymouth, because that
  code knows where each layout name is drawn. [`splash.py`](packages/a5os-desktop/usr/share/a5os/splash.py)
  diverts Plymouth's defaults and changes only the theme, so an administrator's
  choice wins. Run `tests/splash.sh` as root in a disposable container, and
  `tests/boot-preview.sh` for the prompt, layout name and Caps Lock hint.
- [Early NVIDIA display support](packages/a5os-desktop/usr/lib/dracut/dracut.conf.d/90-a5os-nvidia.conf)
  puts the driver in the initrd when an NVIDIA card runs the boot display. Keep
  the opt-outs. Debian's kernel has no simpledrm, so only the firmware display
  remains when no driver starts. Run `bash tests/dracut-nvidia.sh`. A QEMU
  screen capture cannot establish physical display handoff timing.
- [The Rust sign-in](display-manager/README.md) runs on greetd and Cage. Run its
  `tests/check.sh`, then `tests/desktop-vm.sh`, which signs in, locks, suspends
  and recovers in a real Debian guest. Accessibility, physical suspend and
  graphics hardware need separate tests.
- A5OS sign-in is the only display manager. `a5os-greeter` conflicts with `gdm3`,
  and nothing may provide, depend on or contact GDM. GNOME Shell still needs the
  `libgdm1` library and its bindings.
- A desktop that cannot lock must not run. Keep both checks in the
  [Shell service drop-in](display-manager/packaging/50-a5os-greeter.conf) and
  their exit status 78, since that service counts 1 as success. Add no switch to
  skip them. Tests start `gnome-shell` directly.
- A request to lock always wins, whatever else is running. Test changes to the
  shield with animations on. Shell turns them off when it draws in software, which
  hid a race here once. `tests/lock/preview.sh --desktop` and the `race` scenario
  of the guest force them on.
- When Debian changes a lock module that
  [`reviewed.json`](display-manager/packaging/reviewed.json) does not list, the
  session loads the complete reviewed set. Read the change, record the reasoning
  in [`packaging/session`](display-manager/packaging/session), add the digest and
  test lock and unlock in the guest. Never add a digest just to pass a check.
- Fastfetch ships by default. Keep [its preset](packages/a5os-desktop/usr/share/fastfetch/presets/a5os.jsonc)
  consistent with the [optional Neofetch config](packages/a5os-desktop/usr/share/a5os/neofetch.conf).
  Installation creates the system Fastfetch link only when available.
  Removal deletes only the matching managed symlink.

### Settings and boot identity

- [Settings integration](packages/a5os-desktop/usr/share/a5os/settings.py)
  redirects Shell requests to the native Rust application. Keep the original
  application available through its dpkg diversion and check restoration
  offline. Exercise
  About and Dock on a private display, including dock position, size and
  auto-hide. Keep the shared dock schema and the original diagnostic data.
- A5OS ships its own os-release. [`identity.py`](packages/a5os-desktop/usr/share/a5os/identity.py) swaps it
  in with one rename and a dpkg diversion, so Debian's updates land beside it
  and removal restores the current stock file. GRUB takes its EFI directory
  from the same name, and Debian's signed loader only reads `EFI/debian`. Install
  the [GRUB override](packages/a5os-desktop/usr/share/a5os/grub.cfg) before the new name and remove it after.
  Keep Debian's vendor name in `/etc/dpkg/origins`. Test console notices with
  [the identity fixtures](tests/identity.py).
- [The firmware helper](packages/a5os-desktop/usr/share/a5os/boot-label.py)
  handles only a matching active local Debian shim on GPT. Never write firmware
  from package scripts, image builds or tests. The installer enables a service
  on the installed target for its first boot. Test the data parser on fixtures
  and keep the restore command documented.

### Snapshots

- The disk layout in the [guide](docs/snapshots.md#disk-layout) is shared with the
  installer. Mount subvolumes by name and keep the top level as the default.
- A snapshot must never stop, delay or fail an update. The APT hook always
  succeeds and stays silent without the layout.
- Going back must never return an old password, a removed person or a lost group.
  Extend the account tests with any change to `accounts.rs`.
- The exchange of `@` is the only step that decides. Everything before it can be
  dropped, and everything after it can run again. Only `/boot` has to succeed after
  it. Everything else becomes a message. After changing the order, run
  `tests/snapshot/run loops menus power`.
- Never delete a system that someone left. It can hold the only copy of a file in
  `/srv`, `/opt`, `/root` or `/var`. Say that these folders go back wherever a
  person decides. Only home folders may be called safe.
- APT waits 30 seconds at most. Never trust the clock of the initramfs.
- Debian copies kernels over the existing file on a separate `/boot`. Never give a
  saved kernel a second name there.
- Systems that a person keeps must never fill `/boot`, or kernel updates fail. Their
  kernels move to the encrypted disk. Run `tests/snapshot/run kernels moves` after a change.
- `a5os-desktop` only suggests `btrfs-progs`, and the image lists it. Without it,
  everything that runs by itself stays quiet, and an initramfs still builds.

### GNOME, applications and input

- The [session mode](packages/a5os-session/a5os.json) enables `panel@a5os`,
  `controls@a5os`, `calendar@a5os`, `tray@a5os` and `dictation@a5os`. Shell owns
  the status buttons, grabs, accessibility and lock policy. Rust handles
  [tray protocols](desktop/tray/README.md), [dictation activity](desktop/dictation/README.md)
  and [tiling geometry](tests/tiling/README.md).
  Keep these components independent, including during a session mode
  change. Disconnect signals, destroy only added actors and restore native
  behavior on disable. Keep test observers out of packages.
- The session also loads `shortcuts@a5os`, `overview@a5os`, `tiling@a5os`,
  `switcher@a5os`, `osd@a5os`, `power@a5os` and `backdrop@a5os`. Keep Mutter edge
  tiling disabled. The [lock decoration](tests/lock/README.md) runs only
  in unlock-dialog mode. Keep it alongside Lumen in the 92 schema override,
  since GNOME drops the session's mode list while locked. Never take over
  authentication or replace an explicit personal extension list.
- `backdrop@a5os` draws the [live wallpaper](tests/backdrop/README.md), off until
  someone picks it. Shell and the wallpaper picker load the same GLSL files from
  `usr/share/a5os/live`, so check both after a change. Keep the timer stopped
  whenever nothing visible moves, and measure on an integrated GPU.
- GNOME turns all added extensions off when Shell fails within a minute of its
  start. Only a crash may do that, never a requested end, even if Shell is slow
  and has to be killed. The person is told and can undo it. Lumen is part of the
  session mode and stays. Xwayland must outlive Shell, or Mutter waits for its
  answer forever. After changes to the Shell unit run
  `tests/session-stop.sh`, `tests/shell/restore.sh` and `tests/session-stop-vm.py`.
- A service with `DefaultDependencies=no` needs `Conflicts=shutdown.target` and
  `Before=shutdown.target`. Otherwise nothing stops it, and `systemd-shutdown`
  waits 90 seconds if it hangs. Debian's `brltty.service` lacks both, so A5OS adds
  [them with a limit](packages/a5os-desktop/usr/lib/systemd/system/brltty.service.d/50-a5os-stop.conf).
  Keep the global stop timeout. After such changes run `tests/shutdown.sh` and
  `tests/restart-vm.py`, which also fails when anything new runs until the end.
- Match the [documented Omarchy shortcuts](docs/shortcuts.md) where GNOME
  has corresponding actions. Super+Ctrl+L locks, Super+L changes layouts
  and Super+Ctrl+Escape releases inhibited shortcuts. Keep Super+Space in
  Lumen and Super+K routed to Rust Settings. Update the schema, Settings,
  [conflict checks](tests/shell/bindings.py) and guide together. Physical
  resize keys use XKB codes. Resolve them through GDK in the editor.
- [Appearance](https://github.com/a5os-project/a5os-apps/blob/main/settings/src/desktop/shell.rs) uses per-account overrides.
  Never replace the user's entire extension list or enable these components
  on the login screen. Check the [combined menu test](tests/shell/session.py)
  after editing any of them, including the case where only one is disabled.
- Set defaults through GNOME schemas and the session's own data. Debian changes
  few GNOME defaults, so set every value A5OS relies on. Existing
  personal settings normally win. Check a fresh account and a customized
  one. In-memory schema verification checks defaults independently of
  someone's saved preferences.
- The session ID and Shell mode are `a5os`. `XDG_CURRENT_DESKTOP` is `A5OS:GNOME`,
  so anything A5OS does not set falls back to GNOME. Use `:A5OS` for GSettings
  and lower case for file names such as `a5os-mimeapps.list`. The session supplies
  its own mode and never edits GNOME's. No package may provide or depend on GDM.
- Build the [Rust dock](https://github.com/a5os-project/lumen/blob/main/crates/dock/README.md) alongside Lumen. Keep
  rendering, pinning, menus and launch in Rust. Mutter requires the GNOME
  bridge for window management and placement. Check the supervised client
  before assigning the dock window type. Validate senders of action requests.
  Restore the overview dash on failure and stop retries after repeated crashes.
- Keep GNOME favorites and the existing preference path in `org.a5os.dock`. The default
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
  Keep Nautilus, its data and Send To out of the installed desktop and the image.
  Follow [portal maintenance](docs/updates.md#gnome-portal-maintenance)
  for Debian fixes. Run `bash tests/file-portal.sh` for native and sandboxed
  requests through Harbor's FileChooser backend. Run the focused
  [portal tests](https://github.com/a5os-project/harbor/blob/main/tests/portal.sh) for multi-selection, overwrite
  and cancellation. Keep GNOME's other portal interfaces available.
- Omit Desktop Icons from the A5OS session. Test `user-dirs.py` before Debian's
  user folder update on new and existing accounts. Preserve personal paths,
  bookmarks, overrides and all files. Never move or delete a Desktop folder.

### Desktop application workspace

- Run `cargo test --locked --workspace --manifest-path apps/Cargo.toml` and
  each app’s isolated UI checks. Use `bash a5os-ui/tests/gallery.sh` to see
  shared light, dark, narrow and high-contrast layouts after a style change.
- Keep the installed executable, GTK application ID, scalable icon and launcher
  aligned. The session override for GNOME Shell opens A5OS Settings. Keep the
  original GNOME binary diverted for rollback. Route its command and launch-panel action to the same Rust window.
  Keep native panels independent of GNOME Settings and avoid invoking
  gnome-control-center from inside them.
- Check every session default against the advertised MIME types. Do not write
  personal associations from package scripts. Test existing user choices and
  fresh accounts. Keep HTML in Chromium or its offer and retain Files for archives.
- `system@a5os` extends the user session. Keep the desktop menu reversible,
  and Polkit and keyring input in Shell. The crash window reads local
  systemd-coredump records only. Never send them or read the environment. Exercise
  [prompt](tests/prompts/README.md), [drive](tests/drives/README.md) and
  [error](tests/errors/README.md) fixtures on private buses.
- Test Bluetooth and PackageKit through the [Settings service fixture](https://github.com/a5os-project/a5os-apps/blob/main/settings/tests/services.sh).
  The [Wi-Fi fixture](https://github.com/a5os-project/a5os-apps/blob/main/settings/tests/wifi.sh) runs separately. Never
  run a live update, pair devices or store real passwords in tests.
- Run [System Monitor checks](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md) with disposable test
  processes. Keep ownership checks, pidfd signaling and confirmation for
  process controls. Recheck thread membership before scheduling changes.
  Test CPU hotplug, thread identity, minimization and dialog closure.
  Keep thread inspection read-only. Share the main sampler with Mini Monitor
  and check pinning in the private Wayland session. Measure release builds
  with `agent-job bash apps/monitor/tests/speed.sh`. Keep optional column
  probes off while hidden. Use the private systemd fixture and
  temporary autostart entries for management actions. Review captures
  for private process names before sharing.
- [System Monitor](https://github.com/a5os-project/a5os-apps/blob/main/monitor/README.md) shares Linux counters and process
  identity checks with the Rust terminal companion. Keep a5top independent
  of a running desktop and use its private terminal test with a disposable
  child. The app package provides the btop command for older desktops.
  Preserve existing files and diversions. Exercise both install orders with
  `podman unshare bash tests/top-package.sh /path/to/a5os-apps.deb`.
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

- Install the [Sculta](https://sculta.app/) CLI and MCP server by default.
  The `a5os-sculta` payload consists of `/usr/bin/sculta`, `/usr/bin/sculta-mcp`
  and the notices in `/usr/share/doc/a5os-sculta`. Keep desktop integration out
  and leave MCP client registration to the user. Preserve an installed
  upstream `sculta` package, which already supplies both executables.
  Keep the two packages as alternatives.
- Verify the pinned SHA-256 of the [upstream amd64 deb](https://github.com/wrong-nebula/sculta/releases/tag/v0.5.1)
  before extracting either executable. Keep this check when `A5OS_SCULTA_DEB`
  points to a local copy. Version `0.5.1-1+a5os3` packages upstream 0.5.1.
  Update the version, asset, hash, notices and matching source together.
- Run the [spacer example](README.md#sculta) in a temporary directory.
  The mesh should be watertight and the preview should render headlessly.
  Follow the [source and notices procedure](docs/updates.md#source-and-notices)
  before publishing binaries.

### NVIDIA graphics

- [`nvidia.py`](packages/a5os-desktop/usr/share/a5os/nvidia.py) decides on the
  running computer, never on a build machine. `plan` and `verify` change
  nothing. The installer and the guided `review` install `a5os-nvidia`.
- [`packages/nvidia/pin`](packages/nvidia/pin) writes the exact file list from
  NVIDIA's signed index. Ship those files unmodified, together with their
  license. Never commit them. Update the list, `VERSION`, `nvidia-gpus` and
  the prebuilt module together.
- Debian's kernels have no symbol versions. Use the prebuilt module only for
  the exact kernel package it was built for. DKMS compiles all others.
- There must always be a picture. Keep the nouveau fallback before sign-in, the
  trial build before APT replaces a driver, and the initrd that is created
  before DKMS can stop a kernel installation. Preserve a working driver from
  any source.
- A kernel without a matching driver must never stop a package. `nvidia-kernels`
  in `a5os-nvidia` builds the driver, chooses the kernel that starts and protects
  it from removal. DKMS skips the driver inside packages. Run
  `tests/nvidia-kernels.sh`, and `tests/nvidia-kernels-vm.py` with a real newer kernel.
- With Secure Boot, the user confirms the driver key once with a code in
  digits. The firmware's screen uses a US keyboard.
- Test the decision with `tests/nvidia.py` and the installation with
  `tests/nvidia-install.sh`. Report physical GPU, suspend and Secure Boot
  coverage separately from these simulated results.

### Games

- [`gaming.py`](packages/a5os-desktop/usr/share/a5os/gaming.py) sets up Steam only when the person asks for it
  in **Gaming Setup**. Keep Steam and its helpers out of the image, the package dependencies and Welcome.
- Steam comes from Flathub. Debian's package needs i386 libraries that match the pinned NVIDIA driver at every
  update. Flatpak chooses the matching 32-bit driver by itself. Keep an existing Steam from any source.
- `check` changes nothing. Test decisions with `tests/gaming.py`. Report real games, controllers and
  graphics hardware separately.

### Flow, browser and first run

- Keep Flow as the default for `application/x-bittorrent` and
  `x-scheme-handler/magnet` in the A5OS MIME list. The launcher ID is
  `io.flowtorrent.Flow.desktop`. The offline test uses
  a fresh account, a fixture overriding both handlers and the empty UI.
- The amd64 Flow package has its own Debian version. Pin the upstream asset
  and SHA-256 together. The repack drops the shared MIME cache and retains
  the executable, icon, launcher and license files. If testing from a local
  asset, set `A5OS_FLOW_DEB` to the absolute path of the original deb.
  Keep the package name in both the APT archive and client allowlist.
  For another architecture, first provide a compatible build and verify it.

- Keep Ghostty in the desktop dependencies and preserve its terminal alternative.
  Exercise the [terminal fixtures](tests/terminal.py) and Welcome terminal actions.
- New accounts get their browser, torrent, terminal, dock and wallpaper defaults
  from the packages, never from a script that edits an account. The one-time
  [terminal profile](packages/a5os-desktop/usr/share/a5os/terminal.py) leaves existing dotfiles alone.
- The image has the system Flathub remote and no Flatpaks, because their source is
  incomplete. Keep the build's refusal of any Flatpak commit. An offline
  installation starts without a browser. [`browser_setup.py`](packages/a5os-desktop/usr/share/a5os/browser_setup.py)
  installs Chromium when a person asks, from Welcome or from the offer behind
  links, the shortcut and the dock pin. The offer's launcher shares its ID with the one that
  Flatpak exports and has to stay behind it in `XDG_DATA_DIRS`. Verify the Flathub
  origin, the exported launcher and the HTTP, HTTPS, HTML and XHTML defaults. Use
  a browser that is already there. Never provision Flatpaks from Debian maintainer scripts.
- A5OS Welcome replaces GNOME Initial Setup. Check that the Welcome service
  and a local account exist before removing the stock wizard. Installer
  images use the account created by the Rust installer. Preserve
  the live-session and system-account guards. Closing it saves the page
  in `$XDG_STATE_HOME/a5os/welcome`, normally `~/.local/state/a5os/welcome`.
  Skip and Finish record `done`. A manual launch remains available.
- Keep the order **Welcome → Appearance → Hardware → Accounts → Finish**.
  An older saved `Software` page resumes at Accounts. Finish summarizes
  the appearance and dock position. Keep app selection out of Welcome.
  Define the preinstalled software in the package manifest. The former
  optional apps stay as they were on the target machine.
- Appearance changes are per user. Hardware’s **Additional drivers** action
  opens the NVIDIA review. Preserve confirmation before it installs drivers
  system-wide. Hand off authentication to Settings or
  the installed application.
- Exercise [Welcome's tests](tests/welcome.py) through `tests/check.sh`.
  Check forward navigation, saved progress including the retired page,
  Skip, Finish and manual reopening. Refresh the five first-run previews
  in `artwork/previews/` when the navigation or page content changes.

## Build and verification

Run commands from the A5OS root unless a component guide says otherwise.
The checks need only rootless Podman. They build and test in disposable
Debian 14 roots, described in [tests/debian](tests/debian/README.md).

```sh
./a5os --help
./a5os version
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
```

`build` recompiles native packages. `verify` compares an installed A5OS with
this checkout. Use `dist/SHA256SUMS` to identify the current build.
The directory can also contain older versions.

For a quick package inspection without installing anything, use the
versioned archive directly.

```sh
deb="dist/$(./a5os filename a5os-desktop)"
dpkg-deb --info "$deb"
dpkg-deb --contents "$deb"
```

### Test selection

| Command | What it exercises |
| --- | --- |
| `bash tests/check.sh` | Lint, desktop entry and unit validation, Welcome navigation and saved progress under Xvfb, repeated builds, signed channels, offline package install, upgrade, removal and restoration |
| `bash tests/packages.sh DIST` | Offline install, upgrade and removal of built packages, compared with the root before them |
| `bash tests/agent-defaults.sh` | Isolated worktree, virtual desktop, limits, diagnostic commands and systemd validation |
| `/usr/bin/python3 -I tests/agent-mcp.py` | Agent desktop tools on private desktops after a release build of `a5os-agent-mcp`. Add `browser` or `apps` to test Chromium or the installed apps |
| `tests/debian/run --root bash tests/browser.sh` | Links, HTML files, the shortcut and the pin without a browser, with another one, with a personal choice and after installing Chromium |
| `bash tests/agent-browser.sh` | `agent-browser` and `agent-playwright` with the system Flatpak, without access to the personal profile |
| `bash tests/apps-default.sh` | File handlers, packaged GTK activation, file editing, user choices, Player logout and [Wayland rendering](tests/apps-wayland.sh) |
| `bash tests/snapshot/run` | Snapshots for each APT client, limits, a nearly full disk, going back from the boot menu with another kernel, accounts, undo and power cuts, in a small guest with and without encryption. Needs KVM |
| `make windows` | Source-level desktop checks, including simulated device levels, recording power actions and an isolated lock prompt. Also run `bash tests/apps-wayland.sh` after building the packages |
| [Shell checks](docs/development.md#shell-integration) | Panel accessibility, media controls, notification actions, keyboard access, individual opt-outs and timed rollback on virtual displays |
| `bash lumen/tests/actions.sh` | Lumen actions with private clipboard, file provider and argument-recording fixtures for power, updates and command execution |
| `bash tests/flow-default.sh` | Offline Flow launch and fresh and customized torrent and magnet associations |
| `bash tests/screen-capture-default.sh` | Capture, annotation and GNOME shortcuts in a private Wayland session |
| `bash tests/sculta-default.sh` | Offline CLI and MCP exports and PNG preview from the package in `dist/` |
| `bash tests/harbor-default.sh` | Packaged Harbor in a private Wayland session, folder association, D-Bus activation, file selection, properties, search, accessibility and user overrides |
| `bash tests/lumen-default.sh` | Packaged Lumen and A5OS Dock in a private GNOME session, drag-to-pin, edge reveal, minimize and restore, app launch, window switching, workspace shortcuts, hidden launcher and grid, disable and re-enable |
| `bash tests/private-session.sh cargo test --locked --manifest-path harbor/Cargo.toml` | Harbor unit tests. One reads a remote address and needs GVfs on the bus. Use [the Harbor guide](https://github.com/a5os-project/harbor/blob/main/README.md) for component-specific graphical and integration checks |
| `(cd lumen && cargo test --workspace --locked --release)` | Launcher and search tests. See [the Lumen guide](https://github.com/a5os-project/lumen/blob/main/README.md) for benchmarks and GNOME input tests |

Build first for the packaged session tests. Run the tests relevant to the
change, add coverage for failure paths and run the complete integration
suite for package, installer or release changes. Keep Rust formatting and
Clippy checks aligned with the component guides.

`tests/check.sh` runs as an ordinary user on any host with rootless Podman. It
never reads or writes the host's packages. It runs `tests/repository.sh`, which
modifies fixture files deliberately to check rejection of corrupted metadata and
packages. The first run downloads the desktop's dependencies. Later runs reuse
them until the dependencies change. The package test simulates an installed Chromium.
A private GNOME session exercises the GUI without a real login. Verify
physical device compatibility, Secure Boot and encrypted-volume unlock
separately. Use a throwaway VM or authorized
test hardware and state what you exercised. For UI work, try the interaction and inspect captured
screens at normal and narrow sizes. Keep personal data out of screenshots.

## Release management

Every standard Horizon release is a **bootable ISO** built from the retained
candidate, published with its checksums, signatures, notices and
[corresponding source](docs/updates.md#source-and-notices). Follow
[the release procedure](docs/updates.md#standard-release-downloads) and use
`make release MEDIA=/path/to/prepared-media`. Keep APT metadata maintenance independent.

Publish only to the Debian archive. Keep the refusal of foreign suites
and package versions covered by `tests/suites.sh`.

See [docs/updates.md](docs/updates.md) for operator procedures. The release
script manages a local archive. Hosting it and granting clients trust are
separate actions.

1. Choose a newer version in Debian ordering when preparing a changed build
   for distribution. `./a5os version` prints the current value.
   `./a5os version NEW_VERSION` changes it. Preserve the `+debian14` suffix
   in Debian metadata. Use `./a5os version --public` for tags and
   [`./a5os filename`](docs/updates.md#release-filenames) for downloads.
   APT can skip a package whose installed version matches the proposed one.
2. Build and verify the complete set from one source snapshot. Keep the
   architecture, names and versions consistent across manifests, index
   generation and client package selection. Local SHA-256 sums detect
   corruption. Authenticate releases with the expected OpenPGP certificate.
3. `repo publish` targets testing. `repo promote` requires the exact tested
   version and reuses its package bytes for stable. Never replace a
   published version with different bytes. Ship fixes under a newer version.
   Run [`tests/updater.py`](docs/updates.md#check-the-automatic-updater) before
   promoting. A new dependency silently holds back automatic updates.
4. `repo status` checks signed metadata, package indexes and payloads.
   Monitor the 14-day metadata expiry. `repo refresh` renews signatures
   without a package version change. Keep old by-hash indexes and package
   files available to clients using earlier metadata.
5. The client takes an independently verified full fingerprint and public
   key. Preserve scoped `Signed-By` and package selection. Preview the source
   without `--apply`. A failed channel change must leave the previous
   configuration usable. Returning to stable can leave newer packages
   installed until stable catches up.
6. `./a5os updates` simulates upgrades of installed A5OS packages against
   cached APT indexes. `./a5os verify` compares an installation to the
   matching checkout. A later checkout or an already upgraded system may
   legitimately fail that exact comparison.

Use disposable keys and local file repositories for tests. Never ship
test trust, disable APT verification or infer release approval from a
passing build. Review third-party redistribution rights and notices before
distributing packages or installation media.

## ISO and handoff

Build media only with [`installer/image/build`](installer/README.md#build-the-image).
Change the pinned inputs together and keep the provenance check strict. Never
exempt a file to get a build through. Find out where it came from. Run `make installer-preview` with fictional details for UI work.
Keep the boot guards, stable disk identity checks and explicit F10 confirmation on Review.
Setup erases one whole disk or [uses free space](installer/README.md#use-free-space) beside another
system, each with [optional LUKS2 encryption](installer/README.md#disk-encryption). In free space it may write only to
partitions it created and to `EFI/debian`. Mount another system's ext4 only with `ro,noload`.
Use only disposable virtual disks for integration and test cancellation before writing. Run
`installer/tests/vm.sh`, `media.py`, `beside.py`, `installed.py` and `recovery.py`. Run NVIDIA detection on the installed
system so the build machine’s hardware cannot select its driver.
Check first boot, second-user login, networking, storage, UEFI, Secure Boot,
upgrades and removal. Revalidate
desktop schemas, extension compatibility and package relationships before
changing the supported Debian release.

Before handing off, inspect the final diff and new files in every affected
repository. Keep lockfiles, intentional generated artwork and vendor notices
with the changes that require them. Exclude build outputs, temporary homes,
signing keys, local snapshots and private logs. Check that the instructions
work from a clean checkout. Report what changed, tests run, any remaining
gaps and whether anything was installed or published.
