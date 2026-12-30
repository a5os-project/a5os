#!/usr/bin/python3 -I
"""Assemble the Horizon ISO from prepared media and its retained package candidate."""
import argparse
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
release = runpy.run_path(str(ROOT / 'release.py'))
require = release['require']
hash_file = release['package_digest']
DIST = ROOT / 'dist'
IMAGES = ('a5os.btrfs.zst', 'a5os.squashfs')
RECORDS = ('packages.sha256', 'a5os.manifest', 'console.packages.tsv', 'desktop.packages.tsv',
           'inputs.env', 'medium-id')
# Early boot is dracut, sign-in is A5OS and the live tools stay on the medium.
UNWANTED = ('ubuntu-session', 'gnome-shell-ubuntu-extensions', 'snapd', 'nautilus', 'gdm3', 'initramfs-tools',
            'live-boot', 'a5os-standin', 'a5os-upgrade')
EFI = ('bootx64.efi', 'grubx64.efi', 'mmx64.efi')


def validate(media, version, candidate):
    require(not (media / 'a5os/TEST').exists(), 'This is a test image. It cannot become a release.')
    sums = (candidate / 'SHA256SUMS').read_bytes()
    require(sums == (DIST / 'SHA256SUMS').read_bytes() == (media / 'a5os/packages.sha256').read_bytes(),
            'Desktop image and package candidate have different manifests.')
    subprocess.run(['sha256sum', '--strict', '--quiet', '--check', 'SHA256SUMS'], cwd=candidate, check=True)
    records = (media / 'a5os/a5os.manifest').read_text().splitlines()
    installed = {}
    for line in records:
        name, revision = line.split()
        if name in release['PACKAGES']:
            require(name not in installed, f'Duplicate desktop package {name}')
        installed[name] = revision
    versions = release['package_versions'](version)
    # The driver is installed only where a supported card is found. The medium
    # carries it in full, with NVIDIA's packages unmodified.
    module = versions.pop(release['MODULE'], None)
    for name, revision in versions.items():
        require(installed.get(name) == revision, f'Expected {name} {revision} on the desktop image.')
    if module:
        require(release['MODULE'] not in installed, 'The NVIDIA driver may not be part of the desktop image.')
        drivers = media / 'a5os/drivers'
        require((drivers / f"{release['MODULE']}_{module}_{release['ARCH']}.deb").is_file(),
                f"Expected {release['MODULE']} {module} on the medium.")
        for name, (digest, revision, arch) in release['driver_files']().items():
            path = drivers / release['original_filename'](name, revision, arch)
            require(path.is_file() and hash_file(path)[0] == digest, f'NVIDIA package {path.name} differs from its pin.')
        require((media / 'a5os/licenses/nvidia-driver.txt').is_file(), 'Missing the NVIDIA license agreement.')
    # Older image builds included Chromium and recorded it here.
    require(not list((media / 'a5os').glob('*flatpak*')),
            'This desktop image contains Flatpaks, whose source is incomplete. Build it again.')
    for unwanted in UNWANTED:
        require(unwanted not in installed, f'Unexpected desktop package {unwanted}')
    return desktop_image(media)


def desktop_image(media):
    images = [f for f in IMAGES if (media / 'a5os' / f).exists()]
    require(len(images) == 1, 'Expected exactly one complete desktop image.')
    return images[0]


def build_iso(media, image, work, output):
    # Only include declared files from the prepared media tree.
    tree = work / 'tree'
    for folder in ('.disk', 'live', 'a5os/licenses', 'boot/grub', 'EFI/boot'):
        (tree / folder).mkdir(parents=True)
    licenses = [f'a5os/licenses/{p.name}' for p in sorted((media / 'a5os/licenses').iterdir())]
    require(any(name.endswith('/firmware.tsv') for name in licenses), 'Missing firmware license records.')
    inputs = ([f'live/{f}' for f in ('vmlinuz', 'initrd', 'filesystem.squashfs')]
              + [f'a5os/{f}' for f in (*RECORDS, image, image + '.sha256')]
              + licenses + [f'EFI/boot/{f}' for f in EFI])
    if (media / 'a5os/drivers').is_dir():
        (tree / 'a5os/drivers').mkdir()
        inputs += [f'a5os/drivers/{p.name}' for p in sorted((media / 'a5os/drivers').iterdir())]
    # The initramfs starts only the medium with this ID.
    identity = (media / 'a5os/medium-id').read_text().strip()
    require(re.fullmatch(r'\d{4}(-\d\d){6}', identity), 'Invalid medium ID.')
    for name in inputs:
        src = media / name
        require(src.is_file() and not src.is_symlink() and src.stat().st_size, f'Invalid media file {name}')
        shutil.copyfile(src, tree / name)
    shutil.copyfile(ROOT / 'LICENSE', tree / 'A5OS-LICENSE')
    if (media / 'a5os/TEST').exists():
        shutil.copyfile(media / 'a5os/TEST', tree / 'a5os/TEST')
    (tree / '.disk/a5os-installer').write_text('A5OS\n')
    (tree / '.disk/info').write_text('A5OS Horizon amd64\n')
    (tree / 'a5os/install-sources.yaml').write_text(
        'version: 2\nsources:\n  - id: a5os\n    default: true\n    type: fsimage\n'
        f'    variant: desktop\n    path: {image}\n')
    display = (ROOT / 'installer/image/display.cfg').read_text()
    (tree / 'boot/grub/grub.cfg').write_text(display + """set timeout=0
set default=0
menuentry 'Install A5OS' {
    linux /live/vmlinuz boot=live nopersistence noresume a5os.install=1 systemd.unit=a5os-installer.target systemd.gpt_auto=0 systemd.swap=0 systemd.show_status=false quiet loglevel=3 logo.nologo plymouth.enable=0 $display
    initrd /live/initrd
}
""")
    hashes = {p.relative_to(tree).as_posix(): hash_file(p)[0] for p in sorted(tree.rglob('*')) if p.is_file()}
    require(hashes['a5os/' + image] == (tree / 'a5os' / (image + '.sha256')).read_text().strip(),
            'Desktop payload checksum mismatch.')
    (tree / 'SHA256SUMS').write_text(''.join(f'{sha}  ./{name}\n' for name, sha in hashes.items()))

    # One FAT image serves both a GPT USB partition and the El Torito DVD entry.
    esp = work / 'esp.img'
    config = work / 'grub.cfg'
    config.write_text(f'search --no-floppy --fs-uuid --set=root {identity}\n'
                      'set prefix=($root)/boot/grub\nconfigfile $prefix/grub.cfg\n')
    subprocess.run(['mformat', '-i', esp, '-C', '-T', '16384', '-v', 'A5OS_BOOT', '::'], check=True)
    # Debian's GRUB looks here first. Without this file it takes the menu of the
    # first disk with a /.disk/info, which can be another system's medium.
    first = '::/boot/grub/x86_64-efi'
    subprocess.run(['mmd', '-i', esp, '::/EFI', '::/EFI/BOOT', '::/boot', '::/boot/grub', first], check=True)
    subprocess.run(['mcopy', '-i', esp, *(tree / 'EFI/boot' / f for f in EFI), '::/EFI/BOOT/'], check=True)
    subprocess.run(['mcopy', '-i', esp, config, first + '/'], check=True)
    subprocess.run(['xorriso', '-as', 'mkisofs', '-quiet', '-r', '-iso-level', '3', '-V', 'A5OS_HORIZON',
                    '--modification-date=' + identity.replace('-', ''),
                    '-partition_offset', '16', '-append_partition', '2', '0xef', esp,
                    '-appended_part_as_gpt', '-c', 'boot.catalog', '-e',
                    '--interval:appended_partition_2:all::', '-no-emul-boot', '-o', output, tree], check=True)


def test_iso(media, output):
    """Assemble an ISO for virtual machines. It never enters dist/releases."""
    require((media / 'a5os/TEST').is_file(), 'Only media built with --test can become a test ISO.')
    require(not output.exists(), f'{output} already exists.')
    with tempfile.TemporaryDirectory(dir=output.parent) as tmp:
        built = Path(tmp) / 'test.iso'
        build_iso(media, desktop_image(media), Path(tmp), built)
        built.rename(output)
    print(f'{hash_file(output)[0]}  {output}')


def assemble(media):
    require(os.geteuid() != 0, 'Build release media as an ordinary user.')
    os.umask(0o022)
    version = release['VERSION'].read_text().strip()
    public = release['public_version'](version)
    candidate = DIST / public
    dest = DIST / 'releases' / public
    require(not dest.exists(), f'{dest} already exists. Keep the tested release or advance VERSION.')
    image = validate(media, version, candidate)
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        work = Path(tmp)
        stage = work / 'release'
        stage.mkdir()
        iso = stage / subprocess.check_output([ROOT / 'a5os', 'filename', 'iso'], text=True).strip()
        build_iso(media, image, work, iso)
        # Recheck the staged manifests after the potentially long image build.
        require(validate(work / 'tree', version, candidate) == image, 'Desktop image changed during assembly.')
        line = f'{hash_file(iso)[0]}  {iso.name}\n'
        for name in (iso.name + '.sha256', 'SHA256SUMS'):
            (stage / name).write_text(line)
        stage.rename(dest)
        print(f'ISO staged in {dest}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('media', type=Path, help='prepared media directory from installer/image/build')
    parser.add_argument('--test-iso', type=Path, metavar='OUTPUT', help='assemble test media outside dist')
    try:
        args = parser.parse_args()
        if args.test_iso:
            test_iso(args.media.resolve(strict=True), args.test_iso.absolute())
        else:
            assemble(args.media.resolve(strict=True))
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(f'A5OS release: {error}')
