#!/usr/bin/python3 -I
"""A Linux version arrives that the NVIDIA driver does not support yet.

Installs a candidate in a virtual machine, adds the driver from its ISO and then
the kernel packages in PACKAGES, restarts several times and finally supplies a
driver. PACKAGES holds:
  now/      a5os-desktop and a5os-nvidia, when newer than the candidate's
  kernel/   Debian's packages of a kernel that the driver does not build for
  driver/   the a5os-nvidia that contains a module for that kernel
The guest has a fixture card, so no NVIDIA module is ever loaded.
Usage: ~/Agents/debian-trial/vm-slot agent-job tests/nvidia-kernels-vm.py CANDIDATE OUTPUT PACKAGES
"""
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
release = runpy.run_path(str(ROOT / 'tests/release/verify.py'))
VM = release['VM']
STATE = '/var/lib/a5os/nvidia-kernels'
CARD = '''mkdir -p /run/pci/0000:01:00.0; for d in /sys/bus/pci/devices/*; do ln -s "$(readlink -f "$d")" /run/pci/; done
cd /run/pci/0000:01:00.0; echo 0x10de >vendor; echo 0x030000 >class; echo 0x2786 >device; cd /
mount --bind /run/pci /sys/bus/pci/devices'''
MEDIA = '''mkdir -p /srv/{iso,test}; mount -o ro /dev/disk/by-id/virtio-EXTRA0 /srv/iso; mount -o ro /dev/disk/by-id/virtio-EXTRA1 /srv/test'''
APT = 'DEBIAN_FRONTEND=noninteractive apt-get -y --no-install-recommends'
# Two more kernels, so that APT's own rule would give up the working one.
PROBES = {'probe-update': '2', 'linux-image-7.8.1-amd64': '7.8.1-1', 'linux-image-7.8.2-amd64': '7.8.2-1'}


def packages(source, path):
    os.umask(0o022)  # dpkg-deb and APT refuse folders that only their owner can read.
    work = path.with_suffix('.d')
    shutil.copytree(source, work)
    (work / 'probe').mkdir()
    for name, version in PROBES.items():
        build = work / 'build' / name / 'DEBIAN'
        build.mkdir(parents=True)
        (build / 'control').write_text(f'Package: {name}\nVersion: {version}\nArchitecture: amd64\n'
                                       'Maintainer: Test <test@a5os.invalid>\nDescription: Test\n')
        subprocess.run(['dpkg-deb', '--root-owner-group', '-b', build.parent, work / 'probe'], check=True, capture_output=True)
    shutil.rmtree(work / 'build')
    subprocess.run(['chmod', '-R', 'a+rX', work], check=True)
    subprocess.run(['mkfs.ext4', '-q', '-F', '-d', work, path, '900M'], check=True, capture_output=True)
    shutil.rmtree(work)
    return path


def menu(vm):
    """The kernels in the order of the boot menu. The first one starts by itself."""
    return vm.sh("grep -oE '/vmlinuz-[^ ]+' /boot/grub/grub.cfg | sed 's|/vmlinuz-||' | uniq").splitlines()


def told(vm):
    """Whether the person has got the message, and whether it is still in the list."""
    return (vm.sh('test -e ~mira/.local/state/a5os/nvidia-waiting && echo yes', check=False) == 'yes',
            vm.sh('pgrep -fc nvidia-notice.py', check=False) != '0')


def banner(vm):
    """Show the message again. Its first banner can pass while a command still runs."""
    vm.sh('rm -f ~mira/.local/state/a5os/nvidia-waiting; '
          'runuser -u mira -- env XDG_RUNTIME_DIR=/run/user/1000 systemctl --user restart a5os-nvidia-waiting.service')
    return vm.wait('version is waiting', timeout=25, name='message')


def main():
    source, output, extra = (Path(value).resolve() for value in sys.argv[1:4])
    iso, _ = release['candidate'](source)
    output.mkdir(parents=True, exist_ok=True)
    report = release['Report'](output, 'kernels')
    check, image = report.check, release['installed'](report, iso)
    disks = iso, packages(extra, report.work / 'packages.ext4')

    def start(name):
        vm = VM(report.work, image, *disks)
        release['sign_in'](vm, name=name)
        vm.sh(MEDIA)
        vm.sh(CARD)
        return vm

    def state(vm):
        return vm.sh(f'cat {STATE}/waiting 2>/dev/null; dpkg --audit; apt-get check >/dev/null || echo broken', check=False)

    with start('first') as vm:
        old = vm.sh('uname -r')
        vm.sh('mkdir /root/sources; mv /etc/apt/sources.list.d/* /root/sources/; rm -f /etc/apt/sources.list; '
              'echo "deb [trusted=yes] file:/srv/iso/a5os/drivers ./" >/etc/apt/sources.list.d/test.list; apt-get update', timeout=120)
        log = vm.sh(f'{APT} install /srv/test/now/*.deb 2>&1', timeout=600)
        used = vm.sh(f'grep -h "Using the A5OS module" /var/lib/dkms/nvidia/*/{old}/x86_64/log/make.log', check=False)
        check('the driver installs', used, used or log[-700:], stop=True)
        check('its kernel starts and nothing waits', menu(vm)[0] == old and not state(vm), menu(vm))
        check('the initrd is not older than the driver', vm.sh(
            f'[ /boot/initrd.img-{old} -nt /lib/modules/{old}/updates/dkms ] && echo yes', check=False) == 'yes')
        vm.sh('sync')
        vm.poweroff()

    # The driver normally comes with the installation, so its message service
    # already runs when the kernel arrives.
    with start('ready') as vm:
        check('no message before that', told(vm) == (False, False), told(vm))
        log = vm.sh(f'{APT} install /srv/test/kernel/*.deb 2>&1; echo "exit $?"', timeout=900)
        new = vm.sh('basename "$(ls -v /boot/vmlinuz-* | tail -1)"').removeprefix('vmlinuz-')
        check('a kernel arrives that the driver does not build for', new != old and f'does not build for Linux {new}' in log, log[-900:])
        check('APT finishes and no package is half configured', log.endswith('exit 0') and state(vm) == old, state(vm))
        check('the previous kernel starts, the new one stays in the menu', menu(vm)[0] == old and new in menu(vm), menu(vm))
        time.sleep(3)
        check('one message appears by itself', told(vm) == (True, True), told(vm))
        check('it can be read', banner(vm))
        log = vm.sh(f'{APT} install /srv/test/probe/probe-update*.deb 2>&1; echo "exit $?"', timeout=120)
        check('an unrelated update installs', log.endswith('exit 0') and 'NVIDIA' not in log, log[-300:])
        log = vm.sh('dpkg-trigger --by-package=dpkg /usr/lib/modules; dpkg --triggers-only -a 2>&1; echo "exit $?"', timeout=300)
        check('later updates neither build nor repeat it', log.endswith('exit 0') and 'NVIDIA' not in log and 'waits' not in log, log[-300:])
        # Newer kernels that APT would keep in place of the working one.
        vm.sh(f'dpkg -i /srv/test/probe/linux-image-7.8.*.deb; apt-mark auto $(dpkg-query -W -f="\\${{Package}}\\n" "linux-*" | grep -E "[0-9]-amd64$") >/dev/null')
        vm.sh('sync')
        vm.poweroff()

    with start('second') as vm:
        check('the computer restarts with the working kernel', vm.sh('uname -r') == old, vm.sh('cat /proc/cmdline'))
        time.sleep(5)
        check('the message is not repeated', told(vm) == (True, False), told(vm))
        # The owner chooses the new kernel, which also shows that it starts.
        vm.sh(f'''menu=$(grep -oE "gnulinux-advanced-[^' ]*" /boot/grub/grub.cfg | head -1); entry=$(grep -oE "gnulinux-{new}-advanced-[^' ]*" /boot/grub/grub.cfg | head -1)
echo "GRUB_DEFAULT='$menu>$entry'" >/etc/default/grub.d/my.cfg; update-grub 2>&1''', timeout=120)
        check('an own GRUB_DEFAULT leaves the menu alone', menu(vm)[0] == new, menu(vm))
        vm.sh('sync')
        vm.poweroff()

    with start('owner') as vm:
        check('the own choice starts', vm.sh('uname -r') == new, vm.sh('cat /proc/cmdline'))
        # Now the working kernel neither runs nor is one of the two newest.
        plan = vm.sh('apt-get -s autoremove | grep ^Remv', check=False)
        check('autoremove keeps the working kernel', old not in plan, plan)
        control = vm.sh('mv /etc/apt/apt.conf.d/61a5os-nvidia /root/; apt-get -s autoremove | grep ^Remv; mv /root/61a5os-nvidia /etc/apt/apt.conf.d/', check=False)
        check('and would remove it without the protection', f'linux-image-{old}' in control, control)
        vm.sh(f'{APT} autoremove 2>&1', timeout=300)
        check('it is still complete', vm.sh(f'modinfo -k {old} -F version nvidia; ls /boot/*{old} | wc -l; dpkg -l linux-headers-{old} | grep -c ^ii'))
        vm.sh('rm /etc/default/grub.d/my.cfg; update-grub 2>&1; sync', timeout=120)
        vm.poweroff()

    with start('third') as vm:
        check('without the own choice, the working kernel starts again', vm.sh('uname -r') == old)
        banner(vm)
        log = vm.sh(f'{APT} install /srv/test/driver/*.deb 2>&1; echo "exit $?"', timeout=600)
        check('a matching driver arrives', log.endswith('exit 0') and vm.sh(f'modinfo -k {new} -F version nvidia'), log[-700:])
        check('its kernel is first again and nothing waits', menu(vm)[0] == new and not state(vm), menu(vm))
        check('the protection is gone', vm.sh('ls /etc/apt/apt.conf.d') and vm.sh('test -e /etc/apt/apt.conf.d/61a5os-nvidia && echo there', check=False) != 'there')
        time.sleep(3)
        check('the message goes away by itself', told(vm) == (False, False) and
              'version is waiting' not in vm.text().lower(), told(vm))
        report.path.with_name('gone.png').write_bytes(vm.shot().read_bytes())
        vm.sh('sync')
        vm.poweroff()

    with start('last') as vm:
        check('the new kernel starts by itself', vm.sh('uname -r') == new)
        plan = vm.sh(f'{APT} autoremove 2>&1; dpkg --audit; ls /boot', timeout=300)
        check('autoremove may clean up again', f'vmlinuz-{new}' in plan and f'vmlinuz-{old}' not in plan, plan[-500:])
        vm.sh('sync')
        vm.poweroff()
    sys.exit(not all(result['pass'] for result in report.results))


if __name__ == '__main__':
    main()
