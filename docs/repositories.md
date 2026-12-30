# A5OS on GitHub

Keep **one A5OS source repository**. A contributor should be able to change
an app, its desktop integration and the upgrade test in one pull request.
One reviewed commit should identify everything needed to build a candidate.
The [APT archive](https://apt.a5os.dev/) serves signed packages and their
corresponding sources directly from the A5OS release server.

## Where a change belongs

| Change | Home | How it ships |
| --- | --- | --- |
| Settings, Preview, Editor, Player, Calculator, Disks, System Monitor, shared GTK controls and the agent bridge | [`apps/`](../apps/) | One Cargo workspace, one lockfile and one [`a5os-apps` builder](../apps/scripts/build-deb) |
| Files, search provider and file dialogs | [`harbor/`](../harbor/) | `a5os-harbor` and the [desktop portal tests](../tests/file-portal.sh) |
| Lumen, Dock and Screen Capture | [`lumen/`](../lumen/), [`screen-capture/`](../screen-capture/) and the [Shell extensions](../packages/a5os-desktop/usr/share/gnome-shell/extensions/) | `a5os-lumen` includes the dock client. Its bridge ships with the desktop. Capture has its own package |
| Session, sign-in, artwork, installer and updates | [`packages/`](../packages/), [`display-manager/`](../display-manager/), [`artwork/`](../artwork/), [`installer/`](../installer/), [`a5os`](../a5os) and [`release.py`](../release.py) | Desktop, greeter, session and session base, plus the tools that build, install and update the system |
| Flow application | [`andershfranzen/flow-torrent`](https://github.com/andershfranzen/flow-torrent) | Flow releases independently. A5OS owns the [repack](../packages/flow-torrent/), associations and integration tests |
| Sculta, Ghostty and GNOME portal | [Sculta](https://github.com/wrong-nebula/sculta) and [Ghostty](https://github.com/ghostty-org/ghostty) upstream, and Debian | Keep the [CLI repack](../packages/sculta/), [Ghostty build](../packages/ghostty/) and [portal changes](../packages/xdg-desktop-portal-gnome/) here |

The [release manifest](../release.py) ties eight packages to [`VERSION`](../VERSION).
Flow, Sculta, Ghostty, the portal and the NVIDIA module each have a separate Debian revision. All thirteen
travel through testing and stable together. Keep the upstream release,
checksum, packaging revision, notices and matching source in sync. Track
[Debian portal fixes](updates.md#gnome-portal-maintenance) explicitly.
Keep ordinary Debian dependencies in package metadata, Rust dependencies
in Cargo manifests and lockfiles, and Chromium on Flathub.

**Keep Harbor in the public checkout.** Track its files directly in the
A5OS tree. A development checkout can have a nested Git repository with
its own history. Preserve it and its worktrees. For new integrated work,
start from a normal A5OS clone or worktree. If importing a nested change,
review the outer diff and verify a clean A5OS checkout contains the source.
A gitlink would leave a normal clone without Files.

## When to split an app

Start a new desktop utility under `apps/`. Give it its own crate, launcher,
tests and README. If it needs a separate install or a smaller update, split
the Debian package first. That can happen inside the same repository.

Consider a separate repository when the app has users outside A5OS, a
maintainer who can release it independently and a tested interface that
lets the desktop take an upgrade later. [Harbor](../harbor/README.md#build-and-installation)
and [Lumen](../lumen/scripts/install) already support standalone installs.
Their portal and dock integrations still need coordinated desktop tests.
The [GTK library](../apps/ui/src/lib.rs) embeds CSS from the desktop package
at compile time.

For a split, preserve path history, publish a versioned source release and
pin that exact input in A5OS. Follow Flow's model. Keep the A5OS package
name, desktop IDs, integration tests and upgrade path here. Verify a fresh
clone, an offline candidate install and an upgrade from the previous release
before retiring the in-tree copy. Avoid two writable upstreams.

## GitHub workflow

1. Use `main` and short-lived branches. Keep one issue tracker for desktop
   and integration reports. Label by area, for example `area:files`,
   `area:apps`, `area:shell`, `area:installer` and `area:updates`. Route
   standalone Flow bugs upstream. Use a milestone for each A5OS candidate.
2. Maintainers can push directly to `main`. **Source checks** runs on
   pushes and on pull requests targeting `main`. The `main` branch blocks force pushes and deletion. Published `v*` tags cannot be changed
   or deleted. Keep archive publication and tag creation with maintainers.
3. Dependency alerts and [private reporting](../SECURITY.md) are enabled.
   Revisit mandatory reviews and `CODEOWNERS` when more maintainers join.
   The [MIT license](../LICENSE) covers original A5OS work. Verify the
   package maintainer address before distribution.
4. Run [`bash tests/source.sh`](../tests/source.sh) in a Git checkout with
   Cargo and Debian's `python3-apt`. It checks the builders, resolves the
   locked Rust dependencies and runs headless fixtures. Keep [desktop and
   candidate checks](development.md) on disposable Debian 14 systems.
   Keep signing keys off pull request runners.
5. Tag the tested commit as `v$(./a5os version --public)`, record its manifest in the GitHub
   prerelease and [promote the same bytes](updates.md#promote-and-distribute)
   through signed APT. Attach the [matching ISO](updates.md#standard-release-downloads)
   together with signed checksums and corresponding source. Use storage that
   accepts the full ISO size and link the source from the release page.

## Archive hosting

The release server hosts the APT archives and the
[installer downloads](https://downloads.a5os.dev/). The Debian channels use the release server for packages and
corresponding source. GitHub hosts the source project and release announcements.
Preserve access to historical source inventories when retiring downloads.

| Line | Address | How it gets there |
| --- | --- | --- |
| Debian 14 | `https://apt.a5os.dev/debian` | [Uploaded and checked by `builder/serve`](updates.md#promote-and-distribute) |
| Earlier source inventories | [Source code and licenses](https://apt.a5os.dev/#source) | Historical files only. The previous update suites are retired. |
