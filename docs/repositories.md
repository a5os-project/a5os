# A5OS on GitHub

Keep **one A5OS source repository**. A contributor should be able to change
an app, its desktop integration and the upgrade test in one pull request.
One reviewed commit should identify everything needed to build a candidate.
Move the growing download archive to separate storage first.

Through [`ada7f21`](https://github.com/andershfranzen/a5os/commit/ada7f21b365999df6e55d442fce72f49102f97cc),
19 of 22 changes between consecutive build versions touched multiple
top-level directories. This compares snapshots along the first parent of
`main`, excluding `docs/` and `tests/`. Of the 13 changes involving `apps/`,
12 also touched `packages/`. The exception was a System Monitor update.

## Where a change belongs

| Change | Home | How it ships |
| --- | --- | --- |
| Settings, Preview, Editor, Player, Calculator, Disks, System Monitor, shared GTK controls and the agent bridge | [`apps/`](../apps/) | One Cargo workspace, one lockfile and one [`a5os-apps` builder](../apps/scripts/build-deb) |
| Files, search provider and file dialogs | [`harbor/`](../harbor/) | `a5os-harbor` and the [desktop portal tests](../tests/file-portal.sh) |
| Lumen, Dock and Screen Capture | [`lumen/`](../lumen/), [`screen-capture/`](../screen-capture/) and the [Shell extensions](../packages/a5os-desktop/usr/share/gnome-shell/extensions/) | `a5os-lumen` includes the dock client. Its bridge ships with the desktop. Capture has its own package |
| Session, sign-in, artwork, installer, transformation and updates | [`packages/`](../packages/), [`display-manager/`](../display-manager/), [`artwork/`](../artwork/), [`installer/`](../installer/), [`a5os`](../a5os) and [`release.py`](../release.py) | Desktop, greeter and session base, plus the tools that build, install and update the system |
| Flow application | [`andershfranzen/flow-torrent`](https://github.com/andershfranzen/flow-torrent) | Flow releases independently. A5OS owns the [repack](../packages/flow-torrent/), associations and integration tests |
| Sculta and GNOME portal | [Sculta upstream](https://github.com/wrong-nebula/sculta) and Ubuntu | Keep the [CLI repack](../packages/sculta/) and [portal changes](../packages/xdg-desktop-portal-gnome/) here |

The [release manifest](../release.py) ties seven packages to [`VERSION`](../VERSION).
Flow, Sculta and the portal each have a separate Debian revision. All ten
travel through testing and stable together. Keep the upstream release,
checksum, packaging revision, notices and matching source in sync. Track
[Ubuntu portal fixes](updates.md#gnome-portal-maintenance) explicitly.
Keep ordinary Ubuntu dependencies in package metadata, Rust dependencies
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
2. Block force pushes and deletion on `main` and `gh-pages`. After the
   **Source checks** job passes on GitHub, require pull requests and that
   check for `main`. Restrict archive publication and creation of `v*` tags
   to release maintainers. Prevent release tags from being changed or deleted.
3. Enable dependency alerts and private vulnerability reporting. Assign
   path reviewers with `CODEOWNERS` once there are other maintainers with
   write access. Require independent approval when a second reviewer is
   available. The [MIT license](../LICENSE) covers original A5OS work.
   Verify the package maintainer address before distribution.
4. Run [`bash tests/source.sh`](../tests/source.sh) in a Git checkout with
   Cargo and Ubuntu's `python3-apt`. It checks the builders, resolves the
   locked Rust dependencies and runs headless fixtures. Keep [desktop and
   candidate checks](development.md) on disposable Ubuntu 26.10 systems.
   Keep signing keys off pull request runners.
5. Tag the tested commit as `v<VERSION>`, record its manifest in the GitHub
   prerelease and [promote the same bytes](updates.md#promote-and-distribute)
   through signed APT. Keep ISO availability explicit.

## Move the archive first

[The organization](https://github.com/a5os-project) hosts the public
project profile. Keep the source repository and its testing archive under
`andershfranzen/a5os` until a project domain and replacement hosting are ready.

At `main` revision `0a468f7` and `gh-pages` revision `f5daa0b`, fresh GitHub
clones stored 213.40 MiB of packed objects by default and 64.96 MiB with
[`--single-branch`](../README.md#2-install-build-tools-and-get-the-source).
The latter keeps all of `main`. Most of the extra data is matching source
archives for distributed binaries. Those downloads need a durable home.

1. Keep the [existing testing URL](https://andershfranzen.github.io/a5os/)
   working. [GitHub Pages caps a published site at 1 GB](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits).
   Put the archive on HTTPS object storage under a project-controlled
   domain. Copy the full pool, by-hash indexes, signed metadata, public key
   and [corresponding sources](updates.md#sculta-source-distribution).
   Verify signatures, package hashes and downloads before advertising it.
2. Serve both URLs during migration. Refresh signed metadata before its
   14-day expiry. Test an existing subscriber and a clean VM with the
   [channel procedure](updates.md#subscribe-an-installed-machine), keeping
   the verified fingerprint. Announce the switch and keep the original
   feed available for rollback and existing release links.
3. Before retiring Pages, update historical release links and back up the
   publication branch outside the source repository. Default clones will
   keep fetching it as long as it remains a remote branch. Retire it only
   after verifying the replacement and completing the subscriber migration.
4. For shared ownership, [transfer the existing repository](https://docs.github.com/en/repositories/creating-and-managing-repositories/transferring-a-repository)
   to an A5OS organization. **GitHub does not redirect Pages sites on
   transfer.** Keep the repository name `a5os`, give maintainers write access
   and reserve publication for the release team. Update clone instructions
   and verify tags, assets, permissions and client upgrades. Keep Flow
   independent. Add a website repository only if it needs its own deployment.
