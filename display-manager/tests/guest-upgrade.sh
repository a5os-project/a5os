#!/usr/bin/env bash
# Run as root ONLY in the disposable Ubuntu Desktop guest, after removing gdm3.
# The unpacked archive is supplied by tests/archive.sh on a trusted build machine.
set -euo pipefail
[[ $# == 2 && $1 == /* && $2 =~ ^[A-F0-9]{40}$ ]] || {
    echo 'Usage: guest-upgrade.sh /absolute/archive TEMPORARY_CERTIFICATE_FINGERPRINT' >&2
    exit 2
}
[[ $EUID == 0 && $(systemd-detect-virt --vm) =~ ^(kvm|qemu)$ ]]
[[ $(cat /etc/X11/default-display-manager) == /usr/sbin/greetd ]]
[[ ! -e /usr/sbin/gdm3 ]]
systemctl is-active --quiet greetd
repo=$(realpath -e "$1")
[[ $repo =~ ^/[a-zA-Z0-9_./+-]+$ ]]
cert=$repo/a5os-archive-keyring.gpg
tmp=$(mktemp -d)
# Keep the lists accessible to APT's sandbox, separate from GnuPG state.
lists=/var/lib/apt/a5os-test-${tmp##*/}
mkdir -m755 "$lists"
trap 'rm -rf -- "$tmp" "$lists"' EXIT
export GNUPGHOME=$tmp/key
mkdir -m700 "$GNUPGHOME"
gpg --no-options --batch --show-keys --with-colons "$cert" >"$tmp/keys"
[[ $(awk -F: '$1=="fpr"{print $10}' "$tmp/keys") == "$2" ]]
echo "deb [signed-by=$cert] file://$repo stonking-testing main" >"$tmp/local.list"
mkdir "$lists/partial"
options=(-o "Dir::Etc::sourcelist=$tmp/local.list" -o 'Dir::Etc::sourceparts=-'
         -o "Dir::State::lists=$lists" -o 'APT::Get::List-Cleanup=false')
apt-get "${options[@]}" --error-on=any update
packages=(a5os-desktop a5os-greeter a5os-session-base a5os-harbor a5os-lumen a5os-screen-capture a5os-apps)
old=$(dpkg-query -W -f='${Version}' a5os-greeter)
# gdm3 can leave its dconf-cli dependency unused on a minimal install.
removals() {
    apt-get -s autoremove | awk '$1=="Remv" {print $2}' | LC_ALL=C sort
}
removals >"$tmp/before"
upgrade=(--only-upgrade --no-install-recommends --no-remove install "${packages[@]}")
apt-get "${options[@]}" -s "${upgrade[@]}"
apt-get "${options[@]}" -y "${upgrade[@]}"
new=$(dpkg-query -W -f='${Version}' a5os-greeter)
dpkg --compare-versions "$new" gt "$old"
for package in "${packages[@]}"; do
    [[ $(dpkg-query -W -f='${Version}' "$package") == "$new" ]]
done
[[ -z $(dpkg --audit) ]]
apt-get check
removals >"$tmp/after"
LC_ALL=C comm -13 "$tmp/before" "$tmp/after" >"$tmp/new-removals"
if [[ -s $tmp/new-removals ]]; then cat "$tmp/new-removals" >&2; exit 1; fi
/usr/lib/a5os-greeter/select --verify
[[ ! -e /usr/sbin/gdm3 && $(cat /etc/X11/default-display-manager) == /usr/sbin/greetd ]]
[[ $(readlink -f /etc/systemd/system/display-manager.service) == /usr/lib/systemd/system/greetd.service ]]
echo "Signed upgrade passed from $old to $new."
