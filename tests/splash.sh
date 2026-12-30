#!/usr/bin/env bash
# Register the A5OS splash and inspect the initrd files that Plymouth stages.
# Run as root in a disposable Debian container with plymouth-themes.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ -f /run/.containerenv && $EUID == 0 ]] || { echo 'Run in a disposable container.' >&2; exit 2; }
splash=(/usr/bin/python3 -I packages/a5os-desktop/usr/share/a5os/splash.py)
themes=/usr/share/plymouth/themes
defaults=/usr/share/plymouth/plymouthd.defaults
before=$(sha256sum "$defaults")
mkdir -p "$themes/a5os"
install -Dm644 -t /usr/share/fonts/truetype/a5os-geist packages/a5os-session/fonts/*.ttf
cp -P packages/a5os-desktop/usr/share/plymouth/themes/a5os/* "$themes/a5os/"
selected() { [[ $(plymouth-set-default-theme) == "$1" ]] || { echo "Expected theme $1" >&2; exit 1; }; }

"${splash[@]}" configure
"${splash[@]}" configure
"${splash[@]}" verify | grep -Fx 'Selected splash: a5os'
selected a5os
# Everything except the theme stays with Debian, including after an update.
diff <(grep -v '^Theme=' "$defaults") <(grep -v '^Theme=' /usr/share/plymouth/plymouthd.stock)
stock=/usr/share/plymouth/plymouthd.stock
echo 'NewSetting=1' >>"$stock"
if "${splash[@]}" verify; then exit 1; fi
"${splash[@]}" configure
grep -Fxq 'NewSetting=1' "$defaults"
sed -i '/^NewSetting=1$/d' "$stock"
"${splash[@]}" configure

# The passphrase prompt needs its artwork, a readable font, the layout name
# and the Caps Lock hint before the disk is available. The prompt artwork
# links to the installed Plymouth, whose code knows each layout's position.
printf 'XKBMODEL="pc105"\nXKBLAYOUT="dk"\nXKBVARIANT=""\nXKBOPTIONS=""\n' >/etc/default/keyboard
tree=$(mktemp -d)
trap 'rm -rf -- "$tree"' EXIT
/usr/libexec/plymouth/plymouth-populate-initrd -t "$tree"
for file in a5os.plymouth watermark.png entry.png bullet.png lock.png capslock.png keyboard.png keymap-render.png; do
    test -s "$tree$themes/a5os/$file" || { echo "Missing $file" >&2; exit 1; }
done
grep -Fxq 'XKBLAYOUT="dk"' "$tree/etc/default/keyboard"
test -s "$tree/usr/share/X11/xkb/symbols/dk"
grep -Fxq 'Theme=a5os' "$tree$defaults"
cmp "$tree$themes/a5os/keymap-render.png" "$themes/spinner/keymap-render.png"
# Without fontconfig in the initrd, Plymouth loads its font from this path.
font=$(readlink "$tree/usr/share/fonts/Plymouth.ttf")
test -s "$tree$font" || { echo 'Missing prompt font' >&2; exit 1; }

# An administrator's theme wins and survives removal.
printf '[Daemon]\nTheme=spinner\n' >/etc/plymouth/plymouthd.conf
selected spinner
"${splash[@]}" configure
"${splash[@]}" verify | grep -Fx 'Selected splash: spinner'
"${splash[@]}" restore
"${splash[@]}" restore
selected spinner
[[ $(sha256sum "$defaults") == "$before" && ! -e $stock ]]
echo 'Boot splash checks passed.'
