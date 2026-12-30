import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

// Leave Shell's recording indicators, volume scroll events and visibility
// bindings in place. Resolve a snapshot only while the user asks for it.
export class Privacy {
    constructor() {
        // A disappearing indicator moves its neighbors under the pointer.
        // Keep Shell from switching to their menus when capture stops.
        this._manager = new PopupMenu.PopupMenuManager();
        this._quick = Main.panel.statusArea.quickSettings;
        this._quick.connectObject('captured-event', (_, event) => {
            const type = event.type();
            const keyboard = type === Clutter.EventType.KEY_PRESS && event.get_key_symbol() === Clutter.KEY_Menu;
            if (!keyboard && type !== Clutter.EventType.TOUCH_BEGIN &&
                !(type === Clutter.EventType.BUTTON_PRESS && event.get_button() === Clutter.BUTTON_PRIMARY))
                return Clutter.EVENT_PROPAGATE;
            const x = keyboard ? 0 : event.get_coords()[0];
            const devices = [
                [this._quick._camera, 'Camera'],
                [this._quick._volumeInput, 'Microphone'],
            ].filter(([actor]) => actor?.mapped && actor.width > 0);
            const target = devices.find(([actor]) => {
                const [left] = actor.get_transformed_position();
                return keyboard || (x >= left && x < left + actor.get_transformed_size()[0]);
            });
            if (!target)
                return Clutter.EVENT_PROPAGATE;
            this._open(target[0], keyboard ? devices : [target]);
            return Clutter.EVENT_STOP;
        }, this);
    }

    _open(anchor, devices) {
        this._menu?.destroy();
        const menu = new PopupMenu.PopupMenu(anchor, .5, St.Side.TOP);
        this._menu = menu;
        menu.actor.add_style_class_name('panel-menu');
        Main.uiGroup.add_child(menu.actor);
        menu.actor.hide();
        this._manager.addMenu(menu);
        // With animations disabled, menu-closed can precede the menu
        // manager releasing its grab. Finish that dispatch before teardown.
        menu.connect('menu-closed', () => GLib.idle_add_once(GLib.PRIORITY_DEFAULT_IDLE, () => {
            if (this._menu === menu && !menu.isOpen)
                menu.destroy();
        }));
        menu.connect('destroy', () => {
            anchor.remove_action(menu._keyController);
            if (this._menu === menu)
                this._menu = null;
        });
        for (const [actor, device] of devices) {
            actor.connectObject('notify::visible', () => menu.close(), menu.actor);
            const heading = new PopupMenu.PopupMenuItem(device + ' in use', {reactive: false});
            heading.label.add_style_class_name('a5os-device-heading');
            menu.addMenuItem(heading);
            const row = new PopupMenu.PopupMenuItem('Checking applications…', {reactive: false});
            row.label.add_style_class_name('a5os-device-clients');
            menu.addMenuItem(row);
            this._load(menu, row, device);
        }
        menu.open();
    }

    async _load(menu, row, device) {
        let names;
        try {
            const child = Gio.Subprocess.new(['/usr/lib/a5os/tray', '--' + device.toLowerCase() + '-clients'],
                Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE);
            const output = await new Promise((resolve, reject) => {
                child.communicate_utf8_async(null, null, (source, result) => {
                    try {
                        resolve(source.communicate_utf8_finish(result)[1]);
                    } catch (error) {
                        reject(error);
                    }
                });
            });
            if (child.get_successful())
                names = JSON.parse(output);
        } catch {
            // Access through a portal or directly through a device may be anonymous.
        }
        if (this._menu === menu)
            row.label.text = names?.length ? names.join('\n') : 'Application unavailable';
    }

    destroy() {
        this._quick.disconnectObject(this);
        this._menu?.destroy();
    }
}
