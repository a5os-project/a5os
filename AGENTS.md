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
| 3. First run | A5OS Welcome | Per-user progress, opt-in software and driver changes, sign-in through the relevant app |
| 4. Updates | [`release.py`](release.py) and signed APT channels | Immutable package versions and promotion of the exact tested artifacts |
| 5. Installation media | Future live desktop and graphical installer | Reuse the released packages and validate the installed system independently of the live session |

Report local archive builds, public hosting and installable media separately.
Describe only what is actually deployed and tested.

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
  replace the dock, set browser associations and remove Firefox.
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

Both profiles include the A5OS agent helpers. The dispatcher lives at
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
| Capture a local web page | `agent-browser URL` with a loopback URL |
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
| Desktop | [`packages/a5os-desktop/control.in`](packages/a5os-desktop/control.in) defines dependencies. Its adjacent `usr/` tree mirrors installed system paths |
| Workstation | [`packages/a5os-workstation/control.in`](packages/a5os-workstation/control.in) adds compilers, runtimes, CLI tools and rootless container tooling to Desktop |
| Harbor | [`harbor/`](harbor/README.md) contains the file manager, search provider and desktop integration. Its Debian builder is `harbor/scripts/build-deb` |
| Lumen | [`lumen/`](lumen/README.md) contains the Rust launcher and GNOME extension. `lumen/scripts/build-deb` supplies the launcher, service, extension and enablement default |
| Flow | [Debian builder](packages/flow-torrent/build-deb), [upstream packaging version](packages/flow-torrent/VERSION) and [association helper](packages/a5os-desktop/usr/share/a5os/flow.py) |
| Agent workspaces | [Dispatcher](packages/a5os-desktop/usr/bin/a5os-agent), [boot limits](packages/a5os-desktop/usr/share/a5os/agent-limits.py) and [installed guide](packages/a5os-desktop/usr/share/doc/a5os-desktop/agents.md) |
| First run | [`welcome.py`](packages/a5os-desktop/usr/share/a5os/welcome/welcome.py), adjacent `style.css`, `org.a5os.Welcome.desktop` and the [systemd user unit](packages/a5os-desktop/usr/lib/systemd/user/a5os-welcome.service) |
| GNOME and GDM | [`90_a5os.gschema.override`](packages/a5os-desktop/usr/share/glib-2.0/schemas/90_a5os.gschema.override) and [`check-defaults.py`](check-defaults.py) |
| Lifecycle | [`postinst`](packages/a5os-desktop/postinst), [`prerm`](packages/a5os-desktop/prerm), [`triggers`](packages/a5os-desktop/triggers) and [`dock.py`](packages/a5os-desktop/usr/share/a5os/dock.py) |
| Browser | [`browser.py`](packages/a5os-desktop/usr/share/a5os/browser.py) and [Ubuntu MIME defaults](packages/a5os-desktop/usr/share/ubuntu/applications/ubuntu-mimeapps.list) |
| Release | [`VERSION`](VERSION), [`release.py`](release.py), the package builders and [repository tests](tests/repository.sh) |

Both profiles install Desktop, Harbor, Lumen and Flow. Workstation adds a metapackage.
Applying Desktop again leaves installed workstation tools in place. The Desktop
package embeds the matching Workstation metapackage for Welcome. APT still
needs access to its dependencies.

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
  to generate the Plymouth watermark. It also renders 48 progress frames.
  Rebuild generated assets when their inputs change and inspect them
  at boot and login sizes. Keep screenshots under `artwork/previews/` current.
- The builder includes Plymouth spinner prompt assets and their copyright
  notice. The splash registers at priority 120 and requests an initramfs
  update. A manual selection wins. Check automatic selection, removal,
  manual selection and the unlock prompt when changing boot behavior.
- Fastfetch ships by default. Keep [its preset](packages/a5os-desktop/usr/share/fastfetch/presets/a5os.jsonc)
  consistent with the [optional Neofetch config](packages/a5os-desktop/usr/share/a5os/neofetch.conf).
  Installation creates the system Fastfetch link only when available.
  Removal deletes only the matching managed symlink.

### GNOME, applications and input

- Set defaults through GNOME schemas and Ubuntu session data. Existing
  personal settings normally win. Check a fresh account and a customized
  one. In-memory schema verification checks defaults independently of
  someone's saved preferences.
- Ubuntu 26.10 bundles Ubuntu Dock with required extensions. Keep the
  shared package. The desktop package diverts the stock dock files,
  settings override and session definition, then derives a session using
  **Dash to Dock**. The stock files under `/usr/share/a5os/stock` allow
  restoration offline. The GLib schema cache must reflect the diversion.
- The [vendored extension](packages/a5os-desktop/vendor/README.md) shares
  the system schema. Check the upstream archive, license, checksum,
  supported GNOME versions, schema and verifier together on version changes.
  The expected dock sits on the left with a 44 px icon limit, 85% opacity,
  auto-hide, intelligent hiding, click to minimize, no mounts and no Trash.
- Keep five fixed workspaces. Super+1 through Super+5 switch workspaces.
  Release the conflicting bindings in GNOME Shell and Dash to Dock. Bare
  Super opens Lumen and Super+A opens GNOME's grid. Disabling Lumen restores
  the normal Super action.
- Keep Harbor's desktop ID, folder MIME association, FileManager1 activation,
  application service, search provider and dock favorite consistent. Test
  **Show in Folder** and existing handler overrides. GNOME Files can remain
  installed. Avoid duplicate Shell search results.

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

- The transformation checks Chromium Snap, its launcher and the HTTP,
  HTTPS, HTML and XHTML defaults for a fresh account before removal of
  Firefox. It updates browser associations and Firefox favorites for the
  invoking non-root user. Other users' personal choices remain theirs.
- Preserve the Firefox Snap snapshot check before removing either Firefox
  package when the Snap exists. The snapshot covers Snap data only.
  APT uses `--no-remove` for installation. The separate browser operation
  uses targeted removals on a running target. Standalone Debian installation
  does not provision the Snap or remove Firefox. Package removal does not
  reverse the browser migration.
- Welcome runs after GNOME initial setup for Ubuntu desktop users. Preserve
  the live-session and system-account guards. Closing it saves the page
  in `$XDG_STATE_HOME/a5os/welcome`, normally `~/.local/state/a5os/welcome`.
  Skip and Finish record `done`. A manual launch remains available.
- Appearance changes are per user. Software installation affects the
  machine. Keep package selection allowlisted, simulate the selection with
  APT, show the review and request administrator approval only after consent.
  Driver installation requires confirmation. Hand off authentication to
  Settings or the installed application.

## Build and verification

Run commands from the A5OS root unless a component guide says otherwise.
Use Ubuntu Desktop 26.10 with the build and test dependencies listed in
[README.md](README.md). Check desktop-specific failures against the actual
session, GNOME versions, enabled Ubuntu archives and current APT indexes.

```sh
./a5os --help
./a5os version
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
./a5os plan desktop
./a5os plan workstation
```

`build` recompiles native packages. `plan` and `apply` can reuse native
packages in `dist/` after checksum verification. Rebuild after editing
Harbor or Lumen. An older archive with a matching version can otherwise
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
| `bash tests/check.sh` | Lint, desktop entry and unit validation, profile plans, Welcome under Xvfb, repeated builds, signed channels, offline package install, upgrade, removal and restoration |
| `bash tests/agent-defaults.sh` | Isolated worktree, virtual desktop, limits, diagnostic commands and systemd validation |
| `bash tests/flow-default.sh` | Offline Flow launch and fresh and customized torrent and magnet associations |
| `bash tests/harbor-default.sh` | Packaged Harbor in a private Wayland session, folder association, D-Bus activation, file selection, properties, search, accessibility and user overrides |
| `bash tests/lumen-default.sh` | Packaged Lumen and Dash to Dock in a private GNOME session, app launch, window switching, workspace shortcuts, app grid, disable and re-enable |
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
packages. The integration test may download missing Fastfetch dependencies
before the offline phase. Keep the host package database read-only.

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

## Future ISO and handoff

For stage 5, pin the Ubuntu image digest, package sources and A5OS package
versions. Validate an unattended install in a VM before building live media.
Keep the graphical installer reachable in the live session. Provision
Chromium and omit Firefox on the installed target, or arrange the browser
step on a booted target with snapd. Check first boot, second-user login,
networking, storage, UEFI, Secure Boot, upgrades and removal. Revalidate
desktop schemas, extension compatibility and package relationships before
changing the supported Ubuntu release.

Before handing off, inspect the final diff and new files in every affected
repository. Keep lockfiles, intentional generated artwork and vendor notices
with the changes that require them. Exclude build outputs, temporary homes,
signing keys, local snapshots and private logs. Check that the instructions
work from a clean checkout. Report what changed, tests run, any remaining
gaps and whether anything was installed or published.
