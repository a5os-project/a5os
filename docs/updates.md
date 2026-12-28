# A5OS updates

A5OS uses APT for the desktop, Files, Lumen, Screen Capture, desktop apps, sign-in, Flow and Sculta.
Ubuntu continues to supply the base system and security updates. The A5OS
transformation leaves Ubuntu's sources in place.

**Status** · The archive commands operate locally. The separate
[GitHub Pages testing archive](https://andershfranzen.github.io/a5os/)
can serve an earlier build than `main`. Check its version and expiry before
testing in a disposable VM. A source installation subscribes to no channel.
Use [the source installation](../README.md#install-a5os) for the current
development tree. See the [archive migration plan](repositories.md#move-the-archive-first)
before moving the GitHub repository.

## Choose the right updater

| Software | Update path |
| --- | --- |
| Ubuntu and subscribed A5OS packages | **Settings → Updates** checks configured APT sources with PackageKit. `./a5os updates` previews only the installed A5OS packages. |
| A5OS built from GitHub | Follow the [source update](../README.md#updates). Rebuild before reviewing the plan. |
| Chromium and other system Flatpaks | Open **Software → Updates** or run `flatpak update --system`. |
| Flatpaks installed for one account | Run `flatpak update --user` as that user. |
| Supported device firmware | Open **Firmware** from Lumen or the Hardware page of Welcome. Follow fwupd's instructions for the device. |

Switching APT channels leaves Flathub unchanged. The system browser is
`org.chromium.Chromium` on the stable branch. To check the configured
remote, installed branch and origin without installing anything, run

```sh
flatpak remotes --system --show-disabled --columns=name,url,options
flatpak list --system --app --columns=application,branch,origin
flatpak info --system --show-origin org.chromium.Chromium stable
```

Look for an enabled `flathub` remote and the origin `flathub`. A disabled
remote, an unexpected URL, disabled signature checks or a different browser
origin stops provisioning for administrator review. A personal Chromium
installation does not satisfy the system browser check.

## Choose a channel

| Channel | APT suite | Intended use |
| --- | --- | --- |
| Stable | `stonking-stable` | Install a build that has passed testing and explicit promotion |
| Testing | `stonking-testing` | Check the next candidate in disposable environments |

Both suites target Ubuntu Desktop 26.10 on amd64. The same package bytes move
from testing to stable. A new testing build can be published while stable
stays on an earlier version. **Horizon** is the release name. Package version
ordering decides which updates APT offers.

## Subscribe an installed machine

Use an already transformed A5OS machine. Obtain the publisher's public key
file and confirm its **full primary fingerprint through a separate trusted
channel**. A key and fingerprint downloaded together from an unverified server
cannot establish trust. The commands below use illustrative values. Replace
the URL, fingerprint and path before running them.

```sh
archive=https://packages.example.org/a5os
fingerprint=REPLACE_WITH_VERIFIED_PRIMARY_FINGERPRINT
key="$HOME/Downloads/a5os-archive-keyring.gpg"

gpg --show-keys --with-fingerprint "$key"
./a5os channel stable "$archive" --key "$key" --fingerprint "$fingerprint"
```

Check the proposed URL and suite. The generated deb822 source embeds the
public certificate in `Signed-By`. APT's `Include` field restricts candidates to
`a5os-desktop`, `a5os-harbor`, `a5os-lumen`, `a5os-screen-capture`, `a5os-apps`,
`a5os-greeter`, `a5os-session-base`, `flow-torrent`, `a5os-sculta` and `xdg-desktop-portal-gnome`.
The key stays out of the system-wide trusted keyring.

```sh
sudo ./a5os channel stable "$archive" --key "$key" --fingerprint "$fingerprint" --apply
sudo apt-get update
./a5os updates
```

The opt-in command validates the public key and asks APT to fetch and verify
the proposed source before atomically installing
`/etc/apt/sources.list.d/a5os.sources`. It refuses to overwrite an unmanaged
file. Previewing a source works without root. Subscription does not install
or remove software. The update preview shows policy and simulates upgrades
for installed packages against the cached indexes.

Before upgrading from 0.14 or earlier, [refresh the subscription](#upgrading-from-an-earlier-release)
to make the new packages available.

Open **Settings → Updates** to review packages from all configured APT
sources. Installation uses PackageKit with trusted packages required.
Use APT directly for an upgrade restricted to the A5OS package set.

```sh
sudo apt-get --no-remove --only-upgrade install \
  a5os-desktop a5os-harbor a5os-lumen a5os-screen-capture a5os-apps \
  a5os-greeter a5os-session-base flow-torrent a5os-sculta xdg-desktop-portal-gnome
```

The `--only-upgrade` option skips named packages that are absent. APT can
still install new dependencies of the packages it upgrades. Check the
proposed changes and disk space before confirming. Reboot after kernel or
boot changes. Sign out and back in after changes to GNOME Shell or its
extensions. Complete any [one-time migration](#upgrading-from-an-earlier-release)
before running `./a5os verify` from the source revision matching the installed build.

### Upgrading from an earlier release

**Refresh any APT subscription configured before 0.15.**
Before 0.15, sources omit the GNOME portal. The 0.14 desktop line and versions before 0.13 also omit the greeter and session base. Sources from before 0.10 omit `a5os-apps`. Those from 0.7 and earlier also include the retired `a5os-workstation`
package and omit `a5os-sculta`. Use the updated checkout to
repeat the [subscription steps](#subscribe-an-installed-machine) with your
existing channel and verified publisher key. After `sudo apt-get update`,
check `apt-cache policy xdg-desktop-portal-gnome a5os-greeter a5os-session-base a5os-apps a5os-sculta` for candidates from the expected
archive. This also adds Screen Capture and Flow to older source lists.
The NVIDIA hardware check runs during `./a5os apply`. A package-only
upgrade leaves GPU selection to the installed system.

Starting with 0.17, the desktop requires Flatpak, GNOME Software and its
Flatpak plugin, and GNOME Firmware. APT alone leaves existing Snap data and
applications in place. Run `./a5os plan` and then `./a5os apply` from the
matching source as the desktop user to provision Chromium and complete the
[confirmed migration](../README.md#moving-from-snap). No maintainer script
contacts Flathub or deletes Snap data.

If you cancel, keep Snap updated and close the remaining Snap applications
before retrying. The desktop continues to allow Snap permission prompts
while snapd is present. After migration, A5OS normally installs a managed
APT preference for `snapd` at `/etc/apt/preferences.d/a5os-no-snap.pref`.
An administrator’s existing file at that path takes precedence. Check `apt-cache policy snapd` after reboot.

Keep the root-only exports and their `sets.json` files together. A failed
migration can leave several backup directories. Use the
[recovery instructions](../README.md#recover-a-snap-backup) on a separate
Ubuntu system to verify the files you need.

The [Flathub repository definition](../packages/a5os-desktop/usr/share/a5os/flathub.flatpakrepo)
comes from https://dl.flathub.org/repo/flathub.flatpakrepo and includes the
public signing key `6E5C 05D9 79C7 6DAF 93C0 8135 4184 DD4D 907A 7CAE`.
Review upstream key renewals before expiry. Validate the fingerprint and
signed metadata in a clean installation before updating the definition.
Record app and runtime commits separately when preparing offline images.
The A5OS APT archive contains no Flatpak payloads.

Starting with 0.16, the desktop selects Harbor for file requests through
the desktop portal. Upgrade Files and the desktop together. Sign out and
back in to load the new broker configuration and Shell components.
Settings uses PackageKit for updates. It does not subscribe the machine
to a release channel.

Version 0.15 introduced the session base with a matching GNOME portal. The full and minimal Ubuntu desktop metapackages
both depend on Nautilus. A5OS takes over their required packages through
the [session base](../display-manager/packaging/base/base.py). An APT-only
upgrade leaves installed software in place. After upgrading, run the
[cleanup commands](#package-cleanup) to remove Nautilus and both metapackages
when present. Review the list first. Reboot for the session and portal
changes. The transformation and installer include cleanup.

Starting with 0.14.0, `a5os-apps` includes Calculator and Disks. APT
resolves UDisks2. The Ubuntu session redirects the old launcher IDs to
the new apps and keeps one search result for each. Existing GNOME dock
favorites keep their original IDs. Removing the desktop package exposes
the original launchers if their packages are still installed.

Starting with 0.13.0, the desktop requires the matching session base and
Rust greeter. Both are part of the signed manifest. The session base
replaces the dependency on ubuntu-desktop-minimal. APT can keep an existing
GDM installation. During migration, choose the current manager if Ubuntu
prompts. After the upgrade, follow the [activation and recovery guide](../display-manager/TESTING.md#activation)
and reboot to switch. Run `./a5os verify` after activation. Subsequent
updates preserve the selected manager. Review GNOME Shell changes with
`display-manager/scripts/check-shell-update` before upgrading. An unknown
lock interface can prevent graphical sign-in. Restore GDM before an
incompatible update and keep security updates enabled.

Starting with 0.12.0, sign out and back in to load the updated desktop.
**Super+Ctrl+L** now locks the screen. **Super+L** changes the layout.
Use **Super+Ctrl+Escape** to reclaim shortcuts from a Wayland app.
Review [the shortcut changes](shortcuts.md) with **Super+K**. The session
replaces Ubuntu Tiling Assistant and turns off Mutter edge tiling. Existing
personal bindings and extension choices still take precedence. An account
with an explicit enabled list may need to enable `lock@a5os` to see the
wordmark. GNOME continues to handle unlocking.

Starting with 0.11.0, sign out and back in to load the A5OS top bar,
Control Center and notification calendar. Use **Settings → Appearance →
Desktop Controls** to restore any of the original GNOME controls for
your account. APT resolves the new Settings dependencies for printers,
color management and local accounts.

Starting with 0.10.0, `a5os-desktop` depends on `a5os-apps`. This adds
Settings, Preview, Editor and Player. APT resolves libmpv and the rendering
tools on the target. Existing MIME preferences and pinned apps take
precedence over the new session defaults.

#### Package cleanup

Starting with 0.9.2, the [cleanup policy](../README.md#package-cleanup)
ships with `a5os-desktop`. A package-only upgrade leaves locally installed
software and Snap backups alone. To apply only the package cleanup, run the
following as your desktop account. Review the first command before proceeding.

```sh
/usr/bin/python3 -I /usr/share/a5os/cleanup.py plan
/usr/bin/python3 -I /usr/share/a5os/cleanup.py apply
/usr/bin/python3 -I /usr/share/a5os/cleanup.py verify
```

The standard transformation performs these steps automatically. Back up
important data separately before the Snap migration. Keep the exported
snapshot sets under `/var/backups` private.

Starting with 0.9.0, update `a5os-desktop` and `a5os-lumen` together.
The former supplies the GNOME 51 bridge and removes the packaged Dash to Dock.
The latter supplies the Rust dock and Lumen. Sign out and back in to load
the new session. Check `gnome-extensions info dock@a5os` and your favorites.
The upgrade preserves GNOME favorites and the existing settings schema.
Disable any independently installed Dash to Dock if it also appears.

Starting with 0.8.0, `a5os-desktop` brings in Sculta and the development
tools that previously required Workstation. An installed upstream `sculta`
Debian package already supplies the CLI and stays in place. Otherwise APT
can install `a5os-sculta` as a new desktop dependency.

The desktop package installs Ghostty from Ubuntu Universe
and sets the Ubuntu session defaults. A package-only upgrade leaves Ptyxis
installed. Run `./a5os apply` as your desktop user to replace stock Ptyxis
dock pins and remove automatically installed Ptyxis before running
`./a5os verify`. Review the full transformation with `./a5os plan` first.

For a [source update](../README.md#updates), omit the old profile argument
from `./a5os plan`, `./a5os apply` and `./a5os verify`.

Welcome now moves directly from Hardware to Accounts. If you paused on the
old Software page, setup resumes at Accounts. Package-only upgrades leave
optional apps in place. The
[transformation](../README.md#package-cleanup) removes Ubuntu apps
installed automatically, including LibreOffice and duplicate viewers. It preserves manually
installed apps and their required dependencies. VLC and GIMP stay in place.

If you have the legacy `a5os-workstation` metapackage, you can leave it
installed. For optional cleanup, **upgrade and verify the desktop first**.
Mark the desktop as explicitly installed so APT keeps it even if the old
metapackage originally pulled it in. Preview the removal.

```sh
sudo apt-mark manual a5os-desktop
apt-get -s remove a5os-workstation
```

If only the old metapackage is scheduled for removal, run
`sudo apt-get remove a5os-workstation`. The upgraded desktop depends on the
development tools directly. No `autoremove` step is needed.

### Switch channels or unsubscribe

Repeat the preview and subscription commands with the desired channel. Only
one managed source is active. Switching from testing to an older stable
channel leaves newer packages installed until stable catches up.

To unsubscribe, inspect the file for the A5OS management marker, remove
only that source and refresh APT. Applications and user settings remain.

```sh
head /etc/apt/sources.list.d/a5os.sources
sudo rm /etc/apt/sources.list.d/a5os.sources
sudo apt-get update
```

## Publish a build

Use a dedicated release environment with the [build dependencies](../README.md#install-a5os),
`python3-apt`, `dpkg-dev`, `gnupg` and `gpgv`. The publisher needs a signing-capable
OpenPGP key in its configured GnuPG home. Use a protected release key and keep
private keys, revocation certificates and passphrases outside both the checkout
and the published directory. GnuPG handles signing prompts through its agent.
The local test fixture creates and destroys an unrelated short-lived key.

1. Start with a clean, reviewed revision. Record the commit, target architecture,
   Ubuntu sources, dependency versions, toolchain and any vendor updates.
   Review the maintainer fields, licenses and release rights before distribution.
2. Run `./a5os version` to see the revision. For a changed release, set a
   strictly newer Debian version. For example, to advance from
   `0.8.0+ubuntu26.10.1`, run `./a5os version 0.8.1+ubuntu26.10.1`.
   Commit the version change with the source. [Flow](../packages/flow-torrent/VERSION)
   and [Sculta](../packages/sculta/VERSION) each have an independent package
   version. Update the pinned asset and SHA-256 together in the relevant
   builder for [Flow](../packages/flow-torrent/build-deb) or
   [Sculta](../packages/sculta/build-deb). Advance the packaging revision
   when repacking changes.
3. Build, compare checksums, and run the [test suite](../README.md#run-the-checks).
   Retain the complete `dist/SHA256SUMS` manifest and the exact packages it lists.
4. Choose the full primary fingerprint and a durable **local archive directory**.
   Reuse that directory for later builds so version history and by-hash files
   survive. The default directory is `dist/apt`.

```sh
./a5os build
(cd dist && sha256sum --check SHA256SUMS)
gpg --list-secret-keys --with-fingerprint
signer=REPLACE_WITH_PRIMARY_FINGERPRINT
root="$HOME/a5os-archive"
./a5os repo publish --root "$root" --signer "$signer"
./a5os repo status --root "$root" --signer "$signer"
```

Publishing always targets testing. The builder checks the expected package
names, architecture, versions and SHA-256 values before signing. It rejects
a different payload under an existing build revision. The archive contains
the public certificate, a versioned pool and signed indexes. It retains
old package files and SHA-256 by-hash indexes for clients with cached metadata.

To try the archive without a web host, copy the whole directory to a
disposable target, for example under `/srv/a5os-archive`. The `_apt` account
needs read access to public files and traversal through their parent
directories. Use `file:///srv/a5os-archive` as the archive URI. Keep private
signing material on the release machine. Test a clean installation and
upgrades from the previous stable release with and without the legacy
metapackage. Verify both fresh and customized GNOME accounts. Check that
earlier signed indexes still verify. Confirm the new ten-package index
includes `a5os-sculta` and omits `a5os-workstation`. Test with and without
the full upstream `sculta` package installed.

### GNOME portal maintenance

Ubuntu 26.10's `ubuntu-session` requires `xdg-desktop-portal-gnome`.
The [A5OS builder](../packages/xdg-desktop-portal-gnome/build-deb) verifies
Ubuntu's amd64 package, retains its binary and copyright, drops the
Nautilus dependency and removes FileChooser from the GNOME backend's
advertised interfaces. The Ubuntu session selects Harbor for file dialogs, with GTK as a fallback.
The session base requires this exact portal revision. A newer stock portal
could bring Nautilus back or cause APT to propose removing A5OS.

**Track Ubuntu security notices and updates for this package.** A5OS must
ship matching rebuilds for portal fixes. After refreshing Ubuntu indexes,
check `apt-cache policy xdg-desktop-portal-gnome` against
[the packaged version](../packages/xdg-desktop-portal-gnome/VERSION).
Download the new Ubuntu revision from the signed indexes with
`apt-get download xdg-desktop-portal-gnome=VERSION` and inspect its
dependencies, registration and source changes. Update the filename,
SHA-256 and packaging version together, advance A5OS VERSION, rebuild and
run the portal, package and signed upgrade tests. Publish the tested set
promptly. Keep Ubuntu security sources enabled. If a security fix must be
applied before an A5OS rebuild is available, restore the Ubuntu packages.
Before publishing, provide the complete corresponding Ubuntu source,
Debian packaging and A5OS changes alongside the binaries in accordance
with the included GPL and LGPL notices.

### Returning to Ubuntu

Before a base release upgrade, restore Ubuntu's session packages. Keep a
snapshot and a working console. First [restore and verify GDM](../display-manager/TESTING.md#recovery)
and install a terminal provider such as Ptyxis. Reinstall `nautilus` and
`ubuntu-desktop-minimal` (also `ubuntu-desktop` for the full selection).
Remove `a5os-desktop` and `a5os-session-base` after reviewing the simulation.
Disable the A5OS channel and refresh APT. Use `apt-cache policy` to identify
the latest Ubuntu portal version, then explicitly select that version with
`sudo apt-get install xdg-desktop-portal-gnome=VERSION`. Review the version
change and run `sudo apt-get check` and `dpkg --audit`. Reboot and confirm
sign-in, files, dialogs and screen sharing before upgrading Ubuntu.

### Sculta source distribution

Sculta is licensed under [GPL-3.0-or-later](https://www.gnu.org/licenses/gpl-3.0.html#section6).
When distributing binaries, including via APT or installation media, meet
the license’s Corresponding Source requirements. For a download archive,
provide equivalent access at no extra charge to the complete matching
source and the scripts needed to build and install it. Publish clear
directions alongside the binary and keep the source available for as long
as required by your distribution method.

Start with the exact [upstream release source](https://github.com/wrong-nebula/sculta/tree/6b63c235f32a2a57ebeb0b914f04cd6b4e669208),
include any required dependencies, changes and packaging scripts, and verify
the source matches the binary. The [copyright notice](../packages/sculta/copyright)
points to upstream. A source link alone does not ensure the complete
Corresponding Source remains available. The archive commands publish
binary packages locally. Arrange source distribution separately.

### Promote and distribute

Promote only the exact version reviewed in testing. Substitute the recorded
version below. A changed testing candidate makes this command fail.

```sh
tested=0.8.1+ubuntu26.10.1
./a5os repo promote "$tested" --root "$root" --signer "$signer"
./a5os repo status --root "$root" --signer "$signer"
```

Promotion verifies the testing signature, indexes and package hashes. It
creates new stable metadata over the same package files. No build occurs.
Neither command uploads anything. Serve the contents of the archive root
over HTTPS. Upload the pool and by-hash files first, followed by conventional
indexes and detached signatures, with each suite's `InRelease` last. Prefer
an atomic switch of a complete archive. Keep historical files available.
Distribute the verified fingerprint separately from the hosting service.

### Expiry and recovery

Signed metadata expires after **14 days**. Check status and refresh each
populated channel well before expiry, for example weekly. Publish the
renewed metadata to your host. A refresh keeps versions and payloads intact.

```sh
./a5os repo refresh testing --root "$root" --signer "$signer"
./a5os repo refresh stable --root "$root" --signer "$signer"
./a5os repo status --root "$root" --signer "$signer"
```

- **Bad signature or changed key** · Stop distribution and verify the
  fingerprint and publisher independently. For a key change, use a separate
  archive directory and explicitly enroll the authenticated replacement.
- **Interrupted publication** · If the old signed `InRelease` and its by-hash
  files are intact, refresh that suite to rebuild the conventional paths.
  Restore an intact backup if the signed entry point or payloads are damaged.
- **Defective release** · Publish a corrected build with a higher version.
  For immediate machine rollback use the VM snapshot. Never replace published
  bytes or bypass authentication and expiry checks.
- **Missing candidate** · Inspect `apt-cache policy a5os-desktop`, check the
  clock, suite, architecture and key, and run `sudo apt-get update` again.
  Keep Ubuntu main and universe enabled for dependencies.

The [repository tests](../tests/repository.sh) run through
[the integration suite](../tests/check.sh). They use disposable trust and
local file URIs to exercise signing, rejection of tampering, renewal, channel
switching and a real installation upgrade with the network disabled.
