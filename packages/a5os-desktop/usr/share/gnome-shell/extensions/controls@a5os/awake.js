import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {InhibitFlags} from 'resource:///org/gnome/shell/misc/gnomeSession.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {QuickToggle} from 'resource:///org/gnome/shell/ui/quickSettings.js';

const MANAGER = 'org.gnome.SessionManager';

// A separate bus connection owns just this inhibitor. Closing it releases
// the request even if the menu disappears before Inhibit returns a cookie.
export function keepAwake() {
    const button = new QuickToggle({
        title: 'Keep Awake', accessible_name: 'Keep Awake', icon_name: 'weather-clear-symbolic',
    });
    let request = null;
    let connection = null;

    function stop() {
        request?.cancel();
        request = null;
        connection?.close(null, null);
        connection = null;
    }

    function start() {
        const pending = new Gio.Cancellable();
        request = pending;
        button.subtitle = 'Starting…';
        Gio.DBusConnection.new_for_address(GLib.getenv('DBUS_SESSION_BUS_ADDRESS'),
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
            Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, null, pending,
            (_, result) => inhibit(result, pending));
    }

    async function inhibit(result, pending) {
        try {
            const bus = Gio.DBusConnection.new_for_address_finish(result);
            if (pending.is_cancelled()) {
                bus.close(null, null);
                return;
            }
            connection = bus;
            // Inhibit automatic idle actions only. Manual lock and suspend still work.
            await bus.call(MANAGER, '/org/gnome/SessionManager', MANAGER, 'Inhibit',
                new GLib.Variant('(susu)', ['A5OS Control Center', 0, 'Keep Awake', InhibitFlags.IDLE]),
                new GLib.VariantType('(u)'), Gio.DBusCallFlags.NO_AUTO_START, 5000, pending);
            if (!pending.is_cancelled()) {
                button.checked = true;
                button.subtitle = null;
            }
        } catch (error) {
            if (!pending.is_cancelled()) {
                stop();
                button.subtitle = null;
                Main.notifyError('Could not keep the screen awake', error.message);
            }
        }
    }

    button.connect('clicked', () => {
        if (request) {
            stop();
            button.checked = false;
            button.subtitle = null;
        } else {
            start();
        }
    });
    button.connect('destroy', stop);
    return button;
}
