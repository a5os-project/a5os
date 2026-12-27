"""Resolve Ubuntu's NVIDIA desktop stack on the target, without installing it."""
from pathlib import Path
import re
import sys

import apt_pkg
from UbuntuDrivers import detect


def graphics_devices(pci):
    for device in pci.iterdir():
        try:
            if (device / 'vendor').read_text().strip() == '0x10de' and (device / 'class').read_text().startswith('0x03'):
                yield device
        except FileNotFoundError:
            continue  # Device unplugged during enumeration.


def recommendation(cache):
    # Use Ubuntu's modalias and kernel ABI matching. Exclude OEM, compute,
    # third-party and unrelated device drivers from the APT transaction.
    drivers = detect.system_driver_packages(cache, include_oem=False)
    for name, info in drivers.items():
        if not (re.fullmatch(r'nvidia-driver-\d+(-open)?', name) and info.get('recommended')
                and info.get('from_distro') and info.get('free') is False):
            continue
        modules = detect.get_linux_modules_metapackage(cache, name)
        if not modules:
            break
        candidate = apt_pkg.DepCache(cache).get_candidate_ver(cache[modules])
        if candidate and candidate.file_list[0][0].origin == 'Ubuntu':
            return [name, modules]
    return []


def resolve(action, pci=Path('/sys/bus/pci/devices')):
    devices = list(graphics_devices(pci))
    if not devices:
        return []
    if all((device / 'driver').resolve().name == 'nvidia' for device in devices):
        print('NVIDIA graphics driver is active. Keeping the current driver.', file=sys.stderr)
        return []

    apt_pkg.init()
    cache = apt_pkg.Cache(None)
    packages = recommendation(cache)
    if not packages:
        print('Warning: NVIDIA graphics detected but no matching Ubuntu desktop driver and kernel modules '
              'were found. Check the restricted component and APT indexes.', file=sys.stderr)
        return []
    missing = [name for name in packages if cache[name].current_state != apt_pkg.CURSTATE_INSTALLED]
    if not missing:
        print('NVIDIA packages installed but the driver is not active. Reboot and complete any Secure Boot '
              'key enrollment. If the driver stays inactive, check nvidia-smi.', file=sys.stderr)
        return []
    if action == 'verify':
        sys.exit('Missing recommended NVIDIA packages: ' + ', '.join(missing))
    print('NVIDIA graphics detected. Including ' + ' and '.join(packages) +
          '. Reboot after installation and complete Secure Boot key enrollment if prompted.', file=sys.stderr)
    return packages


if __name__ == '__main__':
    if len(sys.argv) != 2 or sys.argv[1] not in ('plan', 'apply', 'verify'):
        sys.exit('Usage: nvidia.py {plan|apply|verify}')
    for package in resolve(sys.argv[1]):
        print(package)
