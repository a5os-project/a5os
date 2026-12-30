import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';

const KEY = 'disable-user-extensions';
const MARK = GLib.build_filenamev([GLib.get_user_state_dir(), 'a5os', 'extensions-off']);

function enableKeyboard(banner) {
    const box = banner._buttonBox;
    for (const button of box.get_children())
        button.can_focus = true;

    // Shell groups these buttons, but doesn't move focus within the banner.
    const keys = new Clutter.KeyController();
    keys.connect('key-press', controller => {
        const [, key] = controller.get_key();
        const [, pressed, latched] = controller.get_state();
        const mods = Clutter.ModifierType;
        if ((key !== Clutter.KEY_Tab && key !== Clutter.KEY_ISO_Left_Tab) ||
            ((pressed | latched) & (mods.CONTROL_MASK | mods.MOD1_MASK | mods.SUPER_MASK)))
            return Clutter.EVENT_PROPAGATE;
        const back = key === Clutter.KEY_ISO_Left_Tab || (pressed | latched) & mods.SHIFT_MASK;
        const direction = back ? St.DirectionType.TAB_BACKWARD : St.DirectionType.TAB_FORWARD;
        return box.navigate_focus(global.stage.key_focus, direction, true);
    });
    banner.add_action_full('a5os-recovery-keys', Clutter.EventPhase.CAPTURE, keys);
}

// GNOME turns all added extensions off when the desktop crashes right after
// signing in, and never says so. Its unit leaves a file. Offer them again until
// the person decides. A5OS and Lumen belong to the session and stay on.
export class Restore {
    enable() {
        this._cancellable = new Gio.Cancellable();
        const mark = Gio.File.new_for_path(MARK);
        mark.query_info_async('standard::type', Gio.FileQueryInfoFlags.NONE, GLib.PRIORITY_DEFAULT,
            this._cancellable, (_file, result) => {
                try {
                    mark.query_info_finish(result);
                } catch {
                    return;  // No crash, or turned off meanwhile
                }
                this._offer(mark);
            });
    }

    _offer(mark) {
        const decided = () => mark.delete_async(GLib.PRIORITY_DEFAULT, null, (_file, result) => {
            try {
                mark.delete_finish(result);
            } catch {
                // Already gone
            }
        });
        if (!global.settings.get_boolean(KEY)) {
            decided();
            return;
        }
        const notification = new MessageTray.Notification({
            source: MessageTray.getSystemSource(),
            title: 'Added extensions are off',
            body: 'The desktop stopped unexpectedly after you signed in. GNOME turned off the extensions you added.',
            iconName: 'dialog-warning-symbolic',
            urgency: MessageTray.Urgency.CRITICAL,
        });
        notification.addAction('Turn On Again', () => {
            // Shell dismisses the notification when this action returns.
            // Don't also dismiss it from the synchronous settings change.
            global.settings.disconnectObject(this);
            if (global.settings.set_boolean(KEY, false))
                decided();
        });
        notification.addAction('Keep Off', decided);
        // GNOME 51 creates banner buttons without keyboard focus. Let Shell's
        // Super+N reach this prompt even when it was queued behind another one.
        const banners = Main.messageTray._bannerBin;
        banners.connectObject('child-added', (_, banner) => {
            if (banner.notification !== notification)
                return;
            enableKeyboard(banner);
        }, this);
        notification.connectObject('destroy', () => {
            banners.disconnectObject(this);
            this._notification = null;
        }, this);
        global.settings.connectObject(`changed::${KEY}`, () => {
            if (global.settings.get_boolean(KEY))
                return;
            decided();
            this._notification?.destroy();
        }, this);
        this._notification = notification;
        notification.source.addNotification(notification);
    }

    disable() {
        this._cancellable.cancel();
        global.settings.disconnectObject(this);
        this._notification?.destroy();
    }
}
