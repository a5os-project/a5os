"""Exercise APT selection without reading personal settings or modifying packages."""
from pathlib import Path
import runpy
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from types import SimpleNamespace
from unittest.mock import patch

import apt_pkg

helper = runpy.run_path(sys.argv.pop(1))
select, purge = helper['select'], helper['purge']
chinese_input = helper['chinese_input']
unused_libraries = helper['unused_libraries']
check_welcome = helper['check_welcome']
stock_apps = helper['stock_apps']
optional, chinese = helper['OPTIONAL'], helper['CHINESE']


def package(state=apt_pkg.CURSTATE_INSTALLED, held=False):
    return SimpleNamespace(current_state=state, version_list=[1], rev_depends_list=[],
                           current_ver=1 if state == apt_pkg.CURSTATE_INSTALLED else None,
                           selected_state=apt_pkg.SELSTATE_HOLD if held else apt_pkg.SELSTATE_INSTALL)


class Cleanup(unittest.TestCase):
    def test_exact_packages_and_repeated_runs(self):
        names = optional + chinese
        cache = {p: package() for p in names + ('clang', 'clangd', 'ibus', 'flatpak', 'libinsights1')}
        self.assertEqual(select(cache, False), (list(names), []))
        self.assertEqual(select(cache, True), (list(optional), []))
        absent = {p: package(apt_pkg.CURSTATE_NOT_INSTALLED) for p in names}
        self.assertEqual(select(absent, False), ([], [p + '-' for p in names]))
        self.assertEqual(select(absent, True), ([], [p + '-' for p in optional]))
        self.assertEqual(select({}, False), ([], []))

    def test_files_transition(self):
        preview = helper['preview_files']
        packages = ['ubuntu-desktop', 'ubuntu-desktop-minimal', 'nautilus', 'nautilus-data',
                    'nautilus-sendto']
        self.assertEqual(select({name: package() for name in packages}, True)[0], packages)
        for name in packages:
            with self.assertRaisesRegex(SystemExit, 'held'):
                select({name: package(held=True)}, True)
        with patch('subprocess.check_output') as resolver:
            resolver.return_value = 'Remv nautilus [1:51]\nRemv ubuntu-desktop [1.577]\n'
            self.assertEqual(preview([*packages, 'sysprof'], ['portal.deb']), ['sysprof'])
            cmd = resolver.call_args.args[0]
            self.assertIn('-s', cmd)
            self.assertIn('portal.deb', cmd)
            self.assertIn('nautilus-', cmd)
            resolver.return_value += 'Remv ubuntu-session [51]\n'
            with self.assertRaisesRegex(SystemExit, 'ubuntu-session'):
                preview(packages, ['portal.deb'])

    def test_second_cleanup_keeps_development_and_agent_tools(self):
        targets = ('llvm-22', 'llvm-22-runtime', 'llvm-22-tools', 'clang-tools-22',
                   'nodejs-doc', 'ubuntu-docs', 'gnome-user-docs', 'sysprof', 'obconf',
                   'gnome-initial-setup')
        keep = ('clang', 'clangd', 'libllvm22', 'llvm-22-linker-tools', 'nodejs',
                'openbox', 'imagemagick', 'gnome-shell', 'a5os-desktop')
        cache = {p: package() for p in targets + keep}
        deps = SimpleNamespace(is_auto_installed=lambda p: True)
        self.assertCountEqual(select(cache, True, apps=stock_apps(cache, deps))[0], targets)

    def test_application_defaults(self):
        apps = ('loupe', 'papers', 'gnome-text-editor', 'libreoffice-calc',
                'transmission-gtk', 'file-roller', 'showtime')
        utilities = ('gnome-calculator', 'gnome-disk-utility', 'ghostty', 'flow-torrent',
                     'gnome-control-center', 'orca', 'gnome-clocks')
        cache = {p: package() for p in apps + utilities}
        deps = SimpleNamespace(is_auto_installed=lambda p: True)
        self.assertCountEqual(stock_apps(cache, deps), apps)
        deps.is_auto_installed = lambda p: False
        self.assertEqual(stock_apps(cache, deps), ())
        self.assertCountEqual(stock_apps(cache, deps, image=True), apps)
        cache = {p: package(apt_pkg.CURSTATE_NOT_INSTALLED) for p in apps + utilities}
        remove, exclude = select(cache, True, apps=stock_apps(cache, deps))
        self.assertEqual(remove, [])
        self.assertCountEqual(exclude, [p+'-' for p in apps])

    def test_retained_configuration_and_held_apps(self):
        cache = {'papers': package(apt_pkg.CURSTATE_CONFIG_FILES), 'loupe': package(held=True)}
        deps = SimpleNamespace(is_auto_installed=lambda p: True)
        self.assertEqual(stock_apps(cache, deps), ('loupe',))
        with self.assertRaisesRegex(SystemExit, 'loupe is held'):
            select(cache, False, apps=stock_apps(cache, deps))

    def test_terminal_provider_before_and_after_upgrade(self):
        terminal = package()
        terminal.rev_depends_list.append(SimpleNamespace(
            parent_pkg=SimpleNamespace(name='apport-gtk', current_ver=1),
            parent_ver=1, dep_type='Depends'))
        cache = {'gnome-terminal': terminal}
        deps = SimpleNamespace(is_auto_installed=lambda p: True)
        self.assertEqual(stock_apps(cache, deps), ())
        self.assertEqual(stock_apps(cache, deps, upgrading=True), ('gnome-terminal',))
        cache['a5os-desktop'] = package()
        self.assertEqual(stock_apps(cache, deps), ('gnome-terminal',))
        deps.is_auto_installed = lambda p: False
        self.assertEqual(stock_apps(cache, deps), ())

    def test_keep_manual_suite_dependencies(self):
        names = ('libreoffice-writer', 'libreoffice-core', 'libreoffice-common', 'loupe')
        cache = {name: package() for name in names}
        for name, pkg in cache.items():
            pkg.name = name
        deps = SimpleNamespace(is_auto_installed=lambda p: p.name != 'libreoffice-writer')
        for parent, child in zip(names[:2], names[1:]):
            cache[child].rev_depends_list.append(SimpleNamespace(
                parent_pkg=cache[parent], parent_ver=1, dep_type='Depends'))
        self.assertEqual(stock_apps(cache, deps), ('loupe',))
        cache['loupe'].rev_depends_list.append(SimpleNamespace(
            parent_pkg=SimpleNamespace(name='my-app', current_ver=1),
            parent_ver=1, dep_type='PreDepends'))
        self.assertEqual(stock_apps(cache, deps), ())

    def test_old_desktop_dependency(self):
        editor = package()
        editor.rev_depends_list.append(SimpleNamespace(
            parent_pkg=SimpleNamespace(name='a5os-desktop', current_ver=1),
            parent_ver=1, dep_type='Depends'))
        cache = {'gnome-text-editor': editor}
        deps = SimpleNamespace(is_auto_installed=lambda p: True)
        self.assertEqual(stock_apps(cache, deps), ())
        self.assertEqual(stock_apps(cache, deps, upgrading=True), ('gnome-text-editor',))

    def test_keep_manual_and_in_use_libraries(self):
        name = 'libvte-2.91-gtk4-0'
        cache = {name: package()}
        pkg = cache[name]
        pkg.current_ver = 1
        deps = SimpleNamespace(is_auto_installed=lambda p: False)
        pkg.rev_depends_list = []
        self.assertEqual(list(unused_libraries(cache, deps, ())), [])
        deps.is_auto_installed = lambda p: True
        self.assertEqual(list(unused_libraries(cache, deps, ())), [name])
        terminal = SimpleNamespace(name='ptyxis', current_ver=1)
        pkg.rev_depends_list.append(SimpleNamespace(dep_type='Depends', parent_pkg=terminal,
                                                    parent_ver=1))
        self.assertEqual(list(unused_libraries(cache, deps, ())), [])
        self.assertEqual(list(unused_libraries(cache, deps, ('ptyxis',))), [name])
        terminal.name = 'another-terminal'
        self.assertEqual(list(unused_libraries(cache, deps, ('ptyxis',))), [])
        terminal.current_ver = None
        self.assertEqual(list(unused_libraries(cache, deps, ())), [name])

    def test_ptyxis_only_in_dry_run(self):
        with patch('subprocess.run') as run:
            purge(['libvte-2.91-gtk4-0'], False, preview_ptyxis=True)
            run.assert_not_called()
            purge(['sysprof', 'libvte-2.91-gtk4-0'], False, preview_ptyxis=True)
            self.assertNotIn('ptyxis', run.call_args.args[0])
            self.assertNotIn('libvte-2.91-gtk4-0', run.call_args.args[0])
            self.assertIn('sysprof', run.call_args.args[0])
            self.assertIn('--no-act', run.call_args.args[0])
            run.reset_mock()
            purge(['libvte-2.91-gtk4-0'], True)
            self.assertEqual(run.call_count, 2)
            for call in run.call_args_list:
                self.assertNotIn('ptyxis', call.args[0])

    def test_welcome_before_initial_setup_removal(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / 'etc').mkdir()
            passwd = root / 'etc/passwd'
            passwd.write_text('root:x:0:0::/root:/bin/bash\n')
            with self.assertRaisesRegex(SystemExit, 'Welcome'):
                check_welcome(True, root)
            for path in ('usr/share/a5os/welcome/welcome.py',
                         'usr/lib/systemd/user/gnome-session.target.wants/a5os-welcome.service'):
                file = root / path
                file.parent.mkdir(parents=True)
                file.touch()
            check_welcome(True, root)
            with self.assertRaisesRegex(SystemExit, 'desktop account'):
                check_welcome(False, root)
            passwd.write_text('tester:x:1000:1000::/home/tester:/bin/bash\n')
            check_welcome(False, root)

    def test_selected_languages(self):
        self.assertFalse(chinese_input(['en_US.UTF-8', 'da_DK'], [('xkb', 'dk')]))
        self.assertTrue(chinese_input(['zh_TW.UTF-8'], []))
        for source in [('ibus', 'libpinyin'), ('ibus', 'table:cangjie5'), ('xkb', 'cn')]:
            self.assertTrue(chinese_input(['da_DK'], [source]))

    def test_blocks_held_or_partial_packages(self):
        for pkg in (package(held=True), package(apt_pkg.CURSTATE_UNPACKED)):
            with self.assertRaises(SystemExit):
                select({'ubuntu-insights': pkg}, False)

    def test_plan_and_dependency_failure_never_purge(self):
        with patch('subprocess.run') as run:
            purge([], True)
            run.assert_not_called()
            purge(['ubuntu-insights'], False)
            run.assert_called_once_with(['/usr/bin/dpkg', '--no-act', '--log=/dev/null',
                                         '--purge', 'ubuntu-insights'], check=True)
            run.reset_mock()
            run.side_effect = subprocess.CalledProcessError(1, 'dpkg')
            with self.assertRaises(subprocess.CalledProcessError):
                purge(['ubuntu-insights'], True)
            self.assertEqual(run.call_count, 1)
            self.assertIn('--no-act', run.call_args.args[0])


if __name__ == '__main__':
    unittest.main()
