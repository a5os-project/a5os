# Moving A5OS from Ubuntu to Debian

**Debian 14 (forky)** is still in testing. A5OS targets amd64 and GNOME 51.
The toolchain, soft and hard freezes are scheduled for 15 March, 15 April
and 15 May 2027.
Reason: Canonical requires approval, or removed trademarks and recompiled
binaries, for a modified Ubuntu image. Debian lets derivatives ship its binaries.

## Decisions

| Topic | Decision |
| --- | --- |
| Scope | Debian 14 only. The 0.18 suites are retired. Preserve corresponding source for past downloads. |
| Version | `0.19.0+debian14.N`. Public form `0.19.0-N`. |
| APT suites | Served from `https://apt.a5os.dev/debian`, under their own web root. `forky-stable` and `forky-testing`. Never publish these packages in a `stonking-*` suite. An Ubuntu machine must never be offered them. |
| Installation | ISO only, No converter and no in-place transformation, from Ubuntu or from Debian. Remove `upgrade/`, `./a5os plan` and `./a5os apply`, the package purge that only served them, and GDM retirement. The image starts with the right packages, so nothing has to be cleaned up. Updates arrive through APT. Existing systems reinstall. |
| Dual boot | The installer offers **Use free space** next to **Erase disk**, for installing beside another system. It creates partitions only inside unallocated space, reuses the existing EFI partition without formatting it, writes only `EFI/debian`, never `EFI/BOOT`, and leaves every other partition, boot entry and byte alone. It never resizes anything. It creates its own firmware boot entry, because `EFI/BOOT` stays untouched. An old system is only ever mounted with `ro,noload`, because plain `ro` replays the ext4 journal. The first real installation is a dual boot on the user's workstation. |
| Lock screen | Fails closed. A session without the A5OS lock overlay must not run as if it could lock. |
| Identity | A5OS ships its own os-release: `NAME="A5OS"`, `ID=a5os`, `ID_LIKE=debian`, `VERSION_CODENAME=forky`. Accept `debian` or `a5os` in checks. "Based on Debian" is fine in text. Never use Debian in the product name or its logo in the interface. |
| Release scope | Desktops and laptops, whole disk, with encryption offered in the installer. Published as a preview until Debian's freeze settles. |
| Display manager | A5OS sign-in only, `a5os-greeter` declares `Conflicts: gdm3`, so GDM can never be installed beside it. No package provides or depends on `gdm3`. GNOME Shell only recommends it, and requires the small library `gir1.2-gdm-1.0`, which stays. Release checks fail if `gdm3` is installed in the image or offered by an update. Recovery is the console and the frozen lock modules, so both must work. |
| Ubuntu packages | None in the build, image or dependencies, including fonts, wallpapers, Yaru, Ubuntu Pro and binaries fetched from archive.ubuntu.com. |
| Snap | Gone. Remove the migration, its tests and Snap wording. |
| Session | Session ID and GNOME Shell mode `a5os`. `XDG_CURRENT_DESKTOP=A5OS:GNOME`, `XDG_SESSION_DESKTOP=a5os`. Replace every check for `ubuntu`, including `currentMode` in `lumen/extension/extension.js` and the desktop check in `welcome.py`. |
| Agent support | The desktop includes the `agent-*` tools, permission prompts, activity indicator and session controls. |
| uv | Not packaged and no longer needed. `agent-playwright` downloads Playwright once per account with pip and pinned hashes. Needs `python3-pip`. |
| Live image | `live-boot` replaces Casper. Debian's signed shim, GRUB and kernel. |
| Early boot | dracut with `systemd-cryptsetup`, on the installed system and in the image. Depend on `dracut` explicitly, because Debian's packages prefer initramfs-tools, where `rd.luks.name=` does nothing. Debian's Plymouth copies `/etc/default/keyboard` and XKB data into the initrd. Prove a non-US passphrase with a symbol in a VM. |
| NVIDIA | The proprietary NVIDIA driver is part of A5OS and is installed by default when a supported NVIDIA card is detected, also from the ISO without a network. Use NVIDIA's current series, not Debian's 550, which leaves forky on 18 January 2027 with 91 open security issues. Distribution was approved for the reviewed 620 series terms. Ship NVIDIA's .deb files unmodified, include the agreement in the ISO and on the download page, and offer the source of the kernel modules. Our own archive on apt.a5os.dev carries the exact tested versions. Detection runs on the computer being installed, never on the build machine. Cards that the series does not support, and any driver that fails to build, load or pass Secure Boot, fall back to nouveau with `firmware-nvidia-graphics`, with a clear message. There must always be a picture. |
| New dependencies | Automatic updates skip any package that needs a new one, including a new Recommends, and exact version pins hold back everything tied to it. 0.19 may depend on what it needs. After that, release checks must fail if the updater's own command would keep a package back. |
| APT components | `main contrib non-free non-free-firmware`, plus `forky-security` and `forky-updates`. |

## Areas

Each path has one owner. Need a change elsewhere? Make the smallest one that
unblocks you and list it in your report, or ask for it there.

| Area | Owns |
| --- | --- |
| Sign-in | `display-manager/`, `tests/lock/`, `a5os-session-base` |
| Platform | `a5os`, `check-defaults.py`, `packages/a5os-session/`, `apps/session/`, and in `packages/a5os-desktop/`: `control.in`, maintainer scripts, `dock.py`, `browser.py`, `terminal.py`, `user-dirs.py`, GSettings, MIME defaults, os-release |
| Hardware and apps | `nvidia.py`, `boot-label.py`, `crash-dialog.py`, Welcome, Plymouth, dracut, `apps/` except `apps/session/` and `apps/agent/`, `harbor/`, `lumen/`, `screen-capture/`, Shell extensions |
| Agents | `packages/a5os-desktop/usr/bin/a5os-agent`, `usr/lib/a5os/agent-*`, `agent-limits.py`, the installed agent guide, `apps/agent/`, `tests/agent-*`. |
| Installer | `installer/`, image builder, `tests/release-downloads.sh` |
| Packages and release | `packages/{xdg-desktop-portal-gnome,flow-torrent,sculta,ghostty}/`, `release.py`, `updates.py`, `apt-source.py`, `builder/`, `.github/`, `tests/repository.sh`, `docs/updates.md` |
| Release verification | `tests/release/`, `tests/health.py`, `.github/workflows/health.yml`, `docs/first-release.md`. |

## Candidates

A candidate is a directory `~/Agents/debian-candidates/VERSION-COMMIT/` with the
packages, the ISO once it exists, `SHA256SUMS` and `CANDIDATE.txt`. That file names
the `debian` commit, the checks that passed and the known gaps. Verification tests
only candidates, never a working tree. A changed file means a new candidate.

`tests/check.sh`, `README.md` and `AGENTS.md` are shared. Edit only the lines
for your area.
