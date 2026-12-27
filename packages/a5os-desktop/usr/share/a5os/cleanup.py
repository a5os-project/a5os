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
    'nodejs-doc', 'ubuntu-docs', 'gnome-user-docs',
    'gnome-initial-setup', 'ubuntu-insights',
)
# Ubuntu Desktop 26.10's application recommendations, including the packages
# that depend on the suite binaries. Keep hardware, accessibility and desktop
# services and the core utilities. FILES handles Nautilus separately.
APPS = (
    'gnome-text-editor', 'loupe', 'papers', 'papers-common', 'showtime', 'file-roller',
    'gnome-calendar', 'gnome-snapshot', 'deja-dup', 'shotwell', 'shotwell-common',
    'simple-scan', 'usb-creator-gtk', 'usb-creator-common', 'thunderbird',
    'transmission-gtk', 'transmission-common',
    'gnome-terminal', 'gnome-terminal-data',
    'remmina-plugin-rdp', 'remmina-plugin-secret', 'remmina-plugin-vnc',
    'remmina', 'remmina-common', 'rhythmbox-plugin-alternative-toolbar',
    'rhythmbox-plugins', 'rhythmbox', 'rhythmbox-data',
    'libreoffice', 'libreoffice-calc', 'libreoffice-impress', 'libreoffice-draw',
    'libreoffice-math', 'libreoffice-writer', 'libreoffice-gnome', 'libreoffice-gtk3',
    'libreoffice-base-core', 'python3-uno', 'libreoffice-core', 'libreoffice-common',
    'libreoffice-style-yaru', 'libreoffice-style-elementary', 'libreoffice-style-colibre',
    'libreoffice-uiconfig-calc', 'libreoffice-uiconfig-impress', 'libreoffice-uiconfig-draw',
    'libreoffice-uiconfig-math', 'libreoffice-uiconfig-writer', 'libreoffice-uiconfig-common',
    'sysprof', 'obconf', 'gnome-software-plugin-flatpak',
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


def stock_apps(cache, deps, image=False, upgrading=False):
    """Keep manual applications and the entire dependency chain they need."""
    candidates = set()
    for name in APPS:
        if name not in cache:
            continue
        pkg = cache[name]
        # Leave residual configuration from a previous uninstall alone.
        if image or pkg.current_state == apt_pkg.CURSTATE_NOT_INSTALLED:
            candidates.add(name)
        elif pkg.current_state != apt_pkg.CURSTATE_CONFIG_FILES and deps.is_auto_installed(pkg):
            candidates.add(name)
    # A retained plugin can require a suite, which in turn needs its data.
    # Work to a fixed point regardless of the ordering of APPS.
    while True:
        keep = set()
        for name in candidates:
            pkg = cache[name]
            if pkg.current_ver is None:
                continue
            for dep in pkg.rev_depends_list:
                parent = dep.parent_pkg
                if (dep.dep_type not in ('Depends', 'PreDepends') or parent.name in candidates
                        or parent.current_ver != dep.parent_ver):
                    continue
                # Older desktop packages require the editor until the upgrade.
                if upgrading and name == 'gnome-text-editor' and parent.name == 'a5os-desktop':
                    continue
                # apport-gtk accepts gnome-terminal | x-terminal-emulator.
                # A5OS provides the latter after the Ghostty switch.
                if (name == 'gnome-terminal' and parent.name == 'apport-gtk'
                        and (upgrading or ('a5os-desktop' in cache and cache['a5os-desktop'].current_ver))):
                    continue
                keep.add(name)
                break
        if not keep:
            return tuple(name for name in APPS if name in candidates)
        candidates -= keep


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


def select(cache, keep, libraries=(), apps=()):
    remove, exclude = [], []
    for name in OPTIONAL + apps + (() if keep else CHINESE) + tuple(libraries):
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
    deps = apt_pkg.DepCache(cache)
    apps = stock_apps(cache, deps, image=args[0] == 'image', upgrading=args[0] in ('apt', 'plan'))
    if args[0] == 'image' and 'ptyxis' in cache:
        apps += ('ptyxis',)
    plan_ptyxis = (args[0] == 'plan' and 'ptyxis' in cache
                   and cache['ptyxis'].current_ver is not None and deps.is_auto_installed(cache['ptyxis']))
    leaving = OPTIONAL + apps + (('ptyxis',) if plan_ptyxis else ())
    libraries = unused_libraries(cache, deps, leaving)
    remove, exclude = select(cache, keep or (
        'ibus-libpinyin' in cache and cache['ibus-libpinyin'].current_ver is not None), libraries, apps)
    if plan_ptyxis and cache['ptyxis'].selected_state == apt_pkg.SELSTATE_HOLD:
        sys.exit('Ptyxis is held. Review the hold before transforming this machine.')
    if args[0] == 'apt':
        for name in (*APPS, 'ptyxis'):
            if (name in cache and cache[name].version_list and name not in apps
                    and cache[name].current_state in (apt_pkg.CURSTATE_CONFIG_FILES, apt_pkg.CURSTATE_NOT_INSTALLED)):
                exclude.append(name + '-')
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
        if 'ptyxis' in remove and not (os.access('/usr/bin/ghostty', os.X_OK)
                                      and Path('/usr/share/applications/com.mitchellh.ghostty.desktop').is_file()):
            sys.exit('Install Ghostty and its launcher before removing Ptyxis from the image.')
        if args[0] != 'plan' and 'gnome-initial-setup' in remove:
            check_welcome(args[0] == 'image')
        if args[0] == 'plan' and 'gnome-text-editor' in remove and any(
                dep.parent_pkg.name == 'a5os-desktop' and dep.dep_type == 'Depends'
                and dep.parent_ver == dep.parent_pkg.current_ver
                for dep in cache['gnome-text-editor'].rev_depends_list):
            print('After upgrading a5os-desktop, remove gnome-text-editor.', flush=True)
            remove.remove('gnome-text-editor')
        if args[0] == 'plan' and 'gnome-terminal' in remove:
            pending = [name for name in ('gnome-terminal', 'gnome-terminal-data') if name in remove]
            print('After switching terminals, remove ' + ', '.join(pending) + '.', flush=True)
            remove = [name for name in remove if name not in pending]
        purge(remove, args[0] != 'plan', plan_ptyxis)


if __name__ == '__main__':
    try:
        main(sys.argv[1:])
    except (OSError, subprocess.CalledProcessError, apt_pkg.Error) as error:
        sys.exit(f'A5OS package cleanup failed: {error}')
