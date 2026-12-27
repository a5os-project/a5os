"""Activate real GTK windows on different workspaces in a private Wayland session."""
from pathlib import Path
import subprocess
import time

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import GLib, Gtk

from keys import Keys
from selector import type_ahead
from stock import until


def wait_for(predicate, message):
    # The test process itself owns the fixture windows. Dispatch Wayland
    # events before checking the actual focus reported by the GTK client.
    context = GLib.MainContext.default()
    end = time.monotonic() + 3
    while time.monotonic() < end:
        while context.pending():
            context.iteration(False)
        if predicate():
            return
        time.sleep(.005)
    raise AssertionError(message)


def make_window(app, title):
    window = Gtk.ApplicationWindow(application=app, title=title)
    window.set_default_size(360, 270)
    window.present()
    wait_for(window.is_active, f'{title} did not receive initial focus')
    return window


def switched(log, workspace):
    _, observed = until(log, 'workspace')
    assert observed == [workspace], (observed, workspace)
    time.sleep(.4)  # Let the workspace transition finish.


def move_to(keys, log, workspace):
    keys.send(keys.SUPER, True)
    keys.tap(ord(workspace))
    keys.send(keys.SUPER, False)
    switched(log, workspace)


def search(keys, log, text):
    keys.tap(keys.SUPER)
    until(log, 'lumen')
    type_ahead(keys, text)


def new_window(keys, log, text, marker, restart=None):
    if restart:
        # Force the shell's temporary entry to handle Shift+Enter before
        # the new GTK process has a Wayland surface.
        subprocess.run([restart, 'quit'], check=True)
        time.sleep(.2)
        keys.tap(keys.SUPER)
        keys.type(text)
    else:
        search(keys, log, text)
    keys.send(0xffe1, True)  # Shift_L
    keys.tap(keys.ENTER)
    keys.send(0xffe1, False)
    if restart:
        submitted = GLib.get_monotonic_time()
        focused, _ = until(log, 'lumen')
        assert submitted < focused, 'Shift+Enter missed the shell handoff'
    until(log, 'unfocused')
    wait_for(marker.exists, f'Shift+Enter did not invoke {marker.name}')
    marker.unlink()


def check_windows(keys, log, binary, app=None):
    keys.tap(keys.ESC)
    time.sleep(.5)
    if app is None:
        app = Gtk.Application(application_id='io.github.lumen.Paperclip')
        app.register(None)
    maple = make_window(app, 'Maple')
    move_to(keys, log, '4')
    birch = make_window(app, 'Birch — Chromium')
    move_to(keys, log, '5')
    wait_for(lambda: not birch.is_active(), 'Birch remained focused on workspace 5')

    # Even with two windows and a launch fixture, Super opens just the field.
    search(keys, log, '')
    _, bar = until(log, 'panel')
    assert int(bar[3]) < 100, bar
    keys.tap(keys.ENTER)
    keys.tap(ord(' '))
    keys.tap(0xff54)  # Down
    keys.tap(keys.ENTER)
    time.sleep(.15)
    events = log.read()
    assert not any(e in events for e in ('unfocused', 'workspace', 'panel ')), events
    keys.tap(0xff08)  # Backspace

    keys.tap(ord('@'))
    _, expanded = until(log, 'panel')
    assert expanded[:3] == bar[:3] and int(expanded[3]) > int(bar[3]), (bar, expanded)
    keys.tap(0xff08)
    _, cleared = until(log, 'panel')
    assert cleared == bar, (cleared, bar)
    keys.send(0xffe1, True)  # Shift_L
    keys.tap(keys.ENTER)
    keys.send(0xffe1, False)
    time.sleep(.15)
    assert not (Path.home() / 'new-window').exists(), 'Hidden window activated'

    keys.tap(ord('m'))
    until(log, 'panel')
    keys.tap(keys.ESC)
    _, cleared = until(log, 'panel')
    assert cleared == bar, (cleared, bar)
    keys.tap(keys.ESC)
    until(log, 'unfocused')
    print('Super opened only the search bar. Typing expanded it and clearing restored it.')

    search(keys, log, 'paperclip')
    keys.tap(keys.ENTER)
    switched(log, '4')
    wait_for(birch.is_active, 'App search did not activate its most recent window')
    print('App search returned to the most recent window on workspace 4')

    search(keys, log, '@1 paperclip')
    keys.tap(keys.ENTER)
    switched(log, '1')
    wait_for(maple.is_active, 'Workspace search selected the more recent sibling')
    search(keys, log, '@4')
    keys.tap(keys.ENTER)
    switched(log, '4')
    wait_for(birch.is_active, 'Workspace browse did not switch back to Birch')
    print('Workspace filter and browse switched between windows of the same app')

    birch.minimize()
    wait_for(lambda: not birch.is_active(), 'Birch did not minimize')
    search(keys, log, 'maple')
    keys.tap(keys.ENTER)
    switched(log, '1')
    wait_for(maple.is_active, 'Title search did not activate Maple')
    print('Title search switched to a different window of the same app')

    search(keys, log, '@smoke')
    keys.tap(keys.ENTER)
    time.sleep(.2)
    assert not (Path.home() / 'launched').exists(), '@ matched an unopened application'
    keys.tap(keys.ESC)
    type_ahead(keys, '@chromium')
    keys.tap(keys.ENTER)
    switched(log, '4')
    wait_for(birch.is_active, 'Window-only search did not activate Birch')
    print('Window-only search excluded app launches and restored minimized Birch')

    new_window(keys, log, 'paperclip', Path.home() / 'new-window')
    new_window(keys, log, 'smoke', Path.home() / 'launched')
    print('Shift+Enter used the new-window action and the ordinary app fallback')
    new_window(keys, log, 'paperclip', Path.home() / 'new-window', restart=binary)
    print('Shift+Enter during cold startup reached the new-window action')

    # Close the selected MRU window after the snapshot. Its sibling and the
    # desktop entry both remain valid, but neither should be activated.
    search(keys, log, 'paperclip')
    display = birch.get_display()
    birch.destroy()
    display.sync()  # Flush the Wayland destroy request before sending Enter.
    keys.tap(keys.ENTER)
    time.sleep(.4)
    events = log.read()
    assert 'unfocused' not in events and 'workspace' not in events, events
    for name in ('ordinary', 'new-window', 'launched'):
        assert not (Path.home() / name).exists(), f'Unexpected desktop launch: {name}'
    keys.tap(keys.ESC)
    keys.tap(keys.ESC)
    until(log, 'unfocused')
    maple.destroy()
    print('Closing the selected window kept Lumen open without launching anything')


if __name__ == '__main__':
    keyboard = Keys()
    try:
        with (Path.home() / 'shell.log').open() as stream:
            until(stream, 'ready')
            check_windows(keyboard, stream, Path.home() / '.local/bin/lumen')
    finally:
        keyboard.stop()
