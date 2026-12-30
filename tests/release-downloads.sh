#!/usr/bin/env bash
# Assemble a real ISO container around a miniature, unbootable media fixture
# and miniature packages. Nothing enters the release checkout's output tree.
set -euo pipefail
cd "$(dirname "$0")/.."
# The assembler needs xorriso and mtools. Use the pinned image builder when
# this machine has neither.
if ! command -v xorriso >/dev/null || ! command -v mformat >/dev/null; then
    [[ -z ${A5OS_RELEASE_TEST_NESTED:-} ]] || { echo 'The image builder lacks xorriso or mtools' >&2; exit 1; }
    exec podman run --rm --network=none --userns=keep-id --security-opt=label=disable -v "$PWD:$PWD:ro" -w "$PWD" \
        --env A5OS_RELEASE_TEST_NESTED=1 "$(installer/image/build --image-name)" bash "$PWD/tests/release-downloads.sh"
fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
version=$(./a5os version --public)
iso=$(./a5os filename iso)
mkdir -p "$tmp"/{installer,dist,media/{EFI/boot,live,a5os/licenses}}
cp --parents a5os release.py check-defaults.py Makefile VERSION LICENSE installer/release.py installer/image/display.cfg packages/apt-source.py \
    packages/{sculta,flow-torrent,xdg-desktop-portal-gnome,ghostty}/VERSION packages/nvidia/{files,VERSION} "$tmp"
cd "$tmp"
# One tiny package per name and version that a complete release must contain.
python3 -I - <<'PY'
import hashlib
from pathlib import Path
import runpy
import subprocess


def package(name, version, arch, folder):
    control = Path('package', name, 'DEBIAN/control')
    control.parent.mkdir(parents=True)
    control.write_text(f'Package: {name}\nVersion: {version}\nArchitecture: {arch}\n'
                       'Maintainer: Test <test@example.invalid>\nDescription: fixture\n')
    subprocess.run(['dpkg-deb', '--root-owner-group', '--build', f'package/{name}', folder],
                   check=True, stdout=subprocess.DEVNULL)


release = runpy.run_path('release.py')
for name, version in release['package_versions'](Path('VERSION').read_text().strip()).items():
    package(name, version, 'amd64', 'dist')
# Repeat the pinned NVIDIA list with miniature packages and their digests.
Path('media/a5os/drivers').mkdir()
lines = []
for _, name, version, arch, url in release['DRIVER'].values():
    package(name, version, arch, 'media/a5os/drivers')
    path = Path('media/a5os/drivers', url.rpartition('/')[2])
    lines.append(' '.join((hashlib.sha256(path.read_bytes()).hexdigest(), name, version, arch, url)))
Path('packages/nvidia/files').write_text('\n'.join(lines) + '\n')
PY
(cd dist && sha256sum ./*.deb | sed 's|\./||' >SHA256SUMS)
mkdir "dist/$version"
cp dist/{SHA256SUMS,*.deb} "dist/$version/"
for file in media/EFI/boot/{bootx64,grubx64,mmx64}.efi media/live/{vmlinuz,initrd,filesystem.squashfs} \
            media/a5os/{a5os.ext4.zst,console.packages.tsv,desktop.packages.tsv,inputs.env} \
            media/a5os/licenses/{firmware.tsv,firmware-fixture.txt}; do
    echo "fixture $file" >"$file"
done
echo 2031-02-03-04-05-06-07 >media/a5os/medium-id
cp dist/SHA256SUMS media/a5os/packages.sha256
sha256sum media/a5os/a5os.ext4.zst | cut -d' ' -f1 >media/a5os/a5os.ext4.zst.sha256
cp dist/a5os-nvidia_*.deb media/a5os/drivers/
echo 'fixture license' >media/a5os/licenses/nvidia-driver.txt
for f in dist/*.deb; do
    [[ $f != dist/a5os-nvidia_* ]] || continue
    echo "$(dpkg-deb -f "$f" Package) $(dpkg-deb -f "$f" Version)"
done >media/a5os/a5os.manifest
dest=dist/releases/$version
reject() {
    if make release MEDIA="$tmp/media" >log 2>&1; then echo "Unexpected release success. Wanted: $1"; exit 1; fi
    grep -Fq "$1" log || { cat log; exit 1; }
    test ! -e "$dest"
}
echo 'a5os-nvidia 1' >>media/a5os/a5os.manifest
reject 'The NVIDIA driver may not be part of the desktop image'
sed -i '$d' media/a5os/a5os.manifest
driver=$(ls media/a5os/drivers/nvidia-driver_*.deb)
cp "$driver" hidden
echo changed >>"$driver"
reject 'differs from its pin'
mv hidden "$driver"
mv media/a5os/licenses/nvidia-driver.txt hidden
reject 'Missing the NVIDIA license agreement'
mv hidden media/a5os/licenses/nvidia-driver.txt
for name in ubuntu-session snapd gdm3 initramfs-tools a5os-standin; do
    echo "$name 51" >>media/a5os/a5os.manifest
    reject "Unexpected desktop package $name"
    sed -i '$d' media/a5os/a5os.manifest
done
# Media from before Chromium left the image.
echo fixture >media/a5os/desktop.flatpaks.tsv
reject 'contains Flatpaks'
rm media/a5os/desktop.flatpaks.tsv
echo 'Test build' >media/a5os/TEST
reject 'It cannot become a release'
rm media/a5os/TEST
sed -i 's/^a5os-desktop /a5os-desktop 99./' media/a5os/a5os.manifest
reject 'Expected a5os-desktop'
sed -i 's/^a5os-desktop 99\./a5os-desktop /' media/a5os/a5os.manifest
echo stale >>media/a5os/packages.sha256
reject 'different manifests'
cp dist/SHA256SUMS media/a5os/packages.sha256
mv media/a5os/a5os.ext4.zst hidden
reject 'Expected exactly one complete desktop image'
mv hidden media/a5os/a5os.ext4.zst
desktop=$(./a5os filename a5os-desktop)
if [[ ! -f dist/$version/$desktop ]]; then desktop=$(basename "$(ls "dist/$version"/a5os-desktop_*.deb)"); fi
mv "dist/$version/$desktop" hidden
reject "$desktop"
mv hidden "dist/$version/$desktop"
echo damaged >>media/a5os/a5os.ext4.zst
reject 'Desktop payload checksum mismatch'
sed -i '$d' media/a5os/a5os.ext4.zst
echo '../../elsewhere' >media/a5os/medium-id
reject 'Invalid medium ID'
echo 2031-02-03-04-05-06-07 >media/a5os/medium-id
mv media/a5os/licenses/firmware.tsv hidden
reject 'Missing firmware license records'
mv hidden media/a5os/licenses/firmware.tsv
if python3 -I installer/release.py --test-iso "$tmp/test.iso" media 2>log; then exit 1; fi
grep -Fq 'Only media built with --test' log

make release MEDIA="$tmp/media"
(cd "$dest" && sha256sum --strict --check SHA256SUMS && sha256sum --strict --check ./*.sha256)
[[ $(find "$dest" -type f | wc -l) == 3 ]]
xorriso -indev "$dest/$iso" -report_el_torito plain -report_system_area plain >boot 2>&1
grep -q 'UEFI' boot
grep -q 'GPT' boot
[[ $(blkid -p -s UUID -o value "$dest/$iso") == 2031-02-03-04-05-06-07 ]]
7z x -oimage "$dest/$iso" >/dev/null
(cd image && sha256sum --quiet --strict --check SHA256SUMS)
cmp image/a5os/packages.sha256 dist/SHA256SUMS
diff -r image/a5os/drivers media/a5os/drivers
cmp image/a5os/licenses/firmware-fixture.txt media/a5os/licenses/firmware-fixture.txt
test ! -e image/casper
esp='image/[BOOT]/Boot-NoEmul.img'
for file in bootx64.efi grubx64.efi mmx64.efi; do
    mcopy -i "$esp" "::/EFI/BOOT/$file" - | cmp - "media/EFI/boot/$file"
done
# GRUB has to find this first. Otherwise another medium's menu can open.
mtype -i "$esp" ::/boot/grub/x86_64-efi/grub.cfg | grep -F "configfile \$prefix/grub.cfg"
mtype -i "$esp" ::/boot/grub/x86_64-efi/grub.cfg | grep -F -- '--fs-uuid --set=root 2031-02-03-04-05-06-07'
grep -Fxq A5OS image/.disk/a5os-installer
head -c "$(stat -c %s installer/image/display.cfg)" image/boot/grub/grub.cfg | cmp - installer/image/display.cfg
grep -Fq ' $display' image/boot/grub/grub.cfg
for option in boot=live nopersistence a5os.install=1 systemd.swap=0 systemd.gpt_auto=0; do
    grep -qw -- "$option" image/boot/grub/grub.cfg
done
if make release MEDIA="$tmp/media" >log 2>&1; then exit 1; fi
grep -Fq 'already exists' log
echo 'Release media and immutability checks passed.'
