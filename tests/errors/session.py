"""Exercise the native GNOME and Apport dialogs using only disposable fixtures."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import time
from unittest.mock import Mock, patch

import gi
gi.require_version('Atk', '1.0')
gi.require_version('Gtk', '3.0')
from gi.repository import Atk, Gio, GLib, Gtk
from keys import Keys

assert os.environ['DBUS_SYSTEM_BUS_ADDRESS'] == os.environ['DBUS_SESSION_BUS_ADDRESS']
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
assert Path(os.environ['APPORT_REPORT_DIR']) == Path.home().parent / 'crash'
adapter = runpy.run_path(sys.argv[1])
keys = Keys()


def call(method, args=None):
    return keys.bus.call_sync('org.gnome.Shell', '/org/a5os/ErrorsTest',
                              'org.a5os.ErrorsTest', method, args, None, 0, 3000, None).unpack()


def capture(label):
    call('Capture', GLib.Variant('(s)', (label,)))


def state():
    return json.loads(call('State')[0])


def pump():
    end = time.monotonic() + 0.4
    while time.monotonic() < end:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        time.sleep(0.01)


def check_close():
    assert adapter['enabled']()
    keys.tap(keys.ESC)
    GLib.set_prgname('Preview')
    window = Gtk.Window(title='Private document')
    window.set_default_size(710, 440)
    window.show_all()
    pump()
    for key, action in [(keys.ESC, 'wait'), (keys.ENTER, 'quit')]:
        call('Show')
        pump()
        current = state()
        assert current['children'] == 2 and 'error-dark' in current['classes'], current
        assert current['buttons'] == ['Force Quit', 'Wait'], current
        assert current['role'] and current['name'] and 'Private document' not in current['name'], current
        assert current['fits'], current
        if action == 'wait':
            capture('unresponsive')
        keys.tap(key)
        pump()
        assert state()['answers'] == [action], state()
        call('Hide')
        pump()

    call('Show')
    pump()
    interface = Gio.Settings.new('org.gnome.desktop.interface')
    interface.set_string('color-scheme', 'prefer-light')
    pump()
    assert 'error-light' in state()['classes'], state()
    capture('light')
    a11y = Gio.Settings.new('org.gnome.desktop.a11y.interface')
    a11y.set_boolean('high-contrast', True)
    pump()
    assert 'error-light' not in state()['classes'] and 'error-dark' not in state()['classes']
    capture('contrast')
    a11y.set_boolean('high-contrast', False)
    interface.set_string('color-scheme', 'prefer-dark')
    pump()
    for option in ['disable', 'enable']:
        subprocess.run(['gnome-extensions', option, 'system@a5os'], check=True)
        pump()
        assert adapter['enabled']() == (option == 'enable')
        assert state()['children'] == 1 and 'a5os-app-error' not in state()['classes'], state()
    call('Hide')
    window.destroy()
    pump()


def check_routing():
    main = adapter['main']
    with patch('os.execl') as stock, patch('os.access', return_value=True), \
         patch('subprocess.run') as run, patch.dict(main.__globals__) as env:
        env['prepare'] = prepare = Mock()
        run.return_value.returncode = 1
        main()
        assert run.call_count == 1 and not prepare.called
        stock.assert_called_once_with(adapter['NOTIFIER'], adapter['NOTIFIER'])
        stock.reset_mock()
        run.return_value.returncode = 0
        main()
        assert run.call_args.kwargs['stdout'] == subprocess.DEVNULL
        prepare.return_value.run_argv.assert_called_once()
        assert not stock.called
        prepare.side_effect = KeyError('unknown Apport version')
        main()
        stock.assert_called_once()


def check_crash(allowed):
    import apport.fileutils
    folder = Path(apport.fileutils.report_dir)
    assert folder == Path(os.environ['APPORT_REPORT_DIR'])
    entry = folder / 'Preview.desktop'
    entry.write_text('[Desktop Entry]\nName=Preview\nIcon=document-open-symbolic\n')
    report = folder / 'fixture.crash'
    report.write_text(f'ProblemType: Crash\nPackage: preview 1\nDesktopFile: {entry}\n'
                      'DistroRelease: Ubuntu 26.10\nExecutablePath: /private/test\n'
                      'ProcEnviron: PRIVATE_TEST=value\n')
    app = adapter['prepare']()
    dialog = app.w('dialog_crash_new')
    seen = []

    def inspect():
        try:
            assert dialog.get_visible() and dialog.get_title() == 'Crash report'
            assert dialog.get_accessible().get_role() == Atk.Role.DIALOG
            assert 'Preview' in app.w('title_label').get_text()
            assert not app.w('details_scrolledwindow').get_visible()
            assert app.w('dont_send_button').get_visible() == allowed
            assert dialog.get_focus() == app.w('dont_send_button' if allowed else 'continue_button')
            assert not app.w('remember_send_report_choice').get_active()
            area = dialog.get_display().get_monitor(0).get_workarea()
            x, y, w, h = json.loads(call('Bounds')[0])
            assert x >= 0 and x + w <= area.width and y >= 0 and y + h <= area.height, (x, y, w, h)
            if allowed:
                capture('crash')
            seen.append(True)
        finally:
            app.w('dont_send_button' if allowed else 'continue_button').clicked()
        return GLib.SOURCE_REMOVE

    GLib.timeout_add(450, inspect)
    with patch.object(apport.fileutils, 'allowed_to_report', return_value=allowed), \
         patch.object(app, 'collect_info') as collect, patch.object(app, 'file_report') as send:
        assert app.run_argv()
        assert not app.run_argv()
        assert seen == [True] and not collect.called and not send.called
        assert not list(folder.glob('*.upload'))


try:
    check_close()
    check_routing()
    check_crash(True)
    check_crash(False)
    print('Errors PASS', Path(os.environ['ERROR_SHOTS']).name, 'GNOME responses, restoration, Apport dismissal')
finally:
    keys.stop()
