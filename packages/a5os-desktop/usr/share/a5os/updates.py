#!/usr/bin/python3 -I
"""Keep A5OS and Debian updated. No network or interactive work at dpkg time.

The daily run checks both, installs Debian's security fixes unless switched off
and A5OS packages if switched on, and records what failed. Everything else is
announced and waits for Settings.
"""
from contextlib import contextmanager
import fcntl
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import time

SOURCE = Path('/etc/apt/sources.list.d/a5os.sources')
STATE = Path('/var/lib/a5os-updates')
LOCK = Path('/run/a5os-updates.lock')
TEMPLATE = Path(__file__).with_name('stable.sources').read_text()
ARCHIVE = 'https://apt.a5os.dev/debian'
SUITE = 'forky-'
CHANNELS = ('stable', 'testing')
ACTIVE = (*CHANNELS, 'stable-auto', 'testing-auto')
INCLUDE = next(line for line in TEMPLATE.splitlines() if line.startswith('Include: '))
NAMES = INCLUDE.split()[1:]
MARKER = '# Managed by A5OS\n'
AUTOMATIC = 'X-A5OS-Automatic: yes\n'
# Written only when someone switches automatic security updates off in Settings.
# It outlives a removal of the desktop, like any other choice in /etc.
MANUAL = Path('/etc/apt/apt.conf.d/53a5os-security-updates')
# Pauses APT's own jobs, but only while this package is there to replace them.
PERIODIC = Path('/etc/apt/apt.conf.d/54a5os-periodic')
PAUSE = Path(__file__).absolute().with_name('periodic.conf')
UNATTENDED = Path(__file__).with_name('unattended.conf')
REBOOT = Path('/run/reboot-required')
# dpkg keeps numbered files here while it works, and removes them when it is done.
JOURNAL = Path('/var/lib/dpkg/updates')
# Arrives with an older system when someone goes back to a snapshot.
WENT_BACK = Path('/var/lib/a5os/went-back')
# Why the last wish to go back was not fulfilled.
NOT_BACK = Path('/var/lib/a5os/snapshot-failed')
# There while snapshots that only a person deletes fill the disk or /boot.
FULL = Path('/var/lib/a5os/snapshots-full')
DAY = 86400
STALE = 3 * DAY
PAUSE_DAYS = 7


@contextmanager
def locked():
    with LOCK.open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        yield


def atomic(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as handle:
        temp = Path(handle.name)
        try:
            handle.write(data)
            handle.flush()
            temp.chmod(0o644)
            temp.replace(path)
        finally:
            temp.unlink(missing_ok=True)


def official(channel, automatic=False):
    if channel not in CHANNELS:
        raise ValueError('Unknown A5OS channel')
    data = TEMPLATE.replace(SUITE + 'stable', SUITE + channel)
    return data.replace('Signed-By:', AUTOMATIC + 'Signed-By:') if automatic else data


def other_source():
    # Do not subscribe a second time, even under a different filename.
    parent = SOURCE.parent
    for path in [parent.parent / 'sources.list', *parent.glob('*.list'), *parent.glob('*.sources')]:
        if path == SOURCE or not path.is_file():
            continue
        data = path.read_text(errors='replace')
        # Match the host, so that the Ubuntu line's address counts as well.
        if any(s in data for s in ('//apt.a5os.dev', *(SUITE + channel for channel in CHANNELS))):
            return True
    return False


def status():
    """Only exact, pinned sources can be edited in Settings or run unattended."""
    if SOURCE.is_symlink() or other_source():
        return 'custom'
    if not SOURCE.exists():
        return 'offer' if (STATE / 'offer').exists() else 'off'
    if not SOURCE.is_file():
        return 'custom'
    data = SOURCE.read_text(errors='replace')
    for channel in CHANNELS:
        if data == official(channel, True):
            return channel + '-auto'
        if data == official(channel):
            return channel
    return 'custom'


def configure(fresh, opt_out):
    # A missing file after initial setup is an administrator's opt-out.
    if (STATE / 'initialized').exists():
        return
    STATE.mkdir(parents=True, exist_ok=True)
    if status() == 'off' and not opt_out:
        if fresh:
            atomic(SOURCE, official('stable').encode())
            (STATE / 'owned').touch()
        else:
            (STATE / 'offer').touch()
    (STATE / 'initialized').touch()


def remove():
    # Pre-existing CLI subscriptions and administrator edits survive removal.
    if (STATE / 'owned').exists() and status() in ACTIVE:
        SOURCE.unlink()
    for name in ('initialized', 'offer', 'owned', 'checked', 'kept-back', 'checks.json'):
        (STATE / name).unlink(missing_ok=True)
    if PERIODIC.is_symlink() and PERIODIC.readlink() == PAUSE:
        PERIODIC.unlink()


def apt_options(source, parts='-'):
    return ['-o', f'Dir::Etc::sourcelist={source}', '-o', f'Dir::Etc::sourceparts={parts}',
            '-o', 'APT::Get::List-Cleanup=false']


def refresh(source, parts='-'):
    subprocess.run(['/usr/bin/apt-get', '--error-on=any', *apt_options(source, parts),
                    '-o', 'Acquire::Retries=1', '-o', 'Acquire::https::Timeout=20', 'update'],
                   check=True)


def refresh_others():
    """Refresh Debian and any other source. Ours is checked and reported by itself."""
    with tempfile.TemporaryDirectory() as tmp:
        for path in SOURCE.parent.glob('*'):
            if path.suffix in ('.list', '.sources') and path != SOURCE:
                (Path(tmp) / path.name).symlink_to(path)
        refresh(SOURCE.parent.parent / 'sources.list', tmp)


def security_automatic():
    """Read APT's configuration, where an administrator's later file also counts."""
    # Without our policy file nothing limits unattended-upgrade to security fixes.
    result = subprocess.run(['/usr/bin/apt-config', 'dump', '--format', '%v%n', 'A5OS::Automatic-Security-Updates'],
                            capture_output=True, text=True, check=False)
    return result.stdout == 'true\n'


def set_security(automatic):
    if automatic:
        MANUAL.unlink(missing_ok=True)
    else:
        atomic(MANUAL, b'// Written by Settings. Debian security updates wait for you.\n'
                       b'A5OS::Automatic-Security-Updates "false";\n'
                       b'APT::Periodic::Unattended-Upgrade "0";\n')
    if security_automatic() != automatic:
        raise ValueError('Another APT configuration file decides about security updates')


def checks():
    """Outcome of each part of the daily run: last success, or failing since when."""
    try:
        data = json.loads((STATE / 'checks.json').read_text())
    except (FileNotFoundError, ValueError):
        return {}
    return data if isinstance(data, dict) else {}


def record(name, failed):
    data = checks()
    entry = data.get(name, {})
    now = int(time.time())
    data[name] = {**entry, 'failing': entry.get('failing', now)} if failed else {'success': now}
    atomic(STATE / 'checks.json', json.dumps(data).encode())


def failing(name):
    return 'failing' in checks().get(name, {})


def unchecked_since(name):
    """When a check that keeps failing last worked, once that is three days ago."""
    entry = checks().get(name, {})
    if 'failing' not in entry:
        return None  # A computer that was switched off is not a failure.
    since = entry.get('success', entry['failing'])
    return since if time.time() - since >= STALE else None


def attempt(name, action):
    """Run one part. Whatever goes wrong is recorded and the next part still runs."""
    try:
        action()
    except Exception as error:  # noqa: BLE001 APT's Python errors share no base class.
        print(f'{name} failed: {error}', file=sys.stderr, flush=True)
        record(name, True)
        return False
    record(name, False)
    return True


def replace_source(data):
    # Used by the CLI and Settings. Failed validation leaves the old source active.
    if SOURCE.is_symlink() or (SOURCE.exists() and not SOURCE.is_file()):
        raise ValueError(f'Refusing to overwrite an unmanaged {SOURCE}')
    before = SOURCE.read_bytes() if SOURCE.exists() else None
    if before is not None and not before.startswith(MARKER.encode()):
        raise ValueError(f'Refusing to overwrite an unmanaged {SOURCE}')
    with tempfile.TemporaryDirectory() as tmp:
        proposal = Path(tmp) / 'a5os.sources'
        proposal.write_text(data)
        refresh(proposal)
    if SOURCE.is_symlink() or (SOURCE.read_bytes() if SOURCE.exists() else None) != before:
        raise ValueError('The APT source changed during validation')
    atomic(SOURCE, data.encode())


def change(expected, choice):
    if status() != expected:
        raise ValueError('Review the current source before changing it')
    if choice in ('security-automatic', 'security-manual'):
        set_security(choice == 'security-automatic')
        return
    if expected == 'custom':
        raise ValueError('Review the current source before changing it')
    if choice == 'off':
        SOURCE.unlink(missing_ok=True)
        (STATE / 'owned').unlink(missing_ok=True)
    elif choice in CHANNELS:
        # Consent to unattended installation never follows a channel switch.
        replace_source(official(choice))
        (STATE / 'owned').touch()
    elif choice in ('automatic', 'manual') and expected in ACTIVE:
        data = official(expected.split('-')[0], choice == 'automatic')
        atomic(SOURCE, data.encode())
        (STATE / 'owned').touch()
    else:
        raise ValueError('Invalid update preference')
    for name in ('offer', 'kept-back'):
        (STATE / name).unlink(missing_ok=True)


def upgrade_command(source):
    # Plain apt-get upgrade honors holds and never adds or removes a package.
    # Only the scoped source and installed packages enter its resolver. A new
    # dependency or recommendation therefore keeps a package back, along with
    # everything pinned to its version. tests/updater.py runs this command.
    return ['/usr/bin/apt-get', *apt_options(source), '--no-remove', '-y',
            '-o', 'DPkg::Lock::Timeout=60',
            '-o', 'APT::Get::Upgrade-Allow-New=false',
            '-o', 'Dpkg::Options::=--force-confold', 'upgrade']


def kept_back():
    """Packages the last automatic run left behind that are still outdated."""
    path = STATE / 'kept-back'
    if not path.exists() or not status().endswith('-auto'):
        return []
    import apt_pkg

    apt_pkg.init_system()
    wanted = dict(line.split('=', 1) for line in path.read_text().splitlines())
    found = subprocess.run(['/usr/bin/dpkg-query', '-W', '-f=${db:Status-Status} ${Package} ${Version}\\n', *wanted],
                           capture_output=True, text=True).stdout if wanted else ''
    return [f'{name}={wanted[name]}' for state, name, version in map(str.split, found.splitlines())
            if state == 'installed' and apt_pkg.version_compare(version, wanted[name]) < 0]


def upgrade(choice):
    if status() != choice:
        return
    subprocess.run(upgrade_command(SOURCE), env={**os.environ, 'DEBIAN_FRONTEND': 'noninteractive'}, check=True)
    # APT exits successfully even when it keeps packages back. Record them for the
    # status and the notification. A person has to decide about the other packages
    # they need.
    kept = list(available(choice.split('-')[0]))
    atomic(STATE / 'kept-back', ''.join(f'{package}\n' for package in kept).encode())
    if kept:
        print('Kept back for review in Settings:', *kept, flush=True)


def interrupted():
    """Whether dpkg stopped halfway, for example because the power went."""
    if any(path.name.isdigit() for path in JOURNAL.glob('*')):
        return True
    states = subprocess.run(['/usr/bin/dpkg-query', '-W', '-f=${db:Status-Status} ${db:Status-Eflag}\\n'],
                            capture_output=True, text=True, check=True).stdout
    return any(not line.startswith(('installed ', 'config-files ', 'not-installed ')) or not line.endswith(' ok')
               for line in states.splitlines())


def went_back():
    """What the last return to a snapshot left behind, for as long as updates wait.

    The initramfs wrote it, and its clock can be wrong by years. The days count from the
    first check that worked, because APT refuses sources when the clock is wrong.
    """
    try:
        text = WENT_BACK.read_text(errors='replace')
    except FileNotFoundError:
        return {}
    back = dict(line.split('=', 1) for line in text.splitlines() if '=' in line)
    since = back.get('since', '')
    if since.isdigit() and time.time() >= int(since) + PAUSE_DAYS * DAY:
        return {}
    return back


def start_pause():
    if back := went_back():
        if 'since' not in back:
            text = WENT_BACK.read_text(errors='replace')
            atomic(WENT_BACK, f'{text}since={int(time.time())}\n'.encode())


def finish_interrupted(choice):
    """Complete what was started. APT refuses every other installation until then."""
    if not interrupted():
        return
    print('Completing an interrupted installation', flush=True)
    env = {**os.environ, 'DEBIAN_FRONTEND': 'noninteractive'}
    # A package that was only partly unpacked cannot be set up. APT fetches it again.
    # If another program is installing right now, it holds dpkg's lock and both wait or fail.
    subprocess.run(['/usr/bin/dpkg', '--force-confold', '--configure', '-a'], env=env, check=False)
    # Our own archive first, so that Debian's later packages stay out of an A5OS update.
    for options in ([apt_options(SOURCE)] if choice in ACTIVE else []) + [[]]:
        if not interrupted():
            return
        subprocess.run(['/usr/bin/apt-get', *options, '--no-remove', '-y', '-o', 'DPkg::Lock::Timeout=60',
                        '-o', 'Dpkg::Options::=--force-confold', '--fix-broken', 'install'], env=env, check=False)
    if interrupted():
        raise RuntimeError('Some packages are still only partly installed')


def install_security():
    # Debian's own tool, limited by 52a5os-updates to the security archive. It never
    # restarts. APT's hooks run as in any other upgrade, so a kernel or driver that
    # fails its trial build stops the transaction before anything changes.
    subprocess.run(['/usr/bin/unattended-upgrade'], check=True,
                   env={**os.environ, 'DEBIAN_FRONTEND': 'noninteractive', 'APT_CONFIG': str(UNATTENDED)})


def daily():
    choice = status()
    done = []
    # The update that someone just went back from would return the same night.
    wait = bool(went_back())
    if wait:
        print('Automatic installation waits a week after going back to a snapshot', flush=True)
    try:
        if choice in ACTIVE:
            done.append(attempt('a5os', lambda: refresh(SOURCE)))
        checked = all(done)
        # Also without a network. APT downloads everything before it starts.
        done.append(attempt('interrupted', lambda: finish_interrupted(choice)))
        if checked and choice.endswith('-auto') and not wait:
            done.append(attempt('a5os-install', lambda: upgrade(choice)))
        done.append(attempt('debian', refresh_others))
        # Install what is known even if some other source could not be checked.
        if security_automatic() and not wait:
            done.append(attempt('security-install', install_security))
        if wait and not (failing('debian') and (choice not in ACTIVE or failing('a5os'))):
            start_pause()
    finally:
        # Wake logged-in sessions after dpkg exits, including after a failure.
        (STATE / 'checked').touch()
    if not all(done):
        raise RuntimeError('Part of the daily check failed. The next one runs in a few hours.')


def upgradable(cache, apt_pkg):
    for pkg in cache:
        if pkg.is_upgradable and pkg._pkg.selected_state != apt_pkg.SELSTATE_HOLD:
            yield pkg, [origin for origin in pkg.candidate.origins if origin.trusted]


def available(channel):
    """A5OS updates as the automatic updater sees them, from its source alone."""
    import apt
    import apt_pkg

    apt_pkg.init_config()
    saved = {key: apt_pkg.config.find(key) for key in ('Dir::Etc::sourcelist', 'Dir::Etc::sourceparts')}
    try:
        apt_pkg.config.set('Dir::Etc::sourcelist', str(SOURCE))
        apt_pkg.config.set('Dir::Etc::sourceparts', '-')
        with apt.Cache(memonly=True) as cache:
            return [f'{pkg.name}={pkg.candidate.version}' for pkg, origins in upgradable(cache, apt_pkg)
                    if pkg.name in NAMES and any(o.origin == 'A5OS' and o.archive == SUITE + channel for o in origins)]
    finally:
        for key, value in saved.items():
            apt_pkg.config.set(key, value)


def build_number(version):
    match = re.fullmatch(r'[0-9]+\.[0-9]+\.[0-9]+(?:~[a-z0-9.]+)?\+debian14\.([0-9]+(?:\.[0-9]+)*)', version)
    return match[1] if match else None


def review(cache, packages):
    """Match the actual PackageKit selection. Never estimate from a partial list."""
    result = {}
    total = 0
    complete = True
    for name, version, arch in packages:
        key = name if arch == 'all' else f'{name}:{arch}'
        candidate = cache[key].candidate if key in cache else None
        if not candidate or candidate.version != version or candidate.architecture not in (arch, 'all'):
            complete = False
            continue
        if not candidate.size:
            complete = False
        total += candidate.size
        if name != 'a5os-desktop' or not build_number(version):
            continue
        # python-apt reads the first record when several archives offer this version.
        origin = next(iter(candidate.origins), None)
        if not (origin and origin.trusted and origin.origin == 'A5OS' and origin.site == 'apt.a5os.dev'
                and origin.archive in ('forky-stable', 'forky-testing')):
            continue
        raw = candidate.record.get('X-A5OS-Notes', '')
        if raw and len(raw) <= 8192:
            try:
                notes = json.loads(raw)
                if isinstance(notes, dict) and notes.get('version') == version:
                    result['notes'] = notes
            except ValueError:
                pass
    if complete and total:
        result['bytes'] = total
    return result


def debian_updates():
    """Return pending security fixes, other Debian updates and whether this is testing."""
    import apt
    import apt_pkg

    security, other, testing = [], [], False
    with apt.Cache(memonly=True) as cache:
        for pkg, origins in upgradable(cache, apt_pkg):
            debian = [o for o in origins if o.origin == 'Debian']
            # Packages that A5OS ships itself follow our releases, not Debian's.
            if not debian or pkg.name in NAMES:
                continue
            testing = testing or any(o.archive == 'testing' for o in debian)
            fix = any(o.label == 'Debian-Security' for o in debian)
            (security if fix else other).append(f'{pkg.name}={pkg.candidate.version}')
    return security, other, testing


def send(title, body, name='updates'):
    # GNOME keeps the action after this one-shot process exits. Settings can
    # be activated over D-Bus even when no Settings window is open.
    from gi.repository import Gio, GLib

    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    fields = {'title': GLib.Variant('s', title), 'body': GLib.Variant('s', body),
              'default-action': GLib.Variant('s', 'app.updates')}
    bus.call_sync('org.gtk.Notifications', '/org/gtk/Notifications', 'org.gtk.Notifications',
                  'AddNotification', GLib.Variant('(ssa{sv})', ('org.a5os.Settings', name, fields)),
                  None, Gio.DBusCallFlags.NONE, 5000, None)


def once(seen, key, *message):
    """Send a message when its key changes. An empty key only forgets the last one."""
    if not key:
        seen.unlink(missing_ok=True)
    elif not seen.exists() or seen.read_text() != key:
        send(*message)
        atomic(seen, key.encode())


def count(number, thing):
    return f'{number} {thing}' + ('' if number == 1 else 's')


def notify_updates(state, choice):
    channel = choice.split('-')[0]
    ours = available(channel) if channel in CHANNELS else []
    kept = kept_back() if ours else []
    security, other, testing = debian_updates()
    build = next((build_number(p.split('=', 1)[1]) for p in ours if p.startswith('a5os-desktop=')), None)
    failed = failing('interrupted') or (ours and failing('a5os-install')) or (security and failing('security-install'))
    if failed:
        title = 'Updates could not be installed'
    elif kept:
        title = 'Updates need your review'
    elif build:
        title = f'A5OS Horizon · Build {build} available'
    else:
        title = 'Updates available'
    lines = []
    if security:
        lines.append(f"{count(len(security), 'Debian security fix').replace('fixs', 'fixes')} "
                     f"{'is' if len(security) == 1 else 'are'} waiting.")
    if kept:
        names = ', '.join(package.split('=')[0] for package in kept)
        lines.append(f'Not installed automatically because they change other packages: {names}.')
    elif ours and (not build or failed):
        lines.append(f"{count(len(ours), 'A5OS update')}.")
    if other:
        lines.append(f"{count(len(other), 'Debian update')}." + (
            ' Debian 14 is still in testing, so security fixes also arrive this way.' if testing else ''))
    lines.append('Select Check for Updates in Settings to review and install.')
    pending = sorted((*security, *ours, *other))
    once(state / 'update-versions', '\n'.join((title, *pending)) if pending else '', title, ' '.join(lines))


def notify_went_back(state):
    back = went_back()
    if not back:
        return
    # The banner shows about 125 characters. The list keeps the rest.
    text = (f"/srv, /opt, /root and /var are also from {back.get('date')}. "
            f"To undo: sudo a5os-snapshot restore {back.get('undo')}. Updates wait {PAUSE_DAYS} days.")
    if names := back.get('accounts'):
        text = f"The old password counts again for {names.replace(',', ', ')}. {text}"
    if stayed := back.get('stayed'):
        text += f" Newer files from {stayed.replace(chr(9), ', ')} are only in snapshot {back.get('undo')}."
    once(state / 'went-back', back.get('token', ''), 'Earlier system restored', text, 'went-back')


def notify_not_back(state):
    try:
        text = NOT_BACK.read_text(errors='replace').strip()
    except FileNotFoundError:
        return
    once(state / 'snapshot-failed', text, 'Going back did not happen', text.split(': ', 1)[-1], 'snapshot-failed')


def notify_full(state):
    title = FULL.read_text(errors='replace').split('.')[0] if FULL.exists() else ''
    # The same key every day, so it comes back only after there was room again.
    once(state / 'snapshots-full', 'full' if title else '', title,
         'Only you can delete the snapshots that you keep. To see their size: sudo a5os-snapshot list', 'snapshots-full')


def notify_problems(state):
    old = {name: since for name in ('a5os', 'debian') if (since := unchecked_since(name))}
    if old:
        since = min(old.values())
        what = {'a5os': 'A5OS', 'debian': 'Debian'}
        names = ' and '.join(what[name] for name in old)
        day = time.strftime('%-d %B', time.localtime(since))
        # Repeat weekly while it lasts.
        weeks = int((time.time() - since) // (7 * DAY))
        once(state / 'update-check', f"{' '.join(old)} {since} {weeks}", 'Updates have not been checked',
             f'The last successful check for {names} updates was on {day}. Security fixes may be missing. '
             'Check your connection, then select Check for Updates in Settings.', 'updates-check')
    else:
        once(state / 'update-check', '')
    # Kernel fixes only protect after a restart, which is the user's decision.
    boot = Path('/proc/sys/kernel/random/boot_id').read_text() if REBOOT.exists() else ''
    once(state / 'update-restart', boot, 'Restart to finish updating',
         'Installed updates, such as a new kernel, take effect after a restart.', 'updates-restart')


def notify():
    from gi.repository import GLib

    state = Path(GLib.get_user_state_dir()) / 'a5os'
    choice = status()
    if choice == 'offer' and not (state / 'update-invitation').exists():
        send('Get A5OS updates', 'Open Settings to subscribe to Stable and get daily update checks.', 'updates-offer')
        atomic(state / 'update-invitation', b'1\n')
    notify_went_back(state)
    notify_not_back(state)
    notify_full(state)
    notify_problems(state)
    notify_updates(state, choice)


def main(args):
    if args == ['review'] and os.geteuid() != 0:
        import apt

        packages = json.loads(sys.stdin.buffer.read(1024 * 1024))
        with apt.Cache(memonly=True) as cache:
            print(json.dumps(review(cache, packages)))
        return
    if args == ['status']:
        print(status())
        # Settings reads the first line. Report what the last run left behind.
        kept = kept_back()
        if kept:
            print('kept-back', *(package.split('=')[0] for package in kept))
        print('security', 'automatic' if security_automatic() else 'manual')
        if back := went_back():
            # The last day, once a check has shown that the clock is right.
            end = int(back['since']) + PAUSE_DAYS * DAY if back.get('since', '').isdigit() else None
            print('paused', *([time.strftime('%Y-%m-%d', time.localtime(end))] if end else []))
        old = [name for name in ('a5os', 'debian') if unchecked_since(name)]
        if old:
            print('unchecked', *old)
        return
    if args == ['notify'] and os.geteuid() != 0:
        notify()
        return
    if os.geteuid() != 0:
        raise PermissionError('Administrator authorization required')
    system = platform.freedesktop_os_release()
    supported = system.get('ID') in ('debian', 'a5os') and system.get('VERSION_CODENAME') == 'forky'
    if args in (['configure'], ['upgrade']):
        if not supported:
            return
        if not PERIODIC.exists() and not PERIODIC.is_symlink():
            PERIODIC.symlink_to(PAUSE)
        configure(args == ['configure'], os.environ.get('A5OS_NO_UPDATES') == '1')
        return
    if args == ['remove']:
        remove()
        return
    if not supported:
        raise ValueError('Requires a Debian 14 (forky) target')
    with locked():
        if args == ['daily']:
            daily()
        elif args == ['resume']:
            if not attempt('interrupted', lambda: finish_interrupted(status())):
                raise RuntimeError('The daily check tries again')
        elif len(args) == 3 and args[0] == 'set':
            change(args[1], args[2])
        else:
            raise ValueError('Unknown update operation')


if __name__ == '__main__':
    try:
        main(sys.argv[1:])
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        sys.exit(f'A5OS updates: {error}')
