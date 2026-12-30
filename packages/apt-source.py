"""Migrate the package filter and the certificate of a generated A5OS subscription.

Lumen runs this when it is configured. It installs even while an old filter hides
a new package, and before an old certificate expires.
"""
import hashlib
import os
from pathlib import Path
import re
import stat
import sys
import tempfile


SOURCE = Path('/etc/apt/sources.list.d/a5os.sources')

# Keep each published filter verbatim. Never widen a custom subset or wildcard.
# Builds 3 and 3.1 predate the NVIDIA command line and settings packages.
BUILD_3 = (b'a5os-desktop a5os-harbor a5os-lumen a5os-screen-capture a5os-apps a5os-greeter'
           b' a5os-session-base a5os-session flow-torrent a5os-sculta xdg-desktop-portal-gnome ghostty'
           b' a5os-nvidia firmware-nvidia-gsp libcuda1 libegl-nvidia0 libgles-nvidia1 libgles-nvidia2'
           b' libglx-nvidia0 libnvcuvid1 libnvidia-allocator1 libnvidia-api1 libnvidia-cfg1'
           b' libnvidia-egl-gbm1 libnvidia-egl-wayland21 libnvidia-egl-xcb1 libnvidia-egl-xlib1'
           b' libnvidia-eglcore libnvidia-encode1 libnvidia-glcore libnvidia-glvkspirv libnvidia-gpucomp'
           b' libnvidia-ml1 libnvidia-ngx1 libnvidia-pkcs11-openssl3 libnvidia-present'
           b' libnvidia-ptxjitcompiler1 libnvidia-rtcore libnvidia-vksc-core libnvoptix1 nvidia-driver'
           b' nvidia-driver-libs nvidia-egl-icd nvidia-kernel-open-dkms nvidia-kernel-support'
           b' nvidia-modprobe nvidia-powerd nvidia-vdpau-driver nvidia-vulkan-icd'
           b' xserver-xorg-video-nvidia')
PREVIOUS = (BUILD_3,)
CURRENT = (b'a5os-desktop a5os-harbor a5os-lumen a5os-screen-capture a5os-apps a5os-greeter'
           b' a5os-session-base a5os-session flow-torrent a5os-sculta xdg-desktop-portal-gnome ghostty'
           b' a5os-nvidia firmware-nvidia-gsp libcuda1 libcudadebugger1 libegl-nvidia0 libgles-nvidia1'
           b' libgles-nvidia2 libglx-nvidia0 libnvcuvid1 libnvidia-allocator1 libnvidia-api1'
           b' libnvidia-cfg1 libnvidia-egl-gbm1 libnvidia-egl-wayland21 libnvidia-egl-xcb1'
           b' libnvidia-egl-xlib1 libnvidia-eglcore libnvidia-encode1 libnvidia-glcore libnvidia-glvkspirv'
           b' libnvidia-gpucomp libnvidia-ml1 libnvidia-ngx1 libnvidia-nvvm4 libnvidia-nvvm704'
           b' libnvidia-opticalflow1 libnvidia-pkcs11-openssl3 libnvidia-present libnvidia-ptxjitcompiler1'
           b' libnvidia-rtcore libnvidia-sandboxutils libnvidia-tileiras libnvidia-vksc-core libnvoptix1'
           b' libxnvctrl0 nvidia-driver nvidia-driver-cuda nvidia-driver-libs nvidia-egl-icd'
           b' nvidia-kernel-open-dkms nvidia-kernel-support nvidia-modprobe nvidia-opencl-icd'
           b' nvidia-persistenced nvidia-powerd nvidia-settings nvidia-vdpau-driver nvidia-vulkan-icd'
           b' xserver-xorg-video-nvidia')

# The certificate in stable.sources. A renewal has the same key with a later expiry
# date. During a change of keys it holds both, so that clients accept either.
CERTIFICATE = b"""\
 -----BEGIN PGP PUBLIC KEY BLOCK-----
 .
 mDMEazIGgBYJKwYBBAHaRw8BAQdAYrQIuHXmZBWkfvnirI1SHfJUKEVQsv595mzG
 xek0wmW0HkE1T1MgVGVzdGluZyBBcmNoaXZlIChIb3Jpem9uKYiWBBMWCgA+FiEE
 cACMZ7IMlt9HMUMEOlFqvVm4OccFAmsyBoACGwMFCQPCZwAFCwkIBwIGFQoJCAsC
 BBYCAwECHgECF4AACgkQOlFqvVm4Ocd5GgEAjvNWTCagvDC1Mv9ZPs+EiTWnxrXt
 n+ZshtzEQqFssPcBAOMdmUo/o5vQ6wUkOTJNtyZuX8YUPOFoWsmeMZFTpIsD
 =/3je
 -----END PGP PUBLIC KEY BLOCK-----
"""
# SHA-256 of every certificate block an earlier release wrote. Only these exact
# bytes are replaced. Anyone else's key, and any other archive, stays as it is.
RETIRED_CERTIFICATES = ()

# Accept a single enabled stanza with an inline certificate. Preserve the URI, suite
# and automatic updates byte for byte. Suites of the Ubuntu line never match.
MANAGED = re.compile(
    rb'# Managed by A5OS\nTypes: deb\n'
    rb'URIs: (?:https://[A-Za-z0-9._~-]|file:///)[A-Za-z0-9._~:/+%\-]*\n'
    rb'Suites: forky-(?:stable|testing)\nComponents: main\nArchitectures: amd64\n'
    rb'Include: ([a-z0-9 .+-]+)\n(?:X-A5OS-Automatic: yes\n)?Signed-By:\n'
    rb'( -----BEGIN PGP PUBLIC KEY BLOCK-----\n \.\n(?: [A-Za-z0-9+/=]+\n)+'
    rb' -----END PGP PUBLIC KEY BLOCK-----\n)')


def replacement(data):
    match = MANAGED.fullmatch(data)
    if not match:
        return None
    packages, certificate = match.groups()
    if packages in PREVIOUS:
        packages = CURRENT
    # A shortened list is local policy and stays. Its certificate still has to be valid.
    if hashlib.sha256(certificate).hexdigest() in RETIRED_CERTIFICATES:
        certificate = CERTIFICATE
    updated = data[:match.start(1)] + packages + data[match.end(1):match.start(2)] + certificate
    return updated if updated != data else None


def pending(path):
    try:
        before = path.lstat()
    except FileNotFoundError:
        return None
    if (before.st_mode != (stat.S_IFREG | 0o644) or before.st_uid != 0 or before.st_gid != 0
            or before.st_nlink != 1 or before.st_size > 65536):
        return None
    updated = replacement(path.read_bytes())
    return (before, updated) if updated is not None else None


def migrate(path):
    change = pending(path)
    if change is None:
        return False
    before, updated = change
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as handle:
        temp = Path(handle.name)
        try:
            handle.write(updated)
            handle.flush()
            temp.chmod(0o644)
            # Do not undo an unsubscribe or concurrent configuration change.
            after = path.lstat()
            if not os.path.samestat(before, after) or before.st_ctime_ns != after.st_ctime_ns:
                return False
            temp.replace(path)
        finally:
            temp.unlink(missing_ok=True)
    return True


if __name__ == '__main__':
    try:
        if migrate(SOURCE):
            print('A5OS updated its package source. Check for updates again to finish upgrading.')
    except OSError as error:
        # A read-only /etc must not leave the launcher half-configured.
        print(f'A5OS could not update {SOURCE}: {error}', file=sys.stderr)
