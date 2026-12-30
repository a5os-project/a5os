"""After sign-in on nouveau, keep the picture safe and explain the driver.

nouveau has no display compression, but still offers modes that only fit with
less color. A refresh rate saved while the NVIDIA driver ran can be one of
them. Choose a rate that fits, for this session only, so the saved setting
returns together with the driver.
"""
from pathlib import Path
import sys

from gi.repository import Gio, GLib

REASON = Path('/run/a5os-graphics/reason')
REASONS = {
    'missing': 'It was not built for this Linux version.',
    'secure-boot': 'Secure Boot needs your confirmation first.',
    'failed': 'It did not start.',
}
# DisplayPort 1.4 carries 25.92 Gbit/s on four lanes. Count 8 bits per color
# and a tenth more for the blank part of the signal.
LIMIT = 25.92e9
DISPLAY = ('org.gnome.Mutter.DisplayConfig', '/org/gnome/Mutter/DisplayConfig', 'org.gnome.Mutter.DisplayConfig')


def fits(width, height, rate):
    return width * height * rate * 1.1 * 24 <= LIMIT


def safer(modes):
    """Return a mode of the same size that fits, or None to change nothing."""
    current = next((mode for mode in modes if mode[6].get('is-current')), None)
    if not current or fits(*current[1:4]):
        return None
    same = [mode for mode in modes if mode[1:3] == current[1:3] and fits(*mode[1:4])
            and mode[6].get('refresh-rate-mode', 'fixed') == 'fixed']
    return max(same, key=lambda mode: mode[3], default=None)


def lower_refresh_rate(call):
    serial, monitors, layout, properties = call('GetCurrentState', None)
    current, changed = {}, []
    for (connector, *_), modes, _ in monitors:
        active = next((mode for mode in modes if mode[6].get('is-current')), None)
        if active:
            current[connector] = active[0]
        choice = safer(modes) if connector.startswith(('DP-', 'eDP-')) else None
        if choice:
            current[connector] = choice[0]
            changed.append(choice)
    if not changed:
        return None
    logical = [(x, y, scale, transform, primary, [(monitor[0], current[monitor[0]], {}) for monitor in shown])
               for x, y, scale, transform, primary, shown, _ in layout]
    extra = {}
    if properties.get('supports-changing-layout-mode'):
        extra['layout-mode'] = GLib.Variant('u', properties['layout-mode'])
    call('ApplyMonitorsConfig', GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})', (serial, 1, logical, extra)))
    return changed[0]


def message(reason, mode):
    """Return a title and text, or None when there is nothing to tell."""
    if reason not in REASONS and not mode:
        return None
    text = []
    if reason in REASONS:
        text.append(f'The NVIDIA driver is not in use. {REASONS[reason]}')
    if mode:
        text.append(f'The refresh rate is {round(mode[3])} Hz for now.')
    return 'Using the open graphics driver', ' '.join(text)


def main():
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)

    def call(method, arguments):
        return bus.call_sync(*DISPLAY, method, arguments, None, Gio.DBusCallFlags.NONE, 10000, None).unpack()

    try:
        mode = lower_refresh_rate(call)
    except GLib.Error as error:
        print(f'Could not check the refresh rate: {error.message}', file=sys.stderr)
        mode = None
    reason = REASON.read_text().strip() if REASON.is_file() else None
    note = message(reason, mode)
    if not note:
        return
    loop = GLib.MainLoop()
    name = 'org.freedesktop.Notifications'

    def answered(_bus, _sender, _path, _interface, signal, arguments):
        if signal == 'ActionInvoked' and arguments[1] in ('default', 'review'):
            Gio.Subprocess.new(['/usr/bin/a5os-settings', 'about'], Gio.SubprocessFlags.NONE)
        loop.quit()

    for signal in ('ActionInvoked', 'NotificationClosed'):
        bus.signal_subscribe(name, name, signal, '/org/freedesktop/Notifications', None,
                             Gio.DBusSignalFlags.NONE, answered)
    actions = ['default', 'Open Settings', 'review', 'Open Settings'] if reason else []
    bus.call_sync(name, '/org/freedesktop/Notifications', name, 'Notify', GLib.Variant('(susssasa{sv}i)', (
        'A5OS', 0, 'video-display-symbolic', *note, actions, {'urgency': GLib.Variant('y', 1)}, -1)),
        None, Gio.DBusCallFlags.NONE, 10000, None)
    if actions:
        loop.run()


if __name__ == '__main__':
    main()
