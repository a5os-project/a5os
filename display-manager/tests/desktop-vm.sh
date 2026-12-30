#!/usr/bin/env bash
# The packaged greeter, GNOME Shell's real lock screen and console recovery in a
# disposable Debian 14 guest. Needs rootless Podman, KVM, e2fsprogs, Tesseract
# and the greeter, session and session base packages in ../dist or $DIST.
#
#   tests/desktop-vm.sh [SCENARIO...]     Build the guest, then run it
#   tests/desktop-vm.sh --image           Build target/desktop-vm only
#
# The guest omits the rest of the A5OS desktop. Its session base is installed
# without checking dependencies, so test those with tests/testing.sh. The lock
# decoration and other Shell extensions are absent.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
dist=$(realpath "${DIST:-../dist}")
image=$(realpath -m "${IMAGE_DIR:-target/desktop-vm}")
tmp=$(mktemp -d)
container=
cleanup() {
    if [[ $container ]]; then podman rm -f "$container" >/dev/null; fi
    rm -rf -- "$tmp"
}
trap cleanup EXIT
mkdir -p "$tmp/context" "$image"
version=$(../a5os version --public)
for name in a5os-greeter a5os-session a5os-session-base; do
    cp "$dist/${name}_${version}_amd64.deb" "$tmp/context/"
done
cat >"$tmp/context/Containerfile" <<'GUEST'
FROM docker.io/library/debian:forky
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
    linux-image-amd64 initramfs-tools systemd-sysv dbus-user-session libpam-systemd polkitd accountsservice \
    greetd cage wlr-randr gnome-shell gnome-session-bin gnome-session-common gnome-settings-daemon gnome-keyring \
    libpam-gnome-keyring xdg-desktop-portal-gnome xdg-desktop-portal-gtk xwayland adwaita-icon-theme fonts-adwaita \
    speech-dispatcher speech-dispatcher-espeak-ng xkb-data libgl1-mesa-dri libegl-mesa0 qemu-guest-agent \
    udev kbd locales sudo procps libsecret-tools gnome-backgrounds dconf-cli
COPY *.deb /tmp/debs/
# Debian's greetd package has to select itself. The passwords exist only here.
RUN set -e; cd /tmp/debs; \
    apt-get install -y --no-install-recommends ./a5os-greeter_*.deb ./a5os-session_*.deb; \
    dpkg --force-depends -i a5os-session-base_*.deb; \
    sed -i 's/^# *en_US.UTF-8/en_US.UTF-8/' /etc/locale.gen; locale-gen; echo LANG=en_US.UTF-8 >/etc/locale.conf; \
    useradd -m -s /bin/bash -G sudo mira; echo 'mira:sample-4711' | chpasswd; echo 'root:sample-4711' | chpasswd; \
    echo '/dev/vda / ext4 rw 0 1' >/etc/fstab; \
    mkdir -p /etc/systemd/system/serial-getty@ttyS0.service.d; \
    printf '%s\n' '[Service]' 'ExecStart=' 'ExecStart=-/bin/bash --norc --noprofile' 'Type=simple' \
        'StandardInput=tty' 'StandardOutput=tty' 'TTYPath=/dev/ttyS0' 'Environment=TERM=dumb PAGER=cat LC_ALL=C.UTF-8' \
        >/etc/systemd/system/serial-getty@ttyS0.service.d/test.conf; \
    systemctl enable serial-getty@ttyS0; systemctl set-default graphical.target; \
    /usr/lib/a5os-greeter/select --verify; rm -rf /tmp/debs
GUEST
podman build -q -t a5os-sign-in-guest "$tmp/context"
container=$(podman create a5os-sign-in-guest)
rm -f "$image/disk.raw"
podman unshare bash -euc '
    root=$(podman mount "$1")
    echo a5os-test >"$root/etc/hostname"
    truncate -s 8G "$2/disk.raw"
    mke2fs -q -t ext4 -d "$root" "$2/disk.raw"
    cp -L "$root/vmlinuz" "$root/initrd.img" "$root/usr/lib/gnome-shell/libshell-51.so" "$2/"
    podman unmount "$1" >/dev/null' _ "$container" "$image"
# Where each pinned module starts in the library, so a test can damage it there.
/usr/bin/python3 -I - "$image" packaging/reviewed.json <<'PY'
from pathlib import Path
import hashlib
import json
import subprocess
import sys

image = Path(sys.argv[1])
data = (image / "libshell-51.so").read_bytes()
found = {}
reviewed = json.loads(Path(sys.argv[2]).read_text())
for name, digests in (reviewed["resources"] | {"ui/layout.js": [reviewed["layout"]["resource"]]}).items():
    module = subprocess.check_output(["gresource", "--section", "shell_js_resources", "extract",
                                      image / "libshell-51.so", f"/org/gnome/shell/{name}"])
    assert hashlib.sha256(module).hexdigest() in digests and data.count(module) == 1, name
    found[name] = (data.index(module), len(module))
(image / "modules.json").write_text(json.dumps(found))
PY
if [[ ${1:-} != --image ]]; then
    /usr/bin/python3 -B tests/desktop-vm.py "$image" "${OUT:-$image/screens}" "$@"
fi
