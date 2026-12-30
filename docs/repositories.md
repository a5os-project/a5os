# A5OS on GitHub

A5OS builds a desktop from six repositories. The OS commit records every
application revision and source digest in [components.lock](../components.lock).
Each application has its own Cargo lockfile and Rust checks.

| Repository | Work here | Build path in A5OS |
| --- | --- | --- |
| [a5os](https://github.com/a5os-project/a5os) | Session, Shell bridges, services, agents, artwork, sign-in, installer, Debian packaging and releases | [desktop](../desktop/), [packages](../packages/) and integration tests |
| [a5os-apps](https://github.com/a5os-project/a5os-apps) | Settings, Software, Calculator, Disks, Editor, Player, Preview, System Monitor, a5top, action catalog and client libraries | `apps/` |
| [a5os-ui](https://github.com/a5os-project/a5os-ui) | Horizon GTK controls, styles, accent colors and gallery | `a5os-ui/` |
| [harbor](https://github.com/a5os-project/harbor) | Files, search provider, archives and file chooser | `harbor/` |
| [lumen](https://github.com/a5os-project/lumen) | Launcher, search, Ask and dock client | `lumen/` |
| [a5snap](https://github.com/a5os-project/a5snap) | Screenshots, annotation editor and capture extension | `a5snap/` |

## Develop an app

Clone its repository separately. For example, to work on Calculator, run

```sh
git clone https://github.com/a5os-project/a5os-apps.git
cd a5os-apps
cargo test --locked -p a5os-calculator
```

Commit changes in the owning repository. Keep desktop policy, integration
tests and package builders in A5OS. The desktop workspace builds the tray,
dictation, broker, agent tools, session generator, switcher and tiling.
The [apps builder](../packages/a5os-apps/build-deb) stages programs from
both Rust workspaces in the existing package. a5snap keeps the
`a5os-screen-capture` Debian package, desktop ID, extension UUID and
D-Bus interface. The old command forwards to `a5snap`.

## Assemble a desktop

Run `make sources` in the OS checkout. The [source helper](../packages/components.py)
fetches each exact public commit, verifies a SHA-256 digest of file names,
contents and executable bits and places an export at the path above.
`./a5os build` includes this step, even from a Git archive. The exported
directories are ignored by Git. Keep development clones outside those
directories. The helper stops on a stale or edited export and leaves it
untouched. Move it aside before fetching a replacement.

To change a pin after publishing and checking the app commit, use its full
40-character commit ID. For example, from the OS root, with the verified
a5snap revision in `commit`, run

```sh
packages/components.py --pin a5snap "$commit"
# Move any previous a5snap/ export aside before continuing.
make sources
packages/components.py --offline
bash tests/source.sh
```

When a shared library changes, update the Git revisions and Cargo lockfiles
of its consumers first. The source checks compare those revisions with the
OS pins and compare the GTK styles, branding and client fixtures with the
desktop assets. Review the pin changes alongside the integration tests.
Run [desktop and candidate checks](development.md) before publishing a
release. The [source offer](updates.md#source-and-notices) includes all
five exports at their build paths and the vendored Rust dependencies.

The [release manifest](../release.py) ties eight packages to [`VERSION`](../VERSION).
Flow, Sculta, Ghostty, the portal and the NVIDIA module each have a separate Debian revision. All thirteen
travel through testing and stable together. Keep the upstream release,
checksum, packaging revision, notices and matching source in sync. Track
[Debian portal fixes](updates.md#gnome-portal-maintenance) explicitly.
Keep ordinary Debian dependencies in package metadata, Rust dependencies
in Cargo manifests and lockfiles, and Chromium on Flathub.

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
