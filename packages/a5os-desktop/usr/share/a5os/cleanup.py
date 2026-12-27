"""Use Ubuntu's APT and GSettings APIs to keep the default package set small."""
import os
from pathlib import Path
import subprocess
import sys

import apt_pkg

# Both Ubuntu metapackages require Nautilus. a5os-session-base takes over
# their GNOME dependencies before cleanup, including the release upgrader.
FILES = ('ubuntu-desktop', 'ubuntu-desktop-minimal', 'nautilus', 'nautilus-data', 'nautilus-sendto')
OPTIONAL = FILES + (
    'llvm-22-dev', 'llvm-22', 'llvm-22-runtime', 'llvm-22-tools', 'clang-tools-22',
    'nodejs-doc', 'ubuntu-docs', 'gnome-user-docs', 'sysprof', 'obconf',
    'gnome-initial-setup', 'ubuntu-insights', 'gnome-software-plugin-flatpak',
    'gnome-software-plugin-deb', 'gnome-software', 'gnome-software-common',
)
SHARED = ('libflatpak0', 'libvte-2.91-gtk4-0')
CHINESE = (
    'ibus-libpinyin-common', 'ibus-table-cangjie-big', 'ibus-table-cangjie3',
    'ibus-table-cangjie5', 'libpinyin15', 'libpinyin-data',
)


def chinese_input(locales, sources):
    return any(s.lower().startswith(('zh_', 'zh-', 'zh.')) or s.lower() == 'zh'
               for s in locales) or any(
        (kind == 'ibus' and any(key in name.lower() for key in ('pinyin', 'cangjie', 'bopomofo')))
        or (kind == 'xkb' and name.split('+')[0] in ('cn', 'tw', 'hk'))
        for kind, name in sources)


def keep_input():
    # A non-Chinese desktop can still have an explicitly selected input method.
    from gi.repository import Gio
    locales = [os.getenv(key, '') for key in ('LANG', 'LC_ALL', 'LC_MESSAGES')]
    for path in (Path('/etc/locale.conf'), Path('/etc/default/locale')):
        if path.is_file():
            locales.extend(line.split('=', 1)[1].strip().strip('"\'')
                           for line in path.read_text().splitlines() if line.startswith('LANG='))
    sources = Gio.Settings.new('org.gnome.desktop.input-sources').get_value('sources').unpack()
    return chinese_input(locales, sources)


def unused_libraries(cache, depcache, leaving):
    # Keep manual installs and any remaining consumers. Ptyxis is removed
    # separately, only after the terminal migration has succeeded.
    for name in SHARED:
        if name not in cache:
            continue
        pkg = cache[name]
        if pkg.current_ver is None or not depcache.is_auto_installed(pkg):
            continue
        if not any(dep.dep_type in ('Depends', 'PreDepends', 'Recommends')
                   and dep.parent_pkg.current_ver == dep.parent_ver
                   and dep.parent_pkg.name not in leaving
                   for dep in pkg.rev_depends_list):
            yield name


def check_welcome(image, root=Path('/')):
    # The installer provisions its account later. A running desktop must
    # already have one before losing GNOME's account creation wizard.
    if not image:
        accounts = (root / 'etc/passwd').read_text().splitlines()
        if not any(len(fields) == 7 and 1000 <= int(fields[2]) <= 60000
                   and fields[6] not in ('/usr/sbin/nologin', '/bin/false')
                   for fields in (line.split(':') for line in accounts)):
            sys.exit('Create a local desktop account before removing GNOME Initial Setup.')
    unit = root / 'usr/lib/systemd/user/gnome-session.target.wants/a5os-welcome.service'
    script = root / 'usr/share/a5os/welcome/welcome.py'
    if not unit.is_file() or not script.is_file():
        sys.exit('A5OS Welcome must be installed and enabled before removing GNOME Initial Setup.')


def select(cache, keep, libraries=()):
    remove, exclude = [], []
    for name in OPTIONAL + (() if keep else CHINESE) + tuple(libraries):
        if name not in cache:
            continue
        pkg = cache[name]
        if pkg.current_state == apt_pkg.CURSTATE_NOT_INSTALLED:
            # A trailing minus suppresses even a recommendation without
            # globally disabling Recommends (drivers, desktop, accessibility).
            if pkg.version_list:
                exclude.append(name + '-')
        elif pkg.selected_state == apt_pkg.SELSTATE_HOLD:
            sys.exit(f'{name} is held. Review the hold before transforming this machine.')
        elif pkg.current_state in (apt_pkg.CURSTATE_INSTALLED, apt_pkg.CURSTATE_CONFIG_FILES):
            remove.append(name)
        else:
            sys.exit(f'{name} is only partially installed. Repair dpkg before continuing.')
    return remove, exclude


def purge(names, execute, preview_ptyxis=False):
    if not names:
        return
    if preview_ptyxis and not execute and 'libvte-2.91-gtk4-0' in names:
        # On stock Ubuntu, Ptyxis can be the sole terminal provider. Defer
        # checking its library until Ghostty has taken over and Ptyxis is gone.
        print('After switching terminals, remove libvte-2.91-gtk4-0 if unused.', flush=True)
        names = [name for name in names if name != 'libvte-2.91-gtk4-0']
        if not names:
            return
    print('A5OS package cleanup: ' + ', '.join(names), flush=True)
    # No resolver or autoremove. Reject broken reverse dependencies before
    # writing anything and let dpkg recheck under its own database lock.
    subprocess.run(['/usr/bin/dpkg', '--no-act', '--log=/dev/null', '--purge', *names], check=True)
    if execute:
        admin = [] if os.geteuid() == 0 else ['/usr/bin/sudo']
        subprocess.run([*admin, '/usr/bin/dpkg', '--purge', *names], check=True)


def preview_files(remove, install):
    # The installed GNOME portal and earlier session bases still depend on
    # Nautilus. Model their upgrades and the exact removals together, then
    # recheck against the real dpkg database after --no-remove installation.
    leaving = [name for name in remove if name in FILES]
    if not leaving:
        return remove
    print('After switching to Files and GTK dialogs, purge: ' + ', '.join(leaving), flush=True)
    plan = subprocess.check_output(
        ['/usr/bin/apt-get', '-s', '--no-install-recommends', 'install', *install,
         *(name + '-' for name in leaving)], text=True, env=dict(os.environ, LC_ALL='C'))
    extra = {line.split()[1] for line in plan.splitlines()
             if line.startswith(('Remv ', 'Purg '))} - set(leaving)
    if extra:
        sys.exit('Nautilus removal would also remove: ' + ', '.join(sorted(extra)))
    return [name for name in remove if name not in FILES]


def check_files():
    subprocess.run(['/usr/bin/python3', '-I', '/usr/share/a5os/check-harbor.py'], check=True)
    for name in ('a5os-session-base', 'a5os-desktop', 'ubuntu-session',
                 'xdg-desktop-portal-gnome', 'xdg-desktop-portal-gtk'):
        if subprocess.check_output(['/usr/bin/dpkg-query', '-W', '-f=${db:Status-Status}', name],
                                   text=True) != 'installed':
            sys.exit(f'{name} must be configured before removing Nautilus.')


def main(args):
    if len(args) == 2 and args[0] == 'image':
        # The installer runs this inside the mounted target before first login.
        keep = chinese_input([args[1]], [])
    elif args[:1] == ['plan'] or (len(args) == 1 and args[0] in ('apt', 'apply', 'verify')):
        keep = keep_input()
    else:
        sys.exit('Usage: cleanup.py apt | plan | apply | verify | image LOCALE')
    apt_pkg.init()
    cache = apt_pkg.Cache(None)
    plan_ptyxis = (args[0] == 'plan' and 'ptyxis' in cache
                   and cache['ptyxis'].current_ver is not None)
    leaving = OPTIONAL + (('ptyxis',) if plan_ptyxis else ())
    libraries = unused_libraries(cache, apt_pkg.DepCache(cache), leaving)
    remove, exclude = select(cache, keep or (
        'ibus-libpinyin' in cache and cache['ibus-libpinyin'].current_ver is not None), libraries)
    if args[0] == 'apt':
        for name in exclude:
            print(name)
    elif args[0] == 'verify':
        if remove:
            sys.exit('Packages outside A5OS defaults: ' + ', '.join(remove))
        print('A5OS package cleanup verified.')
    else:
        if args[0] == 'plan' and len(args) > 1:
            remove = preview_files(remove, args[1:])
        if args[0] == 'image' or (args[0] == 'apply' and any(name in FILES for name in remove)):
            check_files()
        if args[0] != 'plan' and 'gnome-initial-setup' in remove:
            check_welcome(args[0] == 'image')
        purge(remove, args[0] != 'plan', plan_ptyxis)


if __name__ == '__main__':
    try:
        main(sys.argv[1:])
    except (OSError, subprocess.CalledProcessError, apt_pkg.Error) as error:
        sys.exit(f'A5OS package cleanup failed: {error}')
