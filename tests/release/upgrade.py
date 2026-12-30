"""Move an installed system to the next candidate, also when the power fails halfway."""
import itertools
import re
import subprocess
import time

import archive
from vm import SIGNED_IN

TOOL = 'python3 -I /usr/share/a5os/updates.py'
RESUME = 'a5os-updates-resume.service'
USER = ('runuser -u mira -- env XDG_CURRENT_DESKTOP=A5OS:GNOME XDG_RUNTIME_DIR=/run/user/1000 '
        'DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus')
# When the power goes, by what dpkg's own log says. The first two leave only some
# packages replaced. The last leaves all of them unpacked and none set up.
CUTS = {'base': 'status half-installed a5os-session-base',
        'greeter': 'status half-installed a5os-greeter',
        'setup': ' configure a5os-'}


def newer(old, new):
    """The packages that an installed system must receive."""
    old, new = archive.packages(old), archive.packages(new)
    changed = {name: version for name, version in new.items() if name in old and old[name] != version}
    for name, version in changed.items():
        if subprocess.run(['dpkg', '--compare-versions', version, 'gt', old[name]], check=False).returncode:
            raise ValueError(f'{name} goes from {old[name]} back to {version}')
    if 'a5os-desktop' not in changed:
        raise ValueError('Both candidates have the same version, so no installed system would get the new one')
    return new


def installed(vm, names):
    listing = vm.sh("dpkg-query -W -f='${db:Status-Status} ${Package} ${Version}\\n' " + ' '.join(names), check=False)
    return {line.split()[1]: line.split()[2] for line in listing.splitlines() if line.startswith('installed ')}


def outdated(vm, wanted):
    have = installed(vm, wanted)
    return {name: version for name, version in have.items() if version != wanted[name]}


def prepare(vm):
    """The private server, automatic installation and a few personal choices."""
    archive.serve(vm)
    vm.sh(f'''{USER} gsettings set org.gnome.desktop.interface color-scheme prefer-light
{USER} gsettings set org.gnome.shell favorite-apps "['org.gnome.Calculator.desktop']"
echo mine >/home/mira/note; chown mira: /home/mira/note''')


def kept(vm):
    return vm.sh(f'''cat /home/mira/note; {USER} gsettings get org.gnome.desktop.interface color-scheme
{USER} gsettings get org.gnome.shell favorite-apps''').splitlines() == ['mine', "'prefer-light'", "['org.gnome.Calculator.desktop']"]


def daily(vm):
    # Debian cannot be reached from the guest, so the run as a whole reports a failure.
    # Drop that and APT's progress, which is written over with carriage returns.
    log = vm.sh(f'{TOOL} daily 2>&1', timeout=400, check=False)
    lines = (line.rsplit('\r', 1)[-1].strip() for line in log.splitlines())
    return '\n'.join(line for line in lines if line and 'debian.org' not in line and '[Working]' not in line)


def offered(vm, wanted):
    """Whether APT sees all of these versions on the server. If not, nothing was tested."""
    rows = vm.sh('apt-cache madison ' + ' '.join(wanted), check=False).splitlines()
    found = {tuple(part.strip() for part in row.split('|')[:2]) for row in rows if 'apt.a5os.dev' in row}
    return set(wanted.items()) <= found


def new_dependencies(vm):
    """Packages from Debian that the new version needs and this system lacks.

    Automatic updates never add packages. They keep back whatever needs one.
    """
    vm.link(True)
    vm.sh('for i in $(seq 30); do getent hosts deb.debian.org >/dev/null && break; sleep 1; done; apt-get update 2>&1 | tail -2', timeout=180)
    plan = vm.sh('apt-get -s --no-install-recommends install a5os-desktop 2>&1', check=False)
    return re.findall('^Inst (\\S+) \\((?!.*A5OS)', plan, re.M), plan


def by_hand(vm):
    """What a person does when packages are kept back."""
    return vm.sh('DEBIAN_FRONTEND=noninteractive apt-get -y -o Dpkg::Options::=--force-confold full-upgrade 2>&1 | tail -30', timeout=900)


def automatic(vm):
    vm.sh(f'{TOOL} set stable automatic')


def slow_repair(vm):
    """Stretch the repair at startup, as on a slow computer, so that sign-in and lock meet it."""
    vm.sh(f'''mkdir -p /etc/systemd/system/{RESUME}.d
printf '[Service]\\nCPUQuota=15%%\\n' >/etc/systemd/system/{RESUME}.d/slow.conf''')


def cut(vm, moment, again=None):
    """Update, and lose the power the moment dpkg logs this line. Nothing is saved first.

    With again, the power also goes during the repair at the next start, at that line.
    """
    if again:
        vm.sh(f'''cat >/etc/systemd/system/second-cut.service <<'E'
[Unit]
ConditionPathExists=!/root/second-cut
Before={RESUME}
[Service]
ExecStartPre=/bin/sh -c ': >/var/log/dpkg.log; touch /root/second-cut; sync'
ExecStart=/bin/sh -c "until grep -qE '{again}' /var/log/dpkg.log; do :; done; echo b >/proc/sysrq-trigger"
[Install]
WantedBy=multi-user.target
E
systemctl enable second-cut.service''')
    vm.sh(f'''cat >/root/cut.sh <<'E'
: >/var/log/dpkg.log
until grep -qE '{moment}' /var/log/dpkg.log; do :; done
echo b >/proc/sysrq-trigger
E
systemd-run -q --unit=cut sh /root/cut.sh; sync; sleep 1
systemd-run -q --no-block --unit=update {TOOL} daily''')
    for _ in range(2 if again else 1):
        vm.lost_power()


def resumed(vm, timeout=400):
    """What the repair at startup did, once it is over. Times count from the start."""
    end = time.monotonic() + timeout
    while True:
        show = dict(line.split('=', 1) for line in vm.sh(
            f'systemctl show {RESUME} -p LoadState,ActiveState,Result,ConditionResult,ExecMainStartTimestampMonotonic,'
            'ExecMainExitTimestampMonotonic').splitlines())
        if show['ActiveState'] in ('inactive', 'failed') or time.monotonic() > end:
            show['start'], show['end'] = (int(show.pop(f'ExecMain{key}TimestampMonotonic')) / 1e6 for key in ('Start', 'Exit'))
            return show
        time.sleep(1)


def printed_steps(vm):
    """The commands that the recovery console shows. The last one brings the sign-in back."""
    return re.findall('^ *(sudo (?!journalctl).*?) *$', vm.sh('cat /usr/share/a5os-greeter/recovery.issue'), re.M)


def repair(vm, password, steps):
    """Follow the printed instructions with the keyboard, as someone without help would."""
    vm.wait('login:', timeout=30)
    vm.type('mira\n')
    vm.wait(r'pass.{1,2}ord:', timeout=30)
    vm.type(password + '\n')
    vm.wait(*SIGNED_IN, timeout=60)
    log = []
    # The words only mark the end of each step. Text recognition read these four
    # correctly every time. The screen is cleared before each, so they can repeat.
    # sudo asks for the password once, and apt asks at most once for each command.
    for word, command in zip(itertools.cycle(('apple', 'banana', 'cherry', 'peach')), steps[:-1], strict=False):
        vm.type(f"clear; {command}; echo {word[:2]}''{word[2:]} $?\n")
        questions = {**({} if log else {r'pass.{1,2}ord for': password}), r'continue\?': 'y'}
        while (seen := vm.wait(rf'^{word} \d', *questions, timeout=200)) in questions:
            vm.type(questions.pop(seen) + '\n')  # An answered question stays on the screen.
        vm.shot(f'repair-{len(log)}')
        log.append(vm.text()[-700:])
    vm.type(f'clear; {steps[-1]}\n')
    return log
