"""Regression cases for independent workspaces, modal focus and display changes."""
import subprocess

from gi.repository import Gio, GLib


def run(f):
    settings = Gio.Settings.new('org.a5os.tiling')
    rect, state, settle, chord = f.rect, f.state, f.settle, f.chord
    left, right = 0xff51, 0xff53

    def change(key, value):
        kind = settings.get_value(key).get_type_string()
        assert settings.set_value(key, GLib.Variant(kind, value))
        Gio.Settings.sync()
        settle(.32)

    def transfer(direction):
        f.keys.send(0xffe3, True)
        chord(direction, True)
        f.keys.send(0xffe3, False)
        settle()

    def workspace(title, number):
        f.call('Workspace', GLib.Variant('(si)', (title, number - 1)))
        settle(.4)

    def lock_cycle():
        f.call('LockMode', GLib.Variant('(b)', (True,)))
        settle(.5)
        assert not state()['borders'] and not state()['dividers'], state()
        f.call('LockMode', GLib.Variant('(b)', (False,)))
        settle(.5)

    def close(*clients):
        for client in clients:
            client.close()
            settle(.15)
        settle()

    a, b, c, d = 'Alpha', 'Bravo', 'Charlie', 'Delta'
    first = f.window(a, 'A floating client')
    initial = rect(a)
    f.keys.send(f.keys.SUPER, True)
    f.keys.send(0xffe1, True)
    f.keys.send(right, True)
    settle(1.55)
    f.keys.send(right, False)
    f.keys.send(0xffe1, False)
    f.keys.send(f.keys.SUPER, False)
    settle()
    assert rect(a)[0] - initial[0] > 64, state()
    assert rect(a)[0] + rect(a)[2] == 1440, state()
    # Separate blocked commands must not evict the original move either.
    for _ in range(14):
        chord(right, True)
    chord('u')
    assert rect(a) == initial, state()
    print('Tiling undid an entire held move after repeated commands at the edge.')
    second = f.window(b, 'Keep a custom split')
    chord('j')
    halves = rect(a), rect(b)
    chord('=')
    saved = rect(a), rect(b)
    chord('s', True)
    lock_cycle()
    assert state()['windows'][b]['minimized'] and rect(a) == saved[0], state()
    chord('s', True)
    assert (rect(a), rect(b)) == saved, state()
    # Disabling an earlier extension makes Shell re-enable the later ones.
    shell = Gio.Settings.new('org.gnome.shell')
    shell.set_strv('disabled-extensions', ['start@local'])
    Gio.Settings.sync()
    settle(.5)
    assert (rect(a), rect(b)) == saved, state()
    f.check_border(b)
    shell.reset('disabled-extensions')
    Gio.Settings.sync()
    settle(.4)
    chord('u')
    assert (rect(a), rect(b)) == halves, state()
    chord('z')
    dialog = f.Gtk.Window(title='Save', transient_for=second, modal=True)
    dialog.present()
    settle(.4)
    assert second.is_maximized(), state()
    dialog.close()
    settle()
    chord('z')
    assert rect(b) == halves[1], state()
    print('Tiling kept the scratchpad, split and undo through lock mode and extension changes, and zoom through a dialog.')
    change('auto-workspaces', [1, 2])
    workspace(b, 2)
    assert rect(a)[2] == 1416, state()
    chord(0xff56)
    assert rect(b)[2] == 1416, state()
    third = f.window(c, 'Another workspace')
    assert rect(b)[2] == rect(c)[2] == 702, state()
    workspace(b, 1)
    assert rect(c)[2] == 1416, state()
    change('auto-workspaces', [1])
    fourth = f.window(d, 'Move me into an automatic workspace')
    assert rect(d)[2] == 580, state()
    workspace(d, 1)
    chord(0xff55)
    assert rect(a)[2] == rect(b)[2] == rect(d)[2] == 702, state()
    assert sorted(rect(w)[3] for w in (a, b, d))[-2] < max(rect(w)[3] for w in (a, b, d)), state()
    close(fourth, third)
    print('Tiling reflowed the source and inserted floating and tiled arrivals on another workspace.')

    change('layout', 'master')
    second.present()
    settle()
    chord(left, True)
    assert rect(b)[0] < rect(a)[0], state()
    third = f.window(c, 'New stack member')
    assert rect(b)[2] > rect(a)[2] == rect(c)[2], state()
    change('layout', 'split')
    for client in (first, second, third):
        client.set_size_request(500, 220)
    settle()
    chord('l', True)
    assert max(rect(w)[2] for w in (a, b, c)) > 800, state()
    for client in (first, second, third):
        client.set_size_request(-1, -1)
    settle()
    print('Tiling kept the swapped master and skipped a layout below the client minimum size.')

    change('layout', 'monocle')
    for client in (first, second, third):
        client.present()
        settle()
        transfer(right)
    assert all(rect(w) == (1452, 12, 1256, 776) for w in (a, b, c)), state()
    change('layout', 'scrolling')
    assert sum(state()['windows'][w]['minimized'] for w in (a, b, c)) == 1, state()
    lock_cycle()
    assert sum(state()['windows'][w]['minimized'] for w in (a, b, c)) == 1, state()
    primary = ['gdctl', 'set', '-L', '-M', 'Meta-0', '--primary']
    secondary = ['-L', '-M', 'Meta-1', '--right-of', 'Meta-0']
    subprocess.run(primary, check=True)
    settle(.6)
    subprocess.run(primary + secondary, check=True)
    settle(.7)
    visible = [w for w in (a, b, c) if not state()['windows'][w]['minimized']]
    assert sorted(rect(w)[0] for w in visible) == [1452, 2086], state()
    assert all(rect(w)[2] == 622 for w in visible), state()
    print('Tiling transferred monocle windows and restored scrolling columns after a display reconnected.')
    change('layout', 'split')
    close(first, second, third)
    first = f.window(a, 'Left tile')
    second = f.window(b, 'Right tile')
    f.drag(b, 2718, 400)
    f.drop()
    assert state()['windows'][b]['monitor'] == 1 and rect(a)[2] == 1416, state()
    close(first, second)
    print('Tiling reclaimed a vacated automatic tile after a cross-display snap.')

    f.point(620, 420)
    change('layout', 'scrolling')
    names = [a, b, c, d, 'Echo']
    clients = [f.window(name, 'A scrolling column') for name in names]

    def visible_columns():
        windows = state()['windows']
        return [name for name in names if name in windows and not windows[name]['minimized']]

    assert visible_columns() == [d, 'Echo'], state()
    close(clients.pop())
    assert visible_columns() == [c, d], state()
    close(*reversed(clients))
    change('layout', 'split')
    change('auto-workspaces', [])
    print('Tiling kept adjacent columns visible when the last scrolling window closed.')
