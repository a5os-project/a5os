#!/usr/bin/env bash
# Run as an ordinary user on Ubuntu 26.10 Desktop. Never install on the host.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
bash -n p2-setup.sh
/usr/bin/python3 -I tests/icons.py
/usr/bin/python3 -I tests/browser-snapshots.py
/usr/bin/python3 -I tests/cleanup.py packages/a5os-desktop/usr/share/a5os/cleanup.py
/usr/bin/python3 -I tests/release-packages.py
/usr/bin/python3 -I tests/identity.py packages/a5os-desktop/usr/share/a5os/dock.py
shellcheck packages/a5os-desktop/usr/lib/{a5os/settings,a5os/agent-chromium,systemd/system-generators/a5os-issue}
desktop-file-validate packages/a5os-desktop/usr/share/ubuntu/applications/{gnome-ubuntu-panel,display-im7.q16}.desktop
bash tests/dracut-nvidia.sh
gjs -m tests/greeter.js
bash tests/agent-defaults.sh
shellcheck packages/{flow-torrent,sculta}/build-deb tests/sculta-default.sh
/usr/bin/python3 -I tests/nvidia.py packages/a5os-desktop/usr/share/a5os/nvidia.py
/usr/bin/python3 -I tests/terminal.py packages/a5os-desktop/usr/share/a5os/terminal.py
shellcheck packages/a5os-desktop/usr/bin/a5os-ghostty
shellcheck -s bash packages/a5os-desktop/usr/share/a5os/terminal/bashrc
systemd-analyze --user verify "$PWD/packages/a5os-desktop/usr/lib/systemd/user/a5os-terminal.service"
units=$PWD/packages/a5os-desktop/usr/lib/systemd
SYSTEMD_UNIT_PATH="$units/user:" systemd-analyze --user verify --recursive-errors=no \
  "$units/user"/a5os-reminders.{path,service} org.gnome.Shell@ubuntu.service
SYSTEMD_UNIT_PATH="$units/system:" systemd-analyze verify --recursive-errors=no \
  "$units/system/a5os-networkd.path" networkd-dispatcher.service
desktop-file-validate packages/a5os-desktop/usr/share/a5os/org.gnome.Evolution-alarm-notify.desktop
bash -n packages/a5os-desktop/usr/share/a5os/neofetch.conf
/usr/bin/python3 -I tests/user-dirs.py packages/a5os-desktop/usr/share/a5os/user-dirs.py
shellcheck packages/xdg-desktop-portal-gnome/build-deb tests/file-portal.sh
shellcheck -x a5os tests/shell/displays.sh tests/{panel,calendar,controls}/check.sh lumen/tests/actions.sh apps/scripts/build-deb apps/{calculator,disks,monitor}/tests/ui.sh tests/launch.sh tests/apps-compact.sh tests/apps-default.sh tests/apps-wayland.sh screen-capture/scripts/build-deb tests/screen-capture-default.sh lumen/scripts/build-deb harbor/scripts/build-deb tests/check.sh tests/repository.sh tests/lumen-default.sh tests/harbor-default.sh tests/snap-fixture tests/flatpak-fixture packages/a5os-desktop/{postinst,prerm}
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
ln -s "$PWD/apps" "$tmp/apps"
ln -s "$PWD/display-manager" "$tmp/display-manager"
ln -s "$PWD/screen-capture" "$tmp/screen-capture"
cd "$tmp"
./a5os build
[[ $(wc -l < dist/SHA256SUMS) == 10 ]]
bash tests/sculta-default.sh
depends=$(dpkg-deb -f dist/a5os-desktop_*_all.deb Depends)
[[ $(dpkg-deb -f dist/a5os-desktop_*_all.deb Provides) == x-terminal-emulator ]]
for tool in flatpak gnome-software-plugin-flatpak gnome-firmware ghostty fonts-jetbrains-mono starship xdg-terminal-exec build-essential clangd nodejs cargo git-lfs postgresql-client ffmpeg wl-clipboard podman buildah just tig tokei tigervnc-viewer tigervnc-scraping-server; do
  [[ ", $depends, " == *", $tool, "* ]]
done
cp dist/SHA256SUMS first
./a5os build
cmp first dist/SHA256SUMS
if [[ -n ${A5OS_TEST_MANIFEST:-} ]]; then cmp "$A5OS_TEST_MANIFEST" dist/SHA256SUMS; fi
(cd dist && sha256sum --check SHA256SUMS)
# Prepare signed updates for a second build before disabling networking.
A5OS_TEST_ROOT="$tmp" bash tests/repository.sh
rm harbor lumen screen-capture apps display-manager

# Glycin cannot start a second sandbox inside the rootless offline container.
# Both builds above rendered the wallpapers. Stage their checked output in the
# disposable source copy and verify every installed texture after apply.
(cd dist && sha256sum --quiet --check SHA256SUMS)
dpkg-deb --fsys-tarfile dist/a5os-desktop_*_all.deb |
  tar -xf - ./usr/share/backgrounds/a5os/{720,1080,1440}
sha256sum usr/share/backgrounds/a5os/{720,1080,1440}/horizon-*.jpg > textures.sha256
cat > packages/a5os-desktop/wallpapers.py <<'PY'
from pathlib import Path
import shutil
import sys

for size in ("720", "1080", "1440"):
    shutil.copytree(Path("/test/usr/share/backgrounds/a5os") / size, Path(sys.argv[1]) / size)
PY

# Fetch the stock greeter runtime ahead of the offline transaction. Its
# sysusers and debconf scripts must only run inside the disposable root.
mkdir login-deps recovery
# Restore the original Ubuntu session in the disposable root at the end.
(cd recovery && apt-get download xdg-desktop-portal-gnome/stonking nautilus nautilus-data)
if dpkg-query -W -f='${db:Status-Status}' gdm3 2>/dev/null | grep -Fxq installed; then
  (cd recovery && apt-get download ubuntu-desktop-minimal ubuntu-desktop)
fi
# Agent packages use dpkg triggers and alternatives. Configure them in the
# full offline container alongside the greeter rather than the partial root.
agent_deps=(x11-utils x11-xserver-utils xdg-dbus-proxy tigervnc-scraping-server tigervnc-viewer python3-pyatspi
    python3-pil libsecret-1-dev mesa-utils vulkan-tools fonts-noto-core fonts-noto-mono
    wget bc file bsdextrautils bind9-dnsutils time iw just tokei tig cloc yt-dlp node-corepack)
login_packages=("${agent_deps[@]}" ./dist/a5os-{greeter,session-base}_*.deb ./dist/xdg-desktop-portal-gnome_*.deb)
if dpkg-query -W -f='${db:Status-Status}' a5os-desktop 2>/dev/null | grep -Fxq installed; then
  # The installed desktop pins its session base. Simulate the matched upgrade
  # so APT can keep the desktop while resolving the greeter's runtime.
  login_packages+=(./dist/a5os-{desktop,apps,harbor,lumen,screen-capture}_*.deb)
fi
LC_ALL=C apt-get -s --no-install-recommends --no-remove install "${login_packages[@]}" gnome-firmware gnome-software-plugin-flatpak > login-plan
mapfile -t runtime < <(awk '/^Inst / && $2 !~ /^(a5os-|xdg-desktop-portal-gnome$)/ {print $2}' login-plan)
if (( ${#runtime[@]} )); then (cd login-deps && apt-get download "${runtime[@]}"); fi
# Copy only the directories dpkg updates. Other shared data stays read-only.
mkdir db
tar -C /var/lib/dpkg --exclude=lock --exclude=lock-frontend --exclude=Lock -cf - . |
  tar -C db -xf -
# Stage missing utilities in a private dpkg root before disabling networking.
mkdir -p deps/var/lib deps/usr/bin
# Stage the new app runtimes and only their missing required dependencies.
LC_ALL=C apt-get -s --no-install-recommends install libmpv2 gnome-online-accounts-gtk cups-client accountsservice colord packagekit > app-plan
mapfile -t missing < <(awk '/^Inst / && $3 !~ /^\[/ {print $2}' app-plan)
for package in libyyjson0 fastfetch wl-clipboard fonts-inter libgtk4-layer-shell0 ghostty starship fonts-jetbrains-mono; do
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
# apport-gtk needs a terminal provider even after a5os-desktop is removed.
(cd deps && apt-get download ptyxis libvte-2.91-gtk4-0)
if [[ -d deps/usr/share/fonts ]]; then
  mkdir -p share
  cp -R /usr/share/fonts share/
  cp -R deps/usr/share/fonts/. share/fonts/
fi
# Give dpkg private copies of the Ubuntu Firefox transitional package's files.
mkdir -p share/doc share/lintian/overrides
cp -R /usr/share/doc/plymouth-theme-spinner share/doc/
for package in gnome-text-editor loupe papers papers-common nautilus nautilus-data nautilus-sendto ubuntu-desktop ubuntu-desktop-minimal xdg-desktop-portal-gnome ptyxis flow-torrent a5os-sculta sculta a5os-greeter; do
  if [[ -d /usr/share/doc/$package ]]; then cp -R "/usr/share/doc/$package" share/doc/; fi
done
if [[ -d /usr/share/doc/firefox ]]; then cp -R /usr/share/doc/firefox share/doc/; fi
if [[ -f /usr/share/lintian/overrides/firefox ]]; then
  cp /usr/share/lintian/overrides/firefox share/lintian/overrides/
fi
cp /etc/xdg/autostart/org.gnome.Evolution-alarm-notify.desktop alarm.desktop
cp -R /etc/alternatives alternatives
cp -R /etc/apparmor.d apparmor.d
# Writable copies for desktop cleanup, boot generators and the VTE dependency.
# Agent utility packages add headers, language modules and pkg-config files.
cp -R /usr/include/x86_64-linux-gnu private-include
for dir in python3/dist-packages x86_64-linux-gnu/{perl5,pkgconfig} a5os a5os-greeter binfmt.d sysusers.d pam.d tmpfiles.d llvm-22 systemd/system-generators; do
  mkdir -p "private-lib/$dir"
  if [[ -d /usr/lib/$dir ]]; then cp -R "/usr/lib/$dir/." "private-lib/$dir/"; fi
done
# Desktop selection and Debian's greetd setup need writable system paths.
# Stage the stock manager choice independently of the current selection.
mkdir -p etc/{X11,systemd/system,init.d,insserv.conf.d,pam.d,needrestart/conf.d,apt/sources.list.d,apt/preferences.d,apt/apt.conf.d,apt/trusted.gpg.d,default}
# systemd-sysusers must never operate on workstation account databases.
cp /usr/share/base-passwd/passwd.master etc/passwd
cp /usr/share/base-passwd/group.master etc/group
printf '%s\n' '_apt:*:100:65534::/nonexistent:/usr/sbin/nologin' 'mira:*:1000:1000::/home/mira:/bin/bash' >>etc/passwd
echo 'mira:*:1000:' >>etc/group
# dpkg resolves every named override even on unrelated package operations.
if [[ -f db/statoverride ]]; then
  awk -F: 'NR==FNR {known[$1]=1; next} {split($0,cols," "); name=cols[1]}
    name !~ /^#/ && !known[name]++ {print name ":*:" 700+FNR ":65534::/nonexistent:/usr/sbin/nologin"}' \
    etc/passwd db/statoverride >etc/extra-users
  awk -F: 'NR==FNR {known[$1]=1; next} {split($0,cols," "); name=cols[2]}
    name !~ /^#/ && !known[name]++ {print name ":*:" 700+FNR ":"}' \
    etc/group db/statoverride >etc/extra-groups
  cat etc/extra-users >>etc/passwd
  cat etc/extra-groups >>etc/group
fi
cp -R /etc/{debconf.conf,os-release,login.defs,ld.so.cache,adduser.conf,dpkg,fonts} etc/
echo /usr/sbin/gdm3 >etc/X11/default-display-manager
ln -s /usr/lib/systemd/system/gdm.service etc/systemd/system/display-manager.service
cp -R /usr/lib/environment.d environment.d
cp -R /usr/lib/dracut/dracut.conf.d dracut-config
mkdir harbor-lib
if [[ -d /usr/lib/harbor ]]; then cp -R /usr/lib/harbor/. harbor-lib/; fi
cp -R /usr/lib/systemd/user units
cp -R /usr/lib/systemd/system system-units
mkdir -p share/{backgrounds,icons,fastfetch/presets}
if [[ -d deps/usr/share/fastfetch ]]; then cp -R deps/usr/share/fastfetch share/; fi
cp -R /usr/share/{ubuntu,dbus-1,gnome-shell,themes} share/
if [[ -d /usr/share/a5os-greeter ]]; then cp -R /usr/share/a5os-greeter share/; fi
# An A5OS development host keeps the original Ubuntu session in this tree.
if [[ -d /usr/share/a5os/stock ]]; then cp -R /usr/share/a5os share/; fi
cp -R /usr/share/icons/hicolor share/icons/
# dpkg needs writable binary paths. Keep the workstation /usr/bin read-only.
cp -R --reflink=auto /usr/bin private-bin
# Substitute a tiny snapd package in the private database. Its purge cannot
# run real maintainer scripts, touch host data or require a running daemon.
mkdir empty-snapd
rm -f db/info/snapd.* private-bin/snap
/usr/bin/python3 -I - <<'PY'
from pathlib import Path
status = Path('db/status')
records = [r for r in status.read_text().strip().split('\n\n') if not r.startswith('Package: snapd\n')]
records.append("""Package: snapd
Status: install ok installed
Architecture: amd64
Version: 999
Maintainer: Test <test@a5os.invalid>
Description: Offline Snap fixture""")
status.write_text('\n\n'.join(records) + '\n\n')
PY
echo /usr/bin/snap >db/info/snapd.list
install -m755 tests/snap-fixture private-bin/snap
# The rootless overlay cannot create dpkg backup links to lower-layer binaries.
mkdir private-libexec
cp /usr/libexec/xdg-desktop-portal-gnome private-libexec/
for path in /usr/libexec/*; do
  name=${path##*/}
  if [[ ! -e private-libexec/$name ]]; then ln -s "/stock-libexec/$name" private-libexec/; fi
done
mkdir -p private-nautilus
if [[ -d /usr/lib/x86_64-linux-gnu/nautilus ]]; then cp -R /usr/lib/x86_64-linux-gnu/nautilus/. private-nautilus/; fi
cp -R /usr/share/{applications,wayland-sessions,glib-2.0,gnome-background-properties,plymouth,man,metainfo} share/
if [[ -x deps/usr/bin/ghostty ]]; then
  cp deps/usr/bin/ghostty private-bin/
  cp deps/usr/share/applications/com.mitchellh.ghostty.desktop share/applications/
  cp deps/usr/share/man/man1/ghostty.1.gz share/man/man1/
fi
for dir in swcatalog aclocal bash-completion devhelp fish gir-1.0 info perl5 vala zsh nautilus apport bug thumbnailers xdg-desktop-portal binfmts clang dconf doc-base gnome-initial-setup gnome-session help locale mime obconf pixmaps polkit-1 python3; do
  if [[ -d /usr/share/$dir ]]; then cp -R "/usr/share/$dir" share/; fi
done
for path in /usr/share/*; do
  name=${path##*/}
  if [[ ! -e share/$name && $name != a5os && $name != a5os-greeter ]]; then ln -s "/stock/$name" share/; fi
done
mkdir apt sources
cp /etc/apt/sources.list.d/ubuntu.sources sources/
cp /var/lib/apt/extended_states apt/
mkdir -p root/{usr,etc,var,tmp,dev,proc,sys,run,root}
ln -s usr/bin usr/lib usr/lib64 usr/sbin root/
# The overlay lets dpkg create /usr/lib/harbor. Existing directories need writable copies.
# Keep host GPUs out of the offline test. NVIDIA selection is tested separately.
podman run --rm -i --network=none --read-only --security-opt=mask=/sys/bus/pci/devices \
  --volume /usr:/usr:ro --volume "$tmp/etc:/etc" --volume /usr/share:/stock:ro \
  --volume "$tmp/private-bin:/usr/bin" --volume "$tmp/share:/usr/share" \
  --volume /usr/include:/usr/include:O --volume /usr/sbin:/usr/sbin:O --volume /usr/libexec:/stock-libexec:ro --volume "$tmp/private-libexec:/usr/libexec" --volume /usr/lib:/usr/lib:O --volume "$tmp/environment.d:/usr/lib/environment.d" \
  --volume /usr/lib/x86_64-linux-gnu:/usr/lib/x86_64-linux-gnu:O \
  --volume "$tmp/private-include:/usr/include/x86_64-linux-gnu" \
  --volume "$tmp/private-lib/python3/dist-packages:/usr/lib/python3/dist-packages" \
  --volume "$tmp/private-lib/x86_64-linux-gnu/perl5:/usr/lib/x86_64-linux-gnu/perl5" \
  --volume "$tmp/private-lib/x86_64-linux-gnu/pkgconfig:/usr/lib/x86_64-linux-gnu/pkgconfig" \
  --volume "$tmp/private-nautilus:/usr/lib/x86_64-linux-gnu/nautilus" \
  --volume "$tmp/private-lib/a5os:/usr/lib/a5os" --volume "$tmp/private-lib/a5os-greeter:/usr/lib/a5os-greeter" \
  --volume "$tmp/private-lib/binfmt.d:/usr/lib/binfmt.d" --volume "$tmp/private-lib/sysusers.d:/usr/lib/sysusers.d" \
  --volume "$tmp/private-lib/pam.d:/usr/lib/pam.d" --volume "$tmp/private-lib/tmpfiles.d:/usr/lib/tmpfiles.d" \
  --volume "$tmp/private-lib/llvm-22:/usr/lib/llvm-22" \
  --volume "$tmp/private-lib/systemd/system-generators:/usr/lib/systemd/system-generators" \
  --volume "$tmp/harbor-lib:/usr/lib/harbor" --volume "$tmp/dracut-config:/usr/lib/dracut/dracut.conf.d" \
  --volume "$tmp/units:/usr/lib/systemd/user" --volume "$tmp/system-units:/usr/lib/systemd/system" \
  --volume "$tmp/db:/var/lib/dpkg" --volume "$tmp/apt:/var/lib/apt" \
  --volume "$tmp/sources:/etc/apt/sources.list.d" \
  --volume /var/lib/apt/lists:/var/lib/apt/lists:ro \
  --tmpfs /var/lib/apt/lists/auxfiles \
  --volume "$tmp/apparmor.d:/etc/apparmor.d" --volume "$tmp/alternatives:/etc/alternatives" --tmpfs /tmp:rw,mode=1777 --tmpfs /boot --tmpfs /etc/xdg \
  --volume "$tmp/empty-snapd:/usr/lib/snapd:ro" --tmpfs /var/backups --tmpfs /var/lib/flatpak \
  --tmpfs /var/lib/greetd --tmpfs /var/lib/systemd --tmpfs /root/.cache --tmpfs /var/log --tmpfs /var/cache/man --tmpfs /var/cache/debconf --tmpfs /var/cache/apt --tmpfs /var/lib/update-notifier \
  --volume "$tmp:/test:ro" --workdir /test --env TMPDIR=/tmp --env DEBIAN_FRONTEND=noninteractive \
  --rootfs "$tmp/root" /bin/bash -eu -o pipefail <<'SANDBOX'
alarm=org.gnome.Evolution-alarm-notify.desktop
entry=/etc/xdg/xdg-ubuntu/autostart/$alarm
mkdir -p /etc/xdg/autostart
cp /test/alarm.desktop "/etc/xdg/autostart/$alarm"
mkdir -p /var/cache/apt/archives/partial
# Reinstallation can prompt if only part of the native package set was removed.
export APT_CONFIG=/tmp/fixture-apt.conf
printf 'APT::Get::Assume-Yes "true";\n' > "$APT_CONFIG"
export PATH="/test/deps/usr/bin:$PATH"
export LD_LIBRARY_PATH="/test/deps/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH)"
export XDG_CURRENT_DESKTOP=ubuntu:GNOME GSETTINGS_BACKEND=memory
dock=org.gnome.shell.extensions.dash-to-dock
stock=/usr/share/gnome-shell/extensions/ubuntu-dock@ubuntu.com
replacement=/usr/share/gnome-shell/extensions/dock@a5os
mode_file=/usr/share/gnome-shell/modes/ubuntu.json
restore_terminal() {
  if [[ ! -x /usr/bin/ptyxis ]]; then
    if [[ ! -e /usr/lib/x86_64-linux-gnu/libvte-2.91-gtk4.so.0 ]]; then
      dpkg --install /test/deps/libvte-2.91-gtk4-0_*.deb
    fi
    dpkg --install /test/deps/ptyxis_*.deb
    apt-mark auto libvte-2.91-gtk4-0
  fi
}
restore_terminal
if compgen -G '/test/login-deps/*.deb' >/dev/null; then
  dpkg --install /test/login-deps/*.deb
fi
install -m755 /test/tests/flatpak-fixture /usr/bin/flatpak
systemd-sysusers greetd.conf
apt-mark auto ptyxis
# Restore the Ubuntu baseline only inside the disposable offline container.
# The development host may already have the A5OS dock and Files installed.
if [[ -d /usr/share/a5os/stock ]]; then
  [[ $PWD == /test && -f /test/tests/snap-fixture && -f /run/.containerenv ]]
  dpkg --remove a5os-desktop a5os-harbor a5os-lumen a5os-screen-capture a5os-apps a5os-session-base a5os-greeter
fi
# Exercise both stock desktop metapackages, including on a minimal builder.
if compgen -G '/test/recovery/ubuntu-desktop_*.deb' >/dev/null; then
  dpkg --install /test/recovery/*.deb
fi
ding=/usr/share/gnome-shell/extensions/ding@rastersoft.com
snap_extensions=(/usr/share/gnome-shell/extensions/snapd-{prompting,search-provider}@canonical.com)
find "$stock" "$ding" "${snap_extensions[@]}" -type f -exec sha256sum {} + > /tmp/stock-checksums
sha256sum "$mode_file" /usr/share/glib-2.0/schemas/10_ubuntu-dock.gschema.override >> /tmp/stock-checksums
sha256sum /usr/bin/gnome-control-center /usr/share/wayland-sessions/ubuntu.desktop /usr/share/gnome-background-properties/*-wallpapers.xml >> /tmp/stock-checksums
before=$(gsettings get "$dock" click-action)
shell_before=$(gsettings get org.gnome.shell enabled-extensions)
link=/usr/share/plymouth/themes/default.plymouth
original=$(readlink -f "$link")
mode=$(LC_ALL=C update-alternatives --query default.plymouth | sed -n 's/^Status: //p')
firefox_before=$(dpkg-query -W -f='${db:Status-Status}' firefox 2>/dev/null || true)
# Exercise a real dpkg removal even on hosts that already omitted Insights.
if ! dpkg-query -W -f='${db:Status-Status}' ubuntu-insights 2>/dev/null | grep -Fxq installed; then
  mkdir -p /tmp/insights/DEBIAN
  printf '%s\n' 'Package: ubuntu-insights' 'Version: 1' 'Architecture: all' \
    'Maintainer: Test <test@a5os.invalid>' 'Description: Empty package for removal testing' \
    > /tmp/insights/DEBIAN/control
  dpkg-deb --build /tmp/insights /tmp/insights.deb
  dpkg --install /tmp/insights.deb
fi
touch /tmp/fail-snapshot
if ./a5os apply <<<'REMOVE SNAP'; then exit 1; fi
test -e /tmp/snapshot-attempted
test ! -e /tmp/firefox-removed
test -x /usr/bin/snap
test ! -L /etc/apt/preferences.d/a5os-no-snap.pref
grep -Fq 'snapd-prompting@canonical.com' "$mode_file"
[[ $(dpkg-query -W -f='${db:Status-Status}' ubuntu-insights) == installed ]]
[[ $(dpkg-query -W -f='${db:Status-Status}' firefox 2>/dev/null || true) == "$firefox_before" ]]
# A missing Ghostty launcher must stop the switch before removing Ptyxis.
launcher=/usr/share/applications/com.mitchellh.ghostty.desktop
ptyxis_before=$(dpkg-query -W -f='${db:Status-Status}' ptyxis 2>/dev/null || true)
mv "$launcher" /tmp/ghostty.desktop
if /usr/bin/python3 -I /usr/share/a5os/terminal.py apply; then exit 1; fi
[[ $(dpkg-query -W -f='${db:Status-Status}' ptyxis 2>/dev/null || true) == "$ptyxis_before" ]]
mv /tmp/ghostty.desktop "$launcher"
# A manual terminal survives migration with its launcher still available.
apt-mark manual ptyxis
/usr/bin/python3 -I /usr/share/a5os/terminal.py apply
test -x /usr/bin/ptyxis
apt-mark auto ptyxis
rm /tmp/fail-snapshot
./a5os apply <<<'REMOVE SNAP'
(cd / && sha256sum --check /test/textures.sha256)
test -e /tmp/firefox-removed
test ! -e /usr/bin/snap
for extension in "${snap_extensions[@]}"; do test ! -e "$extension"; done
test -s /var/backups/a5os-snap-*/12.tar
test -s /var/backups/a5os-snap-*/42.tar
test -L /etc/apt/preferences.d/a5os-no-snap.pref
apt-cache policy snapd | grep -F 'Candidate: (none)'
test -x /usr/bin/gnome-software
test -x /usr/bin/gnome-firmware
test -x /usr/lib/a5os/agent-chromium
mkdir -m700 /tmp/browser-home
HOME=/tmp/browser-home XDG_DATA_DIRS=/usr/share/ubuntu:/var/lib/flatpak/exports/share:/usr/share \
    /usr/bin/python3 -I - <<'PY'
import runpy
from gi.repository import Gio

browser = runpy.run_path('/usr/share/a5os/browser.py')
shell = Gio.Settings.new('org.gnome.shell')
key = 'favorite-apps'
browser['associations'](personal=True)
assert shell.get_user_value(key) is None
assert 'org.chromium.Chromium.desktop' in shell.get_strv(key)
shell.set_strv(key, ['custom.desktop', 'firefox_firefox.desktop', 'chromium_chromium.desktop',
                     'snap-store_snap-store.desktop', 'firmware-updater_firmware-updater.desktop'])
for _ in range(2):
    browser['associations'](personal=True)
    assert shell.get_strv(key) == ['custom.desktop', 'org.chromium.Chromium.desktop',
                                  'org.gnome.Software.desktop', 'org.gnome.Firmware.desktop']
PY
/usr/lib/a5os-greeter/select --verify
test "$(cat /etc/X11/default-display-manager)" = /usr/sbin/greetd
test "$(readlink -f /etc/systemd/system/display-manager.service)" = /usr/lib/systemd/system/greetd.service
/usr/bin/python3 -I /usr/share/a5os/cleanup.py verify
test -x /usr/bin/clang
test -x /usr/bin/clangd
test ! -e /usr/bin/ptyxis
test -x /usr/bin/a5os-ghostty
test -f /usr/lib/systemd/user/gnome-session.target.wants/a5os-terminal.service
grep -Fq terminal@a5os "$mode_file"
test -s /usr/share/gnome-shell/extensions/terminal@a5os/extension.js
[[ $(fc-match -f '%{family}' 'JetBrains Mono') == 'JetBrains Mono' ]]
STARSHIP_CONFIG=/usr/share/a5os/terminal/starship.toml starship prompt --status=42 | grep -F 'exit 42'
HOME=/tmp/terminal ghostty +validate-config --config-file=/usr/share/a5os/terminal/config.ghostty
update-alternatives --list x-terminal-emulator | grep -Fx /usr/bin/a5os-ghostty
gsettings get org.gnome.shell favorite-apps | grep -F com.mitchellh.ghostty.desktop
[[ $(fc-match -f '%{family}' Inter) == Inter ]]
generator=/usr/lib/systemd/user-environment-generators/30-systemd-environment-d-generator
env -u FREETYPE_PROPERTIES "$generator" | grep -Fx 'FREETYPE_PROPERTIES="cff:no-stem-darkening=0 autofitter:no-stem-darkening=0"'
FREETYPE_PROPERTIES=cff:no-stem-darkening=1 "$generator" | grep -Fx 'FREETYPE_PROPERTIES=cff:no-stem-darkening=1'
test -x /usr/bin/agent-worktree
test -x /usr/lib/a5os/agent-mcp
test -x /usr/bin/agent-screen
test -x /usr/bin/agent-view
test -s /usr/share/a5os/playwright-test.py
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"tools/list"}' | /usr/bin/agent-mcp | grep -q screen_info
test -f /usr/lib/systemd/system/multi-user.target.wants/a5os-agent-limits.service
test -f /usr/lib/systemd/user/a5osagents.slice
test -x /usr/bin/flow
/usr/bin/sculta --version
desktop-file-validate /usr/share/applications/io.flowtorrent.Flow.desktop
if dpkg-query -L flow-torrent | grep -q 'mimeinfo.cache'; then exit 1; fi
test -s /usr/share/icons/A5OS/icon-theme.cache
test -s /usr/share/icons/A5OS/scalable/actions/window-close-symbolic.svg
test -s /usr/share/icons/A5OS/scalable/mimetypes/application-pdf.svg
test -s /usr/share/icons/A5OS/scalable/places/folder.svg
test -s /usr/share/icons/A5OS/scalable/apps/flow.svg
# The original app IDs must still resolve to their own packaged artwork.
for icon in org.a5os.{Settings,Editor,Preview,Player,Welcome} io.github.andershfranzen.Harbor io.github.lumen.Launcher a5os-screen-capture; do
  test -s "/usr/share/icons/hicolor/scalable/apps/$icon.svg"
  grep -Fxq "Icon=$icon" "/usr/share/applications/$icon.desktop"
  test ! -L "/usr/share/icons/A5OS/scalable/apps/$icon.svg"
done
test ! -e "$stock"
test ! -e "$ding"
test ! -e /usr/bin/nautilus
test ! -e /usr/share/applications/org.gnome.Nautilus.desktop
test ! -e /usr/share/dbus-1/services/org.gnome.Nautilus.service
test -f /usr/lib/systemd/user/xdg-user-dirs.service.d/50-a5os.conf
test -x /usr/libexec/xdg-desktop-portal-gtk
test -x /usr/libexec/xdg-desktop-portal-gnome
/usr/bin/python3 -I /usr/share/a5os/cleanup.py image C
apt-get check
apt-get -s dist-upgrade >/tmp/dist-upgrade
if grep -E '^Inst (nautilus|snapd) |^Remv (ubuntu-session|gnome-shell|a5os-desktop) ' /tmp/dist-upgrade; then exit 1; fi
test -s "$replacement/extension.js"
test -s /usr/share/gnome-shell/extensions/greeter@a5os/gdm.css
test -s /usr/lib/dracut/dracut.conf.d/90-a5os-nvidia.conf
grep -Fxq 'BackgroundStartColor=0x000000' /usr/share/plymouth/themes/a5os/a5os.plymouth
grep -Fxq 'BackgroundEndColor=0x000000' /usr/share/plymouth/themes/a5os/a5os.plymouth
test ! -e /usr/share/plymouth/themes/a5os/throbber-0001.png
test -x /usr/bin/a5os-dock
test ! -e /usr/share/gnome-shell/extensions/dash-to-dock@micxgx.gmail.com
grep -Fq 'dock@a5os' "$mode_file"
for component in panel controls calendar overview tiling switcher shortcuts power osd system; do
  grep -Fq "${component}@a5os" "$mode_file"
  test -s "/usr/share/gnome-shell/extensions/${component}@a5os/extension.js"
done
test -s /usr/share/gnome-shell/extensions/lock@a5os/extension.js
gsettings get org.gnome.shell enabled-extensions | grep -F "'lock@a5os'"
if grep -Eq 'ding@|tiling-assistant@ubuntu.com|lock@a5os|dash-to-dock@|ubuntu-dock@' "$mode_file"; then exit 1; fi
[[ $(gsettings get "$dock" running-indicator-style) == "'DEFAULT'" ]]
[[ $(gsettings get "$dock" custom-background-color) == false ]]
[[ $(gsettings get "$dock" icon-size-fixed) == false ]]
for app in Settings Preview Editor Player Calculator Disks Monitor; do
  test -x "/usr/bin/a5os-${app,,}"
  desktop-file-validate "/usr/share/applications/org.a5os.$app.desktop"
done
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
/usr/bin/lumen search --why Files | grep -F io.github.andershfranzen.Harbor.desktop
test -x /usr/bin/harbor
test -x /usr/lib/harbor/harbor-extension-host
test ! -e /usr/share/ubuntu/applications/org.gnome.Nautilus.desktop
desktop-file-validate /usr/share/applications/io.github.andershfranzen.Harbor.desktop
test -f /usr/share/ubuntu/dbus-1/services/org.freedesktop.FileManager1.service
test ! -e /usr/share/ubuntu/dbus-1/services/org.gnome.Nautilus.service
test ! -e /usr/share/a5os/desktop-file-operations.sh
test -s /usr/share/a5os/neofetch.ascii
fetch_output=$(fastfetch --pipe true)
grep -E "System +A5OS Horizon +· +[^ ]+" <<< "$fetch_output"
grep -F "▄████▄  ██████  ▄████▄  ▄█████" <<< "$fetch_output"
grep -E "Memory +(▰|▱){10} +[0-9]+%" <<< "$fetch_output"
[[ $(readlink "$entry") == "/usr/share/a5os/$alarm" ]]
test -f /usr/lib/systemd/user/a5os-reminders.service
test -f /usr/lib/systemd/user/a5os-reminders.path
test -f /usr/lib/systemd/system/a5os-networkd.path
grep -Fx Name=A5OS /usr/share/wayland-sessions/ubuntu.desktop
test -x /usr/lib/systemd/system-generators/a5os-issue
test -x /usr/bin/gnome-control-center
grep -Fq 'exec /usr/bin/a5os-settings "$@"' /usr/bin/gnome-control-center
test ! -e /usr/share/a5os/settings/system/about/cc-about-page.ui
test ! -e /usr/share/a5os/settings/ubuntu/cc-ubuntu-panel.ui
if grep -E "web-search-provider@|snapd-search-provider@|snapd-prompting@" "$mode_file"; then exit 1; fi
app=/usr/share/a5os/welcome
test -f /usr/lib/systemd/user/gnome-session.target.wants/a5os-welcome.service
desktop-file-validate /usr/share/applications/org.a5os.Welcome.desktop
test ! -e "$app/a5os-workstation.deb"
for tool in git-lfs cargo podman wl-copy; do command -v "$tool"; done
if [[ $mode == auto ]]; then
  [[ $(readlink -f "$link") == /usr/share/plymouth/themes/a5os/a5os.plymouth ]]
  /usr/libexec/plymouth/plymouth-populate-initrd -t /tmp/initrd
  for file in a5os.plymouth watermark.png entry.png lock.png keymap-render.png; do
    test -s "/tmp/initrd/usr/share/plymouth/themes/a5os/$file"
  done
  restore_terminal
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
apt-get --only-upgrade --no-remove install a5os-desktop a5os-harbor a5os-lumen a5os-screen-capture a5os-apps a5os-session-base a5os-greeter
next/a5os verify
subscribe stable
[[ $(apt-cache policy a5os-desktop | awk '/Candidate:/ {print $2}') == "$(cat next/VERSION)" ]]
[[ $(readlink -f "$link") == "$original" ]]
[[ $(gsettings get "$dock" dash-max-icon-size) == 48 ]]
if ./a5os plan; then exit 1; fi

restore_terminal
dpkg --remove a5os-desktop
sha256sum --quiet --check /tmp/stock-checksums
test ! -e /usr/bin/a5os-ghostty
test ! -e /usr/share/ubuntu/xdg-terminal-exec/ubuntu-xdg-terminals.list
test ! -e /usr/lib/environment.d/50-a5os-fonts.conf
test ! -e "$replacement"
for component in panel controls calendar overview tiling switcher shortcuts power osd system; do
  test ! -e "/usr/share/gnome-shell/extensions/${component}@a5os"
done
if dpkg-divert --list | grep ' by a5os-desktop$'; then exit 1; fi
[[ $(readlink -f "$link") == "$original" ]]
[[ ! -L /etc/xdg/fastfetch/config.jsonc ]]
[[ ! -L $entry && ! -L /etc/apt/preferences.d/a5os-no-snap.pref ]]
cmp /test/alarm.desktop "/etc/xdg/autostart/$alarm"
[[ ! -e $app && ! -e /usr/share/applications/org.a5os.Welcome.desktop ]]
[[ ! -e /usr/bin/a5os-agent && ! -L /usr/bin/agent-worktree ]]
[[ ! -e /usr/lib/systemd/system/a5os-agent-limits.service && ! -e /usr/lib/systemd/user/a5osagents.slice ]]
[[ ! -L /usr/lib/systemd/user/gnome-session.target.wants/a5os-welcome.service ]]
[[ ! -e /usr/share/backgrounds/a5os && ! -e /usr/share/plymouth/themes/a5os && ! -e /usr/share/icons/A5OS ]]
[[ ! -e /usr/share/glib-2.0/schemas/90_a5os.gschema.override ]]
[[ $(gsettings get "$dock" click-action) == "$before" ]]
if ./a5os verify; then exit 1; fi
test ! -e /usr/share/ubuntu/dbus-1/services/org.freedesktop.FileManager1.service
test ! -e /usr/share/ubuntu/dbus-1/services/org.gnome.Nautilus.service
test ! -e /usr/share/a5os/desktop-file-operations.sh
dpkg --remove a5os-harbor a5os-lumen a5os-screen-capture a5os-apps a5os-session-base a5os-greeter
test ! -e /usr/bin/a5os-calculator
test ! -e /usr/bin/a5os-disks
test ! -e /usr/bin/a5os-monitor
test ! -e /usr/share/ubuntu/applications/org.gnome.Resources.desktop
test ! -e /usr/share/xdg-desktop-portal/portals/harbor.portal
test ! -e /usr/share/ubuntu/applications/org.gnome.Calculator.desktop
test ! -e /usr/share/ubuntu/applications/org.gnome.DiskUtility.desktop
test ! -e /usr/bin/a5os-editor
test ! -e /usr/share/applications/org.a5os.Settings.desktop
test ! -e /usr/bin/a5os-screen-capture
test ! -e /usr/share/gnome-shell/extensions/screen-capture@a5os
test ! -e /usr/bin/lumen
test ! -e /usr/bin/a5os-dock
test ! -e /usr/share/gnome-shell/extensions/lumen@local
test ! -e /usr/share/glib-2.0/schemas/91_a5os_lumen.gschema.override
test ! -e /usr/share/glib-2.0/schemas/92_a5os_lock.gschema.override
test ! -e /usr/share/gnome-shell/extensions/lock@a5os
for schema in shortcuts overview tiling power osd; do
  test ! -e "/usr/share/glib-2.0/schemas/org.a5os.$schema.gschema.xml"
done
[[ $(gsettings get org.gnome.shell enabled-extensions) == "$shell_before" ]]
test ! -e /usr/bin/harbor
test ! -e /usr/lib/harbor/harbor-extension-host
test ! -e /usr/share/ubuntu/applications/org.gnome.Nautilus.desktop
test ! -e /usr/lib/systemd/user/xdg-user-dirs.service.d/50-a5os.conf
dpkg --install /test/recovery/*.deb
apt-get check
test -x /usr/bin/nautilus
grep -Fq org.freedesktop.impl.portal.FileChooser /usr/share/xdg-desktop-portal/portals/gnome.portal
SANDBOX
echo 'Checks passed.'
