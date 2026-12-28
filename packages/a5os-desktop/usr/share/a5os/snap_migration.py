"""One-way, explicitly confirmed migration on an existing Ubuntu installation."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
import tempfile

import apt_pkg

BACKUPS = Path('/var/backups')
SNAP = '/usr/bin/snap'
DAEMON = '/usr/lib/snapd/snapd'
PREFERENCE = Path('/etc/apt/preferences.d/a5os-no-snap.pref')
# Never remove a native browser or mail client from a third-party APT source.
TRANSITIONS = ('firefox', 'thunderbird', 'chromium-browser', 'chromium-browser-l10n',
               'chromium-chromedriver')
PACKAGES = ('gnome-software-plugin-snap', 'snapd-seed-glue', 'snapd-installation-monitor',
            'fwupd-snap', 'snapd')


def packages():
    apt_pkg.init()
    cache = apt_pkg.Cache(None)
    result = []
    for name in TRANSITIONS + PACKAGES:
        if name not in cache:
            continue
        pkg = cache[name]
        if pkg.current_state == apt_pkg.CURSTATE_NOT_INSTALLED:
            continue
        if pkg.current_state == apt_pkg.CURSTATE_CONFIG_FILES:
            if name == 'snapd':
                sys.exit('Residual snapd configuration. Restore snapd to back up its data before migration.')
            continue
        if pkg.current_state != apt_pkg.CURSTATE_INSTALLED:
            sys.exit(f'Repair the partial installation of {name} first.')
        if name in TRANSITIONS:
            depends = pkg.current_ver.depends_list
            required = 'snapd'
            if name in ('chromium-browser-l10n', 'chromium-chromedriver'):
                if 'chromium-browser' not in result:
                    continue
                required = 'chromium-browser'
            if not any(len(group) == 1 and group[0].target_pkg.name == required
                       for kind in ('PreDepends', 'Depends') for group in depends.get(kind, [])):
                continue
        if pkg.selected_state == apt_pkg.SELSTATE_HOLD:
            sys.exit(f'{name} is held. Review the hold before migration.')
        result.append(name)
    return result


def snap(*args):
    # The empty inventory notice goes to stderr. Silence is never proof that
    # it is safe to remove the daemon.
    return subprocess.check_output([SNAP, *args], text=True, env=dict(os.environ, LC_ALL='C'),
                                   stderr=subprocess.STDOUT if args == ('list',) else None)


def inventory():
    output = snap('list')
    if output.strip() in ('No snaps are installed yet.',
                          "No snaps are installed yet. Try 'snap install hello-world'."):
        return {}
    rows = [line.split() for line in output.splitlines() if line.strip()]
    if (len(rows) < 2 or rows[0][:3] != ['Name', 'Version', 'Rev']
            or any(len(row) < 3 or not re.fullmatch(r'[a-z0-9][a-z0-9_-]*', row[0])
                   for row in rows[1:])):
        sys.exit('Cannot identify the installed snaps.')
    return {row[0]: row[2] for row in rows[1:]}


def snapshots(output):
    if output.strip() == 'No snapshots found.':
        return {}
    rows = [line.split() for line in output.splitlines() if line.strip()]
    if len(rows) < 2 or rows[0] != 'Set Snap Age Version Rev Size Notes'.split():
        sys.exit('Cannot identify the snapshot sets.')
    result = {}
    for row in rows[1:]:
        if len(row) != 7 or not re.fullmatch(r'[1-9][0-9]*', row[0]):
            sys.exit('Unexpected snapshot metadata. Check snap saved.')
        group = result.setdefault(row[0], {})
        if row[1] in group:
            sys.exit('Ambiguous snapshot set.')
        group[row[1]] = row[4]
    return result


def export_snapshot(number, count, destination):
    subprocess.run([SNAP, 'check-snapshot', number], check=True)
    subprocess.run([SNAP, 'export-snapshot', number, destination], check=True)
    # snapd writes the index last. Never extract the archive during migration.
    with tarfile.open(destination, 'r:') as archive:
        files = [m.name for m in archive if m.isfile() and m.size and m.name.endswith('.zip')]
        index = json.load(archive.extractfile('export.json'))
        if index['format'] != 1 or len(files) != count or index['files'] != files:
            sys.exit(f'Incomplete snapshot export {destination}.')
    with destination.open('rb') as stream:
        os.fsync(stream.fileno())


def backup(installed):
    previous = snapshots(snap('saved', '--abs-time'))
    sets = previous.copy()
    if installed:
        # Name disabled snaps explicitly. A bare "snap save" skips them.
        saved = snapshots(snap('save', '--abs-time', *installed))
        if len(saved) != 1 or previous.keys() & saved.keys() or next(iter(saved.values())) != installed:
            sys.exit('The new snapshot does not match the reviewed snaps.')
        sets.update(saved)
    if sets:
        BACKUPS.mkdir(exist_ok=True)
        directory = Path(tempfile.mkdtemp(prefix='a5os-snap-', dir=BACKUPS))
        print(f'Keeping root-only Snap backups in {directory}', flush=True)
        for number, members in sets.items():
            export_snapshot(number, len(members), directory / f'{number}.tar')
        (directory / 'sets.json').write_text(json.dumps(sets, indent=2) + '\n')
        os.sync()
    if snapshots(snap('saved', '--abs-time')) != sets or inventory() != installed:
        sys.exit('Installed snaps or saved sets changed. Review and retry.')
    return sets


def migrate(names):
    if not names:
        return
    if os.geteuid() != 0:
        sys.exit('Administrator privileges are required for migration.')
    subprocess.run(['/usr/bin/dpkg', '--no-act', '--log=/dev/null', '--purge', *names], check=True)
    installed = inventory() if 'snapd' in names else {}
    print('Packages to purge:', ', '.join(names))
    print('All snaps will be removed for all users:', ', '.join(installed) or 'none')
    print('Close all Snap apps. Back up important files separately. Snapshots can exclude data.')
    print('Existing and new snapshots will be exported. App profiles do not transfer to Flatpak.')
    if input('Type REMOVE SNAP to continue: ') != 'REMOVE SNAP':
        sys.exit('Snap removal cancelled.')
    subprocess.run(['/usr/bin/python3', '-I', '/usr/share/a5os/browser.py', 'verify'], check=True)
    if 'snapd' in names:
        exported = backup(installed)
        # Let snapd order applications before their bases. Remove snapd itself last.
        for group in ([s for s in installed if s != 'snapd'], ['snapd'] if 'snapd' in installed else []):
            if group:
                subprocess.run([SNAP, 'remove', '--purge', *group], check=True)
        if inventory():
            sys.exit('Snaps remain installed. Keeping snapd.')
        if snapshots(snap('saved', '--abs-time')) != exported:
            sys.exit('Saved snapshots changed during removal. Keeping snapd.')
    subprocess.run(['/usr/bin/dpkg', '--purge', *names], check=True)


def protect():
    # A package-only upgrade or a cancelled migration must still allow snapd
    # security updates. Leave any administrator preference in place.
    if any(os.path.lexists(path) for path in (SNAP, DAEMON, PREFERENCE)):
        return
    PREFERENCE.parent.mkdir(parents=True, exist_ok=True)
    PREFERENCE.symlink_to('/usr/share/a5os/no-snap.pref')


def main(action):
    if action == 'protect':
        return protect()
    names = packages()
    if action == 'plan':
        if names:
            print('After browser verification and confirmation, purge ' + ', '.join(names))
            if 'snapd' in names:
                print('Remove all installed snaps after exporting snapshots to /var/backups.')
    elif action == 'apply':
        migrate(names)
        protect()
    elif action == 'verify':
        remaining = names + [path for path in (SNAP, DAEMON) if os.path.lexists(path)]
        if remaining:
            sys.exit(f"Snap components still present: {', '.join(remaining)}. Review ./a5os plan.")
    else:
        sys.exit('Usage: snap_migration.py plan | apply | verify | protect')


if __name__ == '__main__':
    try:
        main(*sys.argv[1:])
    except (OSError, EOFError, KeyError, ValueError, tarfile.TarError, subprocess.CalledProcessError) as error:
        sys.exit(f'Snap migration stopped. Check /var/backups for any completed exports. {error}')
