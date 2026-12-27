#!/usr/bin/env bash
# Run as an ordinary user on Ubuntu 26.10 Desktop. Never install on the host.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
bash -n p2-setup.sh
bash tests/agent-defaults.sh
shellcheck packages/{flow-torrent,sculta}/build-deb tests/sculta-default.sh
/usr/bin/python3 -I tests/nvidia.py packages/a5os-desktop/usr/share/a5os/nvidia.py
bash -n packages/a5os-desktop/usr/share/a5os/neofetch.conf
shellcheck -x a5os screen-capture/scripts/build-deb tests/screen-capture-default.sh lumen/scripts/build-deb harbor/scripts/build-deb tests/check.sh tests/repository.sh tests/lumen-default.sh tests/harbor-default.sh tests/snap-fixture packages/a5os-desktop/{postinst,prerm}
desktop-file-validate packages/a5os-desktop/usr/share/applications/org.a5os.Welcome.desktop
systemd-analyze --user verify "$PWD/packages/a5os-desktop/usr/lib/systemd/user/a5os-welcome.service"
./a5os plan
for retired in desktop workstation; do
  if ./a5os plan "$retired"; then exit 1; fi
done

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
mkdir -m700 "$tmp/home"
env -i HOME="$tmp/home" A5OS_TEST_HOME=1 PATH=/usr/bin:/bin LANG=C.UTF-8 XDG_RUNTIME_DIR="$tmp/home" \
  XDG_CURRENT_DESKTOP=ubuntu:GNOME GTK_A11Y=none GSK_RENDERER=cairo GSETTINGS_BACKEND=memory \
  xvfb-run -a dbus-run-session -- /usr/bin/python3 -I tests/welcome.py \
  packages/a5os-desktop/usr/share/a5os/welcome/welcome.py
cp -R a5os release.py VERSION check-defaults.py packages tests "$tmp"
ln -s "$PWD/harbor" "$tmp/harbor"
ln -s "$PWD/lumen" "$tmp/lumen"
ln -s "$PWD/screen-capture" "$tmp/screen-capture"
cd "$tmp"
./a5os build
[[ $(wc -l < dist/SHA256SUMS) == 6 ]]
bash tests/sculta-default.sh
depends=$(dpkg-deb -f dist/a5os-desktop_*_all.deb Depends)
for tool in build-essential clangd nodejs cargo git-lfs postgresql-client ffmpeg wl-clipboard podman buildah; do
  [[ ", $depends, " == *", $tool, "* ]]
done
cp dist/SHA256SUMS first
./a5os build
cmp first dist/SHA256SUMS
(cd dist && sha256sum --check SHA256SUMS)
# Prepare signed updates for a second build before disabling networking.
A5OS_TEST_ROOT="$tmp" bash tests/repository.sh
rm harbor lumen screen-capture

# Copy only the directories dpkg updates. Other shared data stays read-only.
mkdir db
tar -C /var/lib/dpkg --exclude=lock --exclude=lock-frontend --exclude=Lock -cf - . |
  tar -C db -xf -
# Stage missing utilities in a private dpkg root before disabling networking.
mkdir -p deps/var/lib deps/usr/bin
missing=()
for package in libyyjson0 fastfetch wl-clipboard; do
  if [[ $(dpkg-query -W -f='${db:Status-Status}' "$package" 2>/dev/null || true) != installed ]]; then
    missing+=("$package")
  fi
done
if (( ${#missing[@]} )); then
  (cd deps && apt-get download "${missing[@]}")
  mkdir -p deps/var/lib/dpkg/info
  cp db/status deps/var/lib/dpkg/
  cp db/info/*.list deps/var/lib/dpkg/info/
  podman unshare dpkg --log=/dev/null --root="$tmp/deps" --install deps/*.deb
  cp deps/var/lib/dpkg/status db/
  for package in "${missing[@]}"; do
    cp deps/var/lib/dpkg/info/"$package"[.:]* db/info/
  done
fi
# Give dpkg private copies of the Ubuntu Firefox transitional package's files.
# Only the Snap side of the browser transaction needs a fixture.
mkdir -p share/doc share/lintian/overrides
cp -R /usr/share/doc/plymouth-theme-spinner share/doc/
if [[ -d /usr/share/doc/firefox ]]; then cp -R /usr/share/doc/firefox share/doc/; fi
if [[ -f /usr/share/lintian/overrides/firefox ]]; then
  cp /usr/share/lintian/overrides/firefox share/lintian/overrides/
fi
cp -R /etc/alternatives alternatives
cp -R /usr/lib/systemd/user units
cp -R /usr/lib/systemd/system system-units
mkdir -p share/{backgrounds,icons,fastfetch/presets}
if [[ -d deps/usr/share/fastfetch ]]; then cp -R deps/usr/share/fastfetch share/; fi
cp -R /usr/share/{ubuntu,dbus-1,gnome-shell} share/
cp -R /usr/share/icons/hicolor share/icons/
# dpkg needs writable binary paths. Keep the workstation /usr/bin read-only.
cp -R --reflink=auto /usr/bin private-bin
cp -R /usr/share/{applications,glib-2.0,gnome-background-properties,plymouth} share/
for path in /usr/share/*; do
  name=${path##*/}
  if [[ ! -e share/$name && $name != a5os ]]; then ln -s "/stock/$name" share/; fi
done
for theme in Adwaita Yaru; do ln -s "/stock/icons/$theme" share/icons/; done
mkdir apt sources
cp /etc/apt/sources.list.d/ubuntu.sources sources/
cp /var/lib/apt/extended_states apt/
mkdir -p root/{usr,etc,var,tmp,dev,proc,sys,run,root}
ln -s usr/bin usr/lib usr/lib64 usr/sbin root/
# Keep host GPUs out of the offline test. NVIDIA selection is tested separately.
podman run --rm -i --network=none --read-only --security-opt=mask=/sys/bus/pci/devices \
  --volume /usr:/usr:ro --volume /etc:/etc:ro --volume /usr/share:/stock:ro \
  --volume "$tmp/private-bin:/usr/bin" --volume "$tmp/share:/usr/share" --volume "$tmp/units:/usr/lib/systemd/user" \
  --volume "$tmp/system-units:/usr/lib/systemd/system" \
  --volume "$tmp/db:/var/lib/dpkg" --volume "$tmp/apt:/var/lib/apt" \
  --volume "$tmp/sources:/etc/apt/sources.list.d" \
  --volume /var/lib/apt/lists:/var/lib/apt/lists:ro \
  --tmpfs /var/lib/apt/lists/auxfiles \
  --volume "$tmp/alternatives:/etc/alternatives" --tmpfs /tmp:rw,mode=1777 --tmpfs /boot --tmpfs /etc/xdg \
  --volume "$tmp/tests/snap-fixture:/usr/lib/snapd/snapd:ro" --tmpfs /snap --tmpfs /var/lib/snapd \
  --tmpfs /var/log --tmpfs /var/cache/debconf --tmpfs /var/cache/apt --tmpfs /var/lib/update-notifier \
  --volume "$tmp:/test:ro" --workdir /test --env TMPDIR=/tmp --env DEBIAN_FRONTEND=noninteractive \
  --rootfs "$tmp/root" /bin/bash -eu -o pipefail <<'SANDBOX'
mkdir -p /var/cache/apt/archives/partial
# Reinstallation can prompt if only part of the native package set was removed.
export APT_CONFIG=/tmp/fixture-apt.conf
printf 'APT::Get::Assume-Yes "true";\n' > "$APT_CONFIG"
export PATH="/test/deps/usr/bin:$PATH"
export LD_LIBRARY_PATH="/test/deps/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
export XDG_CURRENT_DESKTOP=ubuntu:GNOME GSETTINGS_BACKEND=memory
dock=org.gnome.shell.extensions.dash-to-dock
stock=/usr/share/gnome-shell/extensions/ubuntu-dock@ubuntu.com
replacement=/usr/share/gnome-shell/extensions/dash-to-dock@micxgx.gmail.com
mode_file=/usr/share/gnome-shell/modes/ubuntu.json
find "$stock" -type f -exec sha256sum {} + > /tmp/stock-checksums
sha256sum "$mode_file" /usr/share/glib-2.0/schemas/10_ubuntu-dock.gschema.override >> /tmp/stock-checksums
before=$(gsettings get "$dock" click-action)
shell_before=$(gsettings get org.gnome.shell enabled-extensions)
link=/usr/share/plymouth/themes/default.plymouth
original=$(readlink -f "$link")
mode=$(LC_ALL=C update-alternatives --query default.plymouth | sed -n 's/^Status: //p')
firefox_before=$(dpkg-query -W -f='${db:Status-Status}' firefox 2>/dev/null || true)
touch /tmp/fail-snapshot
if ./a5os apply </dev/null; then exit 1; fi
test -e /tmp/snapshot-attempted
test ! -e /tmp/firefox-removed
[[ $(dpkg-query -W -f='${db:Status-Status}' firefox 2>/dev/null || true) == "$firefox_before" ]]
rm /tmp/fail-snapshot
./a5os apply </dev/null
test -e /tmp/firefox-removed
test -x /usr/bin/agent-worktree
test -f /usr/lib/systemd/system/multi-user.target.wants/a5os-agent-limits.service
test -f /usr/lib/systemd/user/a5osagents.slice
test -x /usr/bin/flow
/usr/bin/sculta --version
desktop-file-validate /usr/share/applications/io.flowtorrent.Flow.desktop
if dpkg-query -L flow-torrent | grep -q 'mimeinfo.cache'; then exit 1; fi
test ! -e "$stock"
test -s "$replacement/extension.js"
grep -Fq 'dash-to-dock@micxgx.gmail.com' "$mode_file"
[[ $(gsettings get "$dock" running-indicator-style) == "'DEFAULT'" ]]
[[ $(gsettings get "$dock" custom-background-color) == false ]]
[[ $(gsettings get "$dock" icon-size-fixed) == false ]]
test -x /usr/bin/a5os-screen-capture
test -s /usr/share/gnome-shell/extensions/screen-capture@a5os/extension.js
test -s /usr/share/gnome-shell/extensions/screen-capture@a5os/scroll.js
grep -Fq screen-capture@a5os "$mode_file"
desktop-file-validate /usr/share/applications/a5os-screen-capture.desktop
test -x /usr/bin/lumen
test -s /usr/share/gnome-shell/extensions/lumen@local/extension.js
test -s /usr/share/dbus-1/services/io.github.lumen.Launcher.service
desktop-file-validate /usr/share/applications/io.github.lumen.Launcher.desktop
gsettings get org.gnome.shell enabled-extensions | grep -F "'lumen@local'"
/usr/bin/lumen search --why Harbor | grep -F io.github.andershfranzen.Harbor.desktop
test -x /usr/bin/harbor
desktop-file-validate /usr/share/applications/io.github.andershfranzen.Harbor.desktop
test -f /usr/share/ubuntu/dbus-1/services/org.freedesktop.FileManager1.service
fastfetch --pipe true | grep -E '^Release +Horizon$'
app=/usr/share/a5os/welcome
test -f /usr/lib/systemd/user/gnome-session.target.wants/a5os-welcome.service
desktop-file-validate /usr/share/applications/org.a5os.Welcome.desktop
test ! -e "$app/a5os-workstation.deb"
for tool in git-lfs cargo podman wl-copy; do command -v "$tool"; done
if [[ $mode == auto ]]; then
  [[ $(readlink -f "$link") == /usr/share/plymouth/themes/a5os/a5os.plymouth ]]
  /usr/libexec/plymouth/plymouth-populate-initrd -t /tmp/initrd
  for file in a5os.plymouth watermark.png throbber-0048.png entry.png lock.png keymap-render.png; do
    test -s "/tmp/initrd/usr/share/plymouth/themes/a5os/$file"
  done
  dpkg --remove a5os-desktop
  sha256sum --quiet --check /tmp/stock-checksums
  [[ $(readlink -f "$link") == "$original" ]]
  ./a5os apply </dev/null
fi
update-alternatives --set default.plymouth "$original"
[[ $(gsettings get "$dock" click-action) == "'minimize'" ]]
./a5os apply </dev/null
./a5os verify

# A signed upgrade must work without the checkout supplying any package paths.
mkdir -p /tmp/lists/partial
echo 'Dir::State::lists "/tmp/lists";' >> "$APT_CONFIG"
subscribe() {
  ./a5os channel "$1" "file:///test/${2:-repo}" --fingerprint "$(cat fingerprint)" \
    --key /test/repo/a5os-archive-keyring.gpg --apply
}
subscribe stable
source_file=/etc/apt/sources.list.d/a5os.sources
cp "$source_file" /tmp/stable
if subscribe testing missing; then exit 1; fi
cmp "$source_file" /tmp/stable
[[ $(apt-cache policy a5os-desktop | awk '/Candidate:/ {print $2}') == "$(cat VERSION)" ]]
subscribe testing
[[ $(apt-cache policy a5os-desktop | awk '/Candidate:/ {print $2}') == "$(cat next/VERSION)" ]]
./a5os updates
apt-get --only-upgrade --no-remove install a5os-desktop a5os-harbor a5os-lumen a5os-screen-capture
next/a5os verify
subscribe stable
[[ $(apt-cache policy a5os-desktop | awk '/Candidate:/ {print $2}') == "$(cat next/VERSION)" ]]
[[ $(readlink -f "$link") == "$original" ]]
[[ $(gsettings get "$dock" dash-max-icon-size) == 48 ]]
if ./a5os plan; then exit 1; fi

dpkg --remove a5os-desktop
sha256sum --quiet --check /tmp/stock-checksums
test ! -e "$replacement"
if dpkg-divert --list | grep ' by a5os-desktop$'; then exit 1; fi
[[ $(readlink -f "$link") == "$original" ]]
[[ ! -L /etc/xdg/fastfetch/config.jsonc ]]
[[ ! -e $app && ! -e /usr/share/applications/org.a5os.Welcome.desktop ]]
[[ ! -e /usr/bin/a5os-agent && ! -L /usr/bin/agent-worktree ]]
[[ ! -e /usr/lib/systemd/system/a5os-agent-limits.service && ! -e /usr/lib/systemd/user/a5osagents.slice ]]
[[ ! -L /usr/lib/systemd/user/gnome-session.target.wants/a5os-welcome.service ]]
[[ ! -e /usr/share/backgrounds/a5os && ! -e /usr/share/plymouth/themes/a5os && ! -e /usr/share/icons/A5OS ]]
[[ ! -e /usr/share/glib-2.0/schemas/90_a5os.gschema.override ]]
[[ $(gsettings get "$dock" click-action) == "$before" ]]
if ./a5os verify; then exit 1; fi
test ! -e /usr/share/ubuntu/dbus-1/services/org.freedesktop.FileManager1.service
dpkg --remove a5os-harbor a5os-lumen a5os-screen-capture
test ! -e /usr/bin/a5os-screen-capture
test ! -e /usr/share/gnome-shell/extensions/screen-capture@a5os
test ! -e /usr/bin/lumen
test ! -e /usr/share/gnome-shell/extensions/lumen@local
test ! -e /usr/share/glib-2.0/schemas/91_a5os_lumen.gschema.override
[[ $(gsettings get org.gnome.shell enabled-extensions) == "$shell_before" ]]
test ! -e /usr/bin/harbor
SANDBOX
echo 'Checks passed.'
