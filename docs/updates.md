# A5OS updates

A5OS installs from its ISO and updates through APT. Debian 14 supplies the base
system and its security updates from Debian's own sources. A5OS adds one signed
source with its own packages: the desktop, Files, Lumen, a5snap, the
apps, sign-in, the session and its base, Flow, Sculta, the GNOME portal and
Ghostty. The same source carries NVIDIA's driver for computers that need it.

The [signed archive](https://apt.a5os.dev/debian/) lists the current Stable and Testing
builds. Choose **Stable** for everyday use or **Testing** for a disposable VM.
A fresh installation subscribes to Stable. To skip that, switch A5OS updates
off on the installer's Review screen. Neither choice needs a connection.

## What’s new in a release

When the desktop has an update, the notification names the Horizon build.
Open **Settings → Updates → Check for Updates** to read its highlights and fixes.
**Package Details** lists A5OS and Debian packages together. The estimated
download sums the listed packages that can be installed. Cached files and
additional dependencies can change the total. If metadata is missing, the
package list still works. Installation requires the same confirmation.

After installation, **What’s New in This Version** keeps the notes available
offline, including for automatic upgrades. People upgrading from an older
Settings without this view can read the notes after reopening the updated app.

## Daily updates

Open **Settings → Updates** to change the A5OS channel for everyone. Choose
**Off** to unsubscribe. Debian's sources, installed packages and personal
settings stay in place. Returning from Testing to Stable keeps newer versions
installed until Stable catches up. Settings asks for administrator
authorization and checks a new source with APT before replacing the old one.
A failed check leaves the source as it was.

The desktop package carries the [Stable source](../packages/a5os-desktop/usr/share/a5os/stable.sources)
with the archive address, the package list and the public certificate. Its
primary fingerprint is `70008C67B20C96DF473143043A516ABD59B839C7`. Trust comes
from the installation media or a verified source checkout. The certificate
grants no trust to other sources.

`a5os-updates.timer` checks **A5OS and Debian** daily, with a random delay of up to
an hour. It catches up after a missed run and tries again after three hours if a
part fails. Each account gets one notification per set of new versions. The run
covers Debian also without an A5OS subscription. To look into it, run
`systemctl list-timers a5os-updates.timer` and `journalctl -u a5os-updates.service`.

| What | Default | How it installs |
| --- | --- | --- |
| Debian security fixes, from `forky-security` | **Automatic** | Debian's `unattended-upgrade`, limited to that archive. A fix may bring packages it needs |
| Other Debian updates | Announced daily | **Check for Updates** in Settings |
| A5OS updates | Announced daily | **Check for Updates**, or automatically once enabled |

**While Debian 14 is in testing, `forky-security` is nearly empty.** Most security
fixes then arrive as ordinary updates of forky. The notification says so. Install
those updates regularly.

**Install Debian Security Updates Automatically** controls the first row. It never
restarts the computer. When a fix needs a restart, for example a new kernel, a
notification asks for one. Kernels and drivers pass the same checks as in any
update: a driver that does not build stops the transaction before anything
changes, and an unknown GNOME Shell makes the session use A5OS's reviewed lock
screen. The limit is set in `/etc/apt/apt.conf.d/52a5os-updates`. Debian's stock
configuration would install every update of forky, so keep that file.

**Install A5OS Updates Automatically** starts off. When enabled, the daily check
upgrades installed A5OS packages from the selected channel. It respects holds,
keeps local configuration files, never restarts the computer and **never adds
or removes a package**. Changing the channel or unsubscribing switches it off.

**An update that a power cut interrupted finishes by itself.** APT refuses every
installation until then. `a5os-updates-resume.service` completes it after the next
start, and the daily check tries again if that fails. It never removes a package.
By hand, run `sudo dpkg --configure -a` and then `sudo apt --fix-broken install`.

**On Btrfs, APT takes a [snapshot](snapshots.md) before it changes packages.** After
someone goes back to one, automatic installation pauses for seven days. The checks
and notifications continue.

Removing `a5os-desktop` hands the work back to Debian's own timers, with the same
limit and your choice intact.

### When a check fails

Every part of the run is recorded. A failed part does not stop the others.

- **A failed installation** is announced as *Updates could not be installed*.
- **No successful check for three days** brings *Updates have not been checked*,
  again each week while it lasts, and a warning in Settings. It names A5OS, Debian
  or both. A computer that was switched off does not count as a failure.

### When an update is kept back

An A5OS update that needs another package, even a recommended one, is not
installed automatically. Packages pinned to the same version wait with it.
The notification then reads **Updates need your review** and names them.
Select **Check for Updates** in Settings to see what would change and install it.

```sh
/usr/share/a5os/updates.py status
```

prints the subscription. Further lines name packages kept back, the choice for
security updates and checks that are overdue.

## Choose the right updater

| Software | Update path |
| --- | --- |
| Debian and A5OS packages | **Settings → Updates** checks the configured APT sources with PackageKit. `./a5os updates` previews only installed A5OS packages. |
| Chromium and other system Flatpaks | **A5OS Software → Updates** or `flatpak update --system`. |
| Flatpaks installed for one account | **A5OS Software → Updates** or `flatpak update --user` as that user. |
| Device firmware | **Firmware**, from Lumen or the Hardware page of Welcome. |

APT channels leave Flathub unchanged. A new installation has the `flathub` remote
and no Flatpaks. Chromium, installed through Welcome, is
`org.chromium.Chromium` on the stable branch. To check it without changing
anything, run

```sh
flatpak remotes --system --show-disabled --columns=name,url,options
flatpak info --system --show-origin org.chromium.Chromium stable
```

Look for an enabled `flathub` remote and the origin `flathub`. The packaged
[repository definition](../packages/a5os-desktop/usr/share/a5os/flathub.flatpakrepo)
carries the signing key `6E5C 05D9 79C7 6DAF 93C0 8135 4184 DD4D 907A 7CAE`.

## Choose a channel

| Channel | APT suite | Intended use |
| --- | --- | --- |
| Stable | `forky-stable` | Builds that passed testing and explicit promotion |
| Testing | `forky-testing` | The next candidate, in disposable environments |

Both suites target Debian 14 on amd64. The same package bytes move from Testing
to Stable.

**Earlier versions** — The 0.18 update suites have been retired.
Debian clients use `https://apt.a5os.dev/debian`. There is no in-place
upgrade from 0.18 to 0.19. Back up your files before a fresh installation.
Keep the [source inventories](https://apt.a5os.dev/#source) available.

## Subscribe an installed machine

For the official archive, use Settings. The command line also works for a
separately managed archive. Obtain the publisher's public key and confirm its
**full primary fingerprint through a separate trusted channel**. A key and
fingerprint from the same unverified server prove nothing. Replace the example
values.

```sh
archive=https://packages.example.org/a5os
fingerprint=REPLACE_WITH_VERIFIED_PRIMARY_FINGERPRINT
key="$HOME/Downloads/a5os-archive-keyring.gpg"
gpg --show-keys --with-fingerprint "$key"
./a5os channel stable "$archive" --key "$key" --fingerprint "$fingerprint"
```

Check the printed URL and suite. The source embeds the certificate, and its
`Include` line limits it to the A5OS packages and the pinned NVIDIA files. APT
ignores anything else that the archive might contain. Then enable it and preview.

```sh
sudo ./a5os channel stable "$archive" --key "$key" --fingerprint "$fingerprint" --apply
./a5os updates
```

`--apply` has APT fetch and verify the source before installing it as
`/etc/apt/sources.list.d/a5os.sources`. It refuses to overwrite a file it does
not manage, and installs no packages. To restrict an upgrade to A5OS, run

```sh
sudo apt-get --only-upgrade install $(./a5os filename | cut -d_ -f1)
```

Sign out and back in after changes to GNOME Shell or its extensions. Restart
after kernel or boot changes.

To unsubscribe on the command line, check that the file starts with
`# Managed by A5OS`, remove it and run `sudo apt-get update`. To maintain the
file yourself, remove that first line. A5OS then leaves it alone.

## Release filenames

The public version names downloads, tags, candidate directories and pool paths.
`VERSION`, control files and signed metadata keep the full Debian version.
`0.19.0+debian14.2` has public version `0.19.0-2` and tag `v0.19.0-2`.

```sh
./a5os version --public
./a5os filename source
./a5os filename iso
./a5os filename a5os-harbor
./a5os filename
```

The last command lists the thirteen packages that A5OS builds. Flow, Sculta, the
portal, Ghostty and the NVIDIA module keep their own revisions. Keep earlier download paths, signed
manifests and by-hash indexes for clients with older metadata.

## Standard release downloads

A release is one **bootable ISO** with its checksums, signatures,
[notices and corresponding source](#source-and-notices). The packages in the
archive are the same files the ISO was built from.

1. Run `agent-job make candidate` on the release checkout. Keep the package
   directory and the original `dist/SHA256SUMS`.
2. Build the [installer inputs](../installer/README.md#release-inputs) from that
   candidate. Keep its [package records](#debian-packages-in-an-iso).
3. Assemble the ISO as an ordinary user.

```sh
agent-job bash tests/release-downloads.sh
agent-job make release MEDIA=/path/to/prepared-media
version=$(./a5os version --public)
(cd "dist/releases/$version" && sha256sum --strict --check SHA256SUMS)
```

The [release builder](../installer/release.py) checks the package records and the
desktop payload, writes the ISO and its checksums and moves them into place in
one rename. It refuses to overwrite an existing release.

4. Run the [full ISO test](../installer/README.md#time-a-full-iso) on that file.
5. [Collect the source and notices](#source-and-notices).
6. Sign `SHA256SUMS` and the ISO's `.sha256` file with the release key. Publish
   the ISO, checksums, signatures, notices and source together under one tag.
   If any part is missing, hold the release.

## Prepare release notes

Every push to A5OS `main` starts the [Release notes workflow](https://github.com/a5os-project/a5os/actions/workflows/release-notes.yml).
Its run records the exact previous commit and shows a retrieval command.
After **Source** succeeds for the pushed commit, the [private worker](../builder/README.md#private-release-notes)
picks up each request separately. Allow five minutes for pickup. From a
checkout with `a5os.builder` configured, read the latest nonempty draft with

```sh
./builder/notes
./builder/notes --json
```

Pass a numeric Release notes run ID for a specific push. To summarize
several pushes together, use **Run workflow** on `main` with the full commit
ID of an earlier A5OS revision. This creates a separate request. A green
Release notes run means GitHub recorded the request. The draft stays on the
homelab and is available over SSH.

The [collector](../packages/ai-notes.py) compares the old and new OS trees.
When a pin changes in [components.lock](../components.lock), it compares
those exact revisions in Apps, Horizon UI, Files, Lumen or a5snap. A push to
an app repository enters the draft when the OS picks up its revision.
It samples up to 500 non-merge commit messages per project, changed interface
labels and file names. It skips common maintenance files. A push with only
documentation, tests or release notes needs no model run.

The worker sends a bounded selection of public Git evidence through a5proxy
to the configured model provider. It requests structured output with storage
disabled and validates the response with the package validator. This uses
the provider's quota. For offline suggestions from OS commit subjects, run

```sh
python3 -I packages/notes.py --before "$(git rev-parse origin/main)"
```

Check each claim against the changes. A draft can miss features, mistake
a suggestion for a requirement or describe a new installation as an upgrade.
Edit the suggestions into short, user-facing sentences and combine them
with earlier changes in `notes/<VERSION>.json`. Use the full Debian version,
as in [Build 3.5](../notes/0.19.0+debian14.3.5.json). Include both
`highlights` and `fixes` arrays. Either may be empty. Each has room for six
distinct plain-text lines of up to 180 characters each. Check the result with
`python3 -I packages/notes.py` and commit the file with the release.

Source checks validate the files. A build without a matching file omits
notes. The builder embeds reviewed text in the desktop package’s
`X-A5OS-Notes` field for the signed APT index and installs the same text in
`/usr/share/a5os/whats-new.json`. This works from a source archive without
Git history. The workflow never commits a draft, signs packages or changes
a channel. Follow the normal publication and promotion steps below.

## Publish a Lumen or apps update to Testing

Use `--lumen-only` for compatible launcher, web app and dock changes.
For Settings and the other applications in `a5os-apps`, substitute
`--apps-only` and `dist/apps-only` throughout. Use a full build for changes
that also need a new desktop package, such as a dock bridge change.

Check the signed Testing index with `./a5os repo status`. Both packages
share one sequence of point revisions on the current desktop. For example,
after an apps update to 3.5.1 on desktop 3.5, use 3.5.2 for Lumen. Commit
the new VERSION, reviewed notes and source pins before building. The Lumen
build prepares only the pinned Lumen repository.

```sh
./a5os build --lumen-only
cp dist/lumen-only/SHA256SUMS first-lumen
./a5os build --lumen-only
cmp first-lumen dist/lumen-only/SHA256SUMS
rm first-lumen
packages/sources.py --lumen-only --packages dist/lumen-only/SHA256SUMS "$root/source/$(./a5os version --public)"
```

Check the package and sign the source inventory as for a full build. Use
`./a5os repo publish --lumen-only --root "$root" --signer "$signer"`. Check
that only the `a5os-lumen` paragraph changed and simulate the upgrade against
the preceding Testing index. The signed release version tracks the latest
point revision. Every other package keeps its existing version, pool and
source offer. Keep the updated archive verifier on the upload and hosting
machines, including for renewals. A later full release must exceed the
latest point revision.

## Publish a build

Use a dedicated release environment with `python3-apt`, `dpkg-dev`, `gnupg` and
`gpgv`. Keep private keys, revocation certificates and passphrases outside the
checkout and the archive. Tests create and destroy their own short-lived key.

1. Start from a clean, reviewed revision on Debian 14. Record the commit, APT
   snapshot, toolchain and vendor updates.
2. Set a strictly newer version, for example `./a5os version 0.19.0+debian14.2`,
   and commit it. Versions of the Ubuntu line are refused. Flow, Sculta, the
   portal, Ghostty and the NVIDIA module have their own `VERSION`. Advance it with any change.
3. Build twice, compare the checksums and run the test suite.
4. Publish to a durable **local archive directory** and reuse it for later
   builds, so that version history and by-hash files survive.

```sh
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
signer=REPLACE_WITH_PRIMARY_FINGERPRINT
root="$HOME/a5os-debian-archive"
./a5os repo publish --root "$root" --signer "$signer"
./a5os repo status --root "$root" --signer "$signer"
```

Publishing always targets Testing. It checks names, architectures, versions and
SHA-256 values before signing. It refuses different bytes under an existing
version, a repack of an Ubuntu package and any package that asks for GDM.

Keep this archive in its own directory. The publisher refuses one that holds the
retired suites. Never redirect old APT clients to Debian packages.

### Check the automatic updater

The updater keeps a package back when it needs a new one, and exact version pins
hold back the rest. One added dependency can therefore stop a sign-in fix
from reaching anyone, while APT reports success. Run this before every promotion,
in a forky container or VM with the archive mounted read-only.

```sh
tests/updater.py --root "$root" --signer "$signer"
```

It builds a simulated system from the published Stable release, with and without
recommended packages, runs the updater's own command against the Testing
candidate and fails if any A5OS package stays behind or GDM would be offered.
Without arguments it runs only its fixture, as the test suite does. The first
Debian release has nothing to compare with.

If it fails, remove the new dependency, make it a suggestion or put the feature
behind a check for the program. A recommendation keeps the update back as well. If the dependency is unavoidable, decide on it
explicitly and tell users that this update needs a review.

### Change the package set

To add or drop a package, update `PACKAGES` in [release.py](../release.py), the
`Include` line in [stable.sources](../packages/a5os-desktop/usr/share/a5os/stable.sources)
and `CURRENT` in [apt-source.py](../packages/apt-source.py). After the first public
release, also add the old list to `PREVIOUS` there and teach `check_index` which
versions lack the package. Lumen carries that migration, because it installs
even while the old list hides the new package.

### Ship an NVIDIA driver

The archive carries NVIDIA's own driver packages unmodified, with their original
names, versions and bytes. [`packages/nvidia/files`](../packages/nvidia/files) pins
each by SHA-256, and clients accept exactly that list. The packages go into
`pool/nvidia/VERSION`, which all releases with the same driver share.

The command `nvidia-smi` comes from `nvidia-driver-cuda`. The identically
named `nvidia-smi` package in the 620 series is empty. Include `nvidia-settings`
and its launcher. Setup and the guided driver review request both tools.
On Build 3.1, the automatic updater can update the core driver without
adding these packages. After the Lumen update extends the managed package
list, existing NVIDIA users can add them with
`sudo apt install nvidia-driver-cuda nvidia-settings`. Keep custom lists intact.
Test the offline transaction with `tests/nvidia-install.sh` and check both
utilities on a real card.

A driver, its module source and our prebuilt `a5os-nvidia` module **move together
in one release**. Publishing stops unless `nvidia-driver`,
`nvidia-kernel-open-dkms` and [`VERSION`](../packages/nvidia/VERSION) name the
same driver version.

1. Set `VERSION` to the driver's version plus `+a5os1` and run
   [`packages/nvidia/pin`](../packages/nvidia/pin). It checks the signature of
   NVIDIA's package index and writes the complete list.
2. Run `packages/nvidia/fetch`. It confirms the pins against the signed index,
   downloads over HTTPS and verifies every file into `dist/nvidia`. Set
   `A5OS_NVIDIA_CACHE` to keep the files elsewhere.
3. Read the license agreement for changes. Distribution was approved for the
   terms of the 620 series. **Ask again if they differ.**
4. If a package name was added or dropped, follow
   [Change the package set](#change-the-package-set). An added package also keeps
   the driver back in automatic updates, so say so in the release notes.
5. Build, publish to Testing and check it on real cards before promoting.

[`build-deb`](../packages/nvidia/build-deb) compiles the module for the kernel of
the installed `linux-headers-amd64`. **A new Debian kernel needs a new `+a5osN`**
and a release, or computers compile the module themselves. An update first tries
that build before APT changes anything. If it fails, the update fails as a whole
and the working driver stays.

A kernel can also arrive before NVIDIA supports it. NVIDIA 620.70, for example,
does not compile for Linux 7.4. DKMS would then stop the kernel package and block
all later updates. [`nvidia-kernels`](../packages/nvidia/root/usr/lib/a5os/nvidia-kernels)
in `a5os-nvidia` builds the driver instead and lets such a kernel wait. The boot
menu starts the newest kernel with a working driver, APT keeps that kernel, and
one message explains it. The next driver or `a5os-nvidia` with a module for the
waiting kernel ends this by itself. `GRUB_DEFAULT` still wins.

An empty list publishes a release without the driver and without the module.

## Maintain the repackaged software

| Package | Built from | When to rebuild |
| --- | --- | --- |
| `xdg-desktop-portal-gnome` | Debian's binary package, pinned by SHA-256 | Any new Debian revision |
| `ghostty` | Upstream's signed source release, with the official Zig toolchain | Upstream releases and security notices |
| `flow-torrent` | Upstream's release commit, pinned by SHA-256 | Upstream releases |
| `a5os-sculta` | The two programs from upstream's release package | Upstream releases |
| `a5os-nvidia` | The open kernel modules in NVIDIA's pinned package | New drivers and new Debian kernels |

Each builder verifies its pinned inputs before unpacking them. Change the
version, the pins and the notices together. Flow is built here because its own
package contains startup code from Ubuntu's compiler, which the image check
rejects. Sculta's programs are fully static and carry none.

### GNOME portal maintenance

A5OS keeps Debian's GNOME portal but removes its file chooser and its dependency
on Nautilus. Files opens and saves instead, with GTK as a fallback. The session
base requires this exact revision, since a newer stock portal would bring
Nautilus back.

**Follow Debian's updates for this package.** Watch
[its tracker page](https://tracker.debian.org/pkg/xdg-desktop-portal-gnome) and
security notices. Read the changes, update `VERSION` and the SHA-256 in the
[builder](../packages/xdg-desktop-portal-gnome/build-deb), advance the A5OS
version and run the portal and update tests. Publish promptly.

### Starship maintenance

The [apps builder](../packages/a5os-apps/build-deb) includes a private copy of Starship
at `/usr/lib/a5os/starship`. Debian 14 does not currently package it. Update the
version and SHA-256 together in [fetch](../packages/starship/fetch) using the
[crates.io index](https://index.crates.io/st/ar/starship). The same check applies
to a local archive specified by `A5OS_STARSHIP_CRATE`. The [build](../packages/starship/stage)
uses the release crate’s lockfile and includes its license and dependency notices.
Advance the A5OS package version when changing a published prompt. Check the
packaged prompt and shell tools with `bash tests/terminal/session.sh` after
installing in a disposable guest.

### Ghostty maintenance

Debian has neither Ghostty nor a Zig compiler. The [builder](../packages/ghostty/build-deb)
uses the source release and the Zig release that it names, both pinned in
[`sources`](../packages/ghostty/sources) with every dependency.
[`fetch`](../packages/ghostty/fetch) downloads and verifies them into
`dist/ghostty/sources`. After that the build needs no network. Set
`A5OS_GHOSTTY_CACHE` to keep them elsewhere.

To update, check both signatures with `minisign` first. The keys are published on
[ghostty.org](https://ghostty.org/docs/install/build) and
[ziglang.org](https://ziglang.org/download/).

Each person who connected an AI client should first turn off its switches in
**Settings → AI**. Removal leaves the client's own configuration alone, so a
connection would otherwise point to commands that no longer exist.

```sh
minisign -Vm ghostty-1.4.0.tar.gz -P RWQlAjJC23149WL2sEpT/l0QKy7hMIFhYdQOFy0Z7z7PbneUgvlsnYcV
minisign -Vm zig-x86_64-linux-0.17.1.tar.xz -P RWSGOq2NVecA2UPNdBUZykf1CCb147pkmdtYxgb3Ti+JO/wCYvhbAb/U
```

Then take the new dependency list from the release's `build.zig.zon.txt`. The
second column of `sources` is the Zig package hash. Compare each with the one in
`build.zig.zon.json`. Update the [copyright file](../packages/ghostty/copyright)
for any dependency that changed.

## Source and notices

A5OS distributes other people's programs, in the archive and in the ISO. Their
licenses require notices, and many require the **corresponding source**. Whoever
distributes the binary has to offer the source. A link to Debian or to an
upstream repository is not enough: Debian testing drops old versions within
days, and the obligation lasts as long as the download is offered.

**Notices travel inside each package.** Rust links its crates statically, so
[`notices.py`](../packages/notices.py) writes their terms to
`/usr/share/doc/PACKAGE/third-party-licenses.gz` during the build, next to the
copyright file. Call it from the builder of any new Rust package.

**Source travels next to the binaries.** Collect it in a forky container or VM, as
an ordinary user, from the clean release commit with its `dist/`. The archive and
the ISO are separate downloads, so each needs its own. For the ISO, pass the
`a5os` directory of the prepared medium.

```sh
packages/ghostty/fetch
version=$(./a5os version --public)
agent-job packages/sources.py "$root/source/$version"
agent-job packages/sources.py dist/source-iso --media "$MEDIA/a5os"
```

Then sign each inventory with the release key.

```sh
gpg --armor --local-user "$signer" --detach-sign "$root/source/$version/SHA256SUMS"
```

| Output | Contents |
| --- | --- |
| `a5os/` | The A5OS commit, the five verified component exports and the exact crates from each lockfile |
| `ghostty/` | Every archive the package is built from, including the compiler |
| `cli-tools/` | [Pinned sources](../packages/cli-tools/fetch) for GitHub CLI and Hyperfine, plus Hyperfine’s locked crates |
| `starship/` | The verified Starship source archive and all crates from its lockfile |
| `flow/`, `sculta/` | The upstream commit of each release and its crates |
| `debian/` | The source package of every Debian binary that the download contains |
| `nvidia/VERSION/` | NVIDIA's license agreement and the complete source of its open kernel modules |
| `NOTICES.txt` | The crate notices of all programs in one file |
| `PACKAGES.sha256` | The packages that all of this belongs to |
| `SHA256SUMS` | Checksums of all of the above |

Link to the directory wherever the binaries are offered, and keep it for as long
as they are. The web host **refuses an archive with a pool that lacks its signed
source**, so this step cannot be forgotten. Mirrors that carry the files need the
source too.

### Debian packages in an ISO

An ISO contains Debian's own binaries, so A5OS becomes their distributor. The
[image build](../installer/README.md) pins two `snapshot.debian.org` timestamps
in `inputs.env` and records every package of both filesystems in
`console.packages.tsv` and `desktop.packages.tsv`. `sources.py` reads those
records, looks up the source of each exact version in Debian's signed indexes
for the same timestamps and downloads it with APT, which verifies it. That
includes sources named in `Built-Using`, whose code is copied into a binary, and
the boot chain, firmware and drivers. It stops if a single version is missing.

Check that the licenses in `non-free` and `non-free-firmware` allow
redistribution before adding a package to an image.

**NVIDIA's driver** is proprietary and has no source to offer. Include its license
agreement on the ISO and on the download page, next to the driver files. Its
kernel modules are open source under the MIT license and the GPL. The module
source, this repository's build script and the kernel source in `debian/`
together are the corresponding source of `a5os-nvidia`.

Leave `/usr/share/doc/*/copyright` in both images. It carries Debian's notices.

**The image contains no Flatpaks.** Flathub does not offer the complete source of its
runtimes and extensions, so A5OS could not pass it on. Each user downloads
Chromium from Flathub, which then distributes it. The image build fails if an app, a
runtime or any OSTree commit is in either filesystem, and `installer/release.py`
refuses media from older builds that recorded Flatpaks. Before adding one to the
image, collect the source of its exact commits, including the runtime, its
extensions and their patches.

### Sculta source distribution

Sculta is licensed under [GPL-3.0-or-later](https://www.gnu.org/licenses/gpl-3.0.html#section6).
Its programs are statically linked, so the corresponding source includes every
crate, which `sources.py` collects from the lockfile of the
[release commit](https://github.com/wrong-nebula/sculta/tree/6b63c235f32a2a57ebeb0b914f04cd6b4e669208).
This applies to the archive as well as the ISO.

## Promote and distribute

Finish the [download checks](#standard-release-downloads) and the
[updater check](#check-the-automatic-updater) first. Promote only the exact
version reviewed in Testing.

```sh
tested=$(./a5os version)
version=$(./a5os version --public)
manifest="$PWD/dist/$version/SHA256SUMS"
(cd "$root/pool/$version" && sha256sum --strict --check "$manifest") &&
(cd "dist/releases/$version" && sha256sum --strict --check SHA256SUMS) &&
tests/updater.py --root "$root" --signer "$signer" &&
./a5os repo promote "$tested" --root "$root" --signer "$signer" &&
./a5os repo status --root "$root" --signer "$signer"
```

Promotion verifies the Testing signature, indexes and hashes and signs new
Stable metadata over the same files. Nothing is built or uploaded.

To put it online, upload the complete archive and start the
[archive service](../builder/a5os-archive.service). It runs
[`serve`](../builder/serve) without network access, verifies every signature,
index, package and source file again, keeps every suite and file that clients may
still ask for, refuses older versions or dates and then switches the whole
archive in one step.

```sh
rsync -aH --delete --link-dest=/srv/a5os/debian/current "$root/" WEBHOST:/srv/a5os/debian/incoming/
ssh WEBHOST systemctl start a5os-archive.service
```

**First-time setup on the web host.** Create `/srv/a5os/debian` for an unprivileged
`a5os-debian` account, which also receives the upload. Install `builder/serve`,
`builder/check-archive.py`, `release.py` and `packages/nvidia/files` (as
`packages/nvidia/files`) under `/usr/local/lib/a5os-debian`, owned by root, and the
service unit. Serve `/srv/a5os/debian/current/` at `https://apt.a5os.dev/debian/`.
Preserve the separate historical source directory.

## The archive key

Clients trust the certificate inside their own package source. **It expires on
27 December 2028.** After that date, no client that still has it accepts any
update, so the replacement has to reach them long before.
`./a5os repo status` prints the date and asks for a renewal during the last year.

**Renewing** keeps the key and moves its expiry date. Plan it for 2027.

1. Extend the expiry with GnuPG on the release machine and back up the key.
2. Put the new certificate into `stable.sources` and `CERTIFICATE` in
   [apt-source.py](../packages/apt-source.py). Print it with `./a5os channel`.
3. Add the SHA-256 of the old block to `RETIRED_CERTIFICATES` there.
   `git show HEAD:packages/a5os-desktop/usr/share/a5os/stable.sources | sed '1,/^Signed-By:/d' | sha256sum`
   prints it.
4. Release as usual. Lumen exchanges exactly that block on each computer. Channel,
   package filter and automatic updates stay as they are. The next `publish` or
   `refresh` also puts the renewed certificate into the archive.

**Changing to a second key** needs an overlap, or every client is cut off at once.
The tools support it. No second key exists, and creating one is the owner's
decision.

1. Release a source that trusts both keys, as above, with
   `./a5os channel … --fingerprint OLD --fingerprint NEW`. Keep signing with the old
   one.
2. When enough time has passed for clients to update, sign with the new key:
   `./a5os repo refresh stable --signer NEW --trust OLD`, for both channels. Add
   `--trust OLD` to `builder/serve` on the web host. Clients that missed step 1 now
   fail, say so after three days and have to subscribe again.
3. Release a source with only the new key and drop `--trust`.

If the old key was stolen, do not wait. Tell users to subscribe again with the new
fingerprint, published somewhere other than the archive.

## Accepted risks

These were reviewed and accepted on 29 December 2026.

- **A mirror can hide a new release for up to 14 days.** Whoever controls the web
  host or the connection can keep serving older signed metadata until it expires.
  Clients accept it as current. They never accept changed packages.
- **Our pinned versions can delay Debian's fixes.** The session requires our
  revision of the GNOME portal. A Debian fix for it waits until A5OS ships the
  same fix. The [release health check](../tests/health.py) reports such fixes.
- **The package list is not a defense against a stolen signing key.** `Include`
  keeps the archive from offering other packages by mistake. Someone with the key
  can publish a harmful version of a listed package. Protect the key accordingly.

## Expiry and recovery

Signed metadata expires after **14 days**. Refresh each populated channel well
before that, for example weekly, and publish the result. A refresh keeps
versions and files unchanged.

```sh
./a5os repo refresh testing --root "$root" --signer "$signer"
./a5os repo refresh stable --root "$root" --signer "$signer"
./a5os repo status --root "$root" --signer "$signer"
```

- **Bad signature or changed key** · Stop distribution and verify the
  fingerprint and publisher independently. For a key change, use a separate
  archive directory and enroll the authenticated replacement explicitly.
- **Interrupted publication** · If the signed `InRelease` and its by-hash files
  are intact, refresh that suite. Otherwise restore a backup.
- **Defective release** · Publish a corrected build with a higher version. Never
  replace published bytes or bypass authentication and expiry checks.
- **Missing candidate** · Check `apt-cache policy a5os-desktop`, the clock, suite
  and key, then run `sudo apt-get update`. Keep Debian's `main`, `contrib`,
  `non-free` and `non-free-firmware` components enabled.

## Tests

| Test | What it proves |
| --- | --- |
| [`tests/repository.sh`](../tests/repository.sh) | Signing, tampering, renewal and channel changes with the real packages. Runs from [`check.sh`](../tests/check.sh) |
| [`tests/suites.sh`](../tests/suites.sh) | The Debian and Ubuntu lines never see each other's builds. Clients get NVIDIA's pinned files unchanged and nothing outside the list. The web host refuses bad uploads |
| [`tests/hosted-archive.py`](../tests/hosted-archive.py) | A source inventory lists exactly the files that exist |
| [`tests/updater.py`](../tests/updater.py) | The automatic updater keeps no A5OS package back |
| [`tests/security-updates.sh`](../tests/security-updates.sh) | Debian's real tool installs security fixes alone, a failed trial changes nothing, failures are recorded, and removal hands over to Debian |
| [`tests/archive-key.sh`](../tests/archive-key.sh) | An expired key is renewed and later replaced by a second one, without cutting off updated clients |
| [`tests/updates.py`](../tests/updates.py) | Subscription choices, consent, recorded failures, overdue checks and notifications |
| [`tests/release-packages.py`](../tests/release-packages.py) | Versions, filenames, indexes and the package list migration |

All of them use disposable keys and local files.

### GitHub CLI and Hyperfine

Debian 14 currently has no packages for these commands. The
[fetch script](../packages/cli-tools/fetch) pins the official amd64 GitHub CLI
package and both source archives. Update the matching hashes for each new
version. Build Hyperfine on Debian with its upstream Cargo.lock. For an
offline build, set `A5OS_CLI_INPUTS` to a directory with `gh.deb` and both
source archives named as in the script. Cargo needs its cache for the build
and license inventory. Local inputs pass the same checks.

The apps package installs the programs under `/usr/lib/a5os`. When a command
is missing, dpkg links it into `/usr/bin`. A separate package or administrator
can supply either command. Check both installation orders and purges with
[the command tests](../tests/top-package.sh).
