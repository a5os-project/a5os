import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

export default class CalendarExtension extends Extension {
    enable() {
        // Keep Shell's calendar, media players and MessageView intact. In
        // particular, Shell owns acknowledgement, privacy and banner policy.
        const dateMenu = Main.panel.statusArea.dateMenu;
        const list = dateMenu._messageList;
        const controls = list._clearButton.get_parent();
        const column = list._scrollView.get_parent();
        this._header = new St.BoxLayout({style_class: 'a5os-history-header'});
        this._header.add_child(new St.Label({
            text: _('Notifications'),
            y_align: Clutter.ActorAlign.CENTER,
        }));
        const count = new St.Label({
            style_class: 'a5os-history-count',
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._header.add_child(count);
        column.insert_child_at_index(this._header, 0);

        const update = () => {
            const total = Main.messageTray.getSources().reduce((n, s) => n + s.count, 0);
            count.text = String(total);
            count.visible = total > 0;
        };
        const watch = source => source.connectObject(
            'notification-added', update, 'notification-removed', update, count);
        Main.messageTray.getSources().forEach(watch);
        Main.messageTray.connectObject(
            'source-added', (_, source) => {
                watch(source);
                update();
            },
            'source-removed', (_, source) => {
                source.disconnectObject(count);
                update();
            }, count);
        update();

        this._quiet = new PopupMenu.PopupSwitchMenuItem(_('Do Not Disturb'), false);
        this._quiet.add_style_class_name('a5os-quiet');
        this._quiet.insert_child_at_index(new St.Icon({
            icon_name: 'weather-clear-night-symbolic',
            icon_size: 16,
            y_align: Clutter.ActorAlign.CENTER,
        }), 0);
        controls.insert_child_at_index(this._quiet, 0);
        this._clearAlign = list._clearButton.x_align;
        list._clearButton.x_align = Clutter.ActorAlign.END;
        this._settings = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
        this._settings.bind('show-banners', this._quiet, 'state',
            Gio.SettingsBindFlags.INVERT_BOOLEAN);
        this._settings.bind_writable('show-banners', this._quiet, 'reactive', false);

        const settings = St.Settings.get();
        const syncTheme = () => {
            this._style(!settings.high_contrast, Main.getStyleVariant() === 'light');
        };
        settings.connectObject(
            'notify::high-contrast', syncTheme,
            'notify::color-scheme', syncTheme,
            'notify::shell-color-scheme', syncTheme, this._header);
        syncTheme();
    }

    _style(enabled, light) {
        const menu = Main.panel.statusArea.dateMenu.menu.box;
        for (const [actor, name] of [[menu, 'a5os-calendar'], [Main.messageTray, 'a5os-banners']]) {
            if (enabled)
                actor.add_style_class_name(name);
            else
                actor.remove_style_class_name(name);
            if (enabled && light)
                actor.add_style_class_name('a5os-calendar-light');
            else
                actor.remove_style_class_name('a5os-calendar-light');
        }
    }

    disable() {
        this._style(false, false);
        this._header.destroy();
        Gio.Settings.unbind(this._quiet, 'state');
        Gio.Settings.unbind(this._quiet, 'reactive');
        this._quiet.destroy();
        Main.panel.statusArea.dateMenu._messageList._clearButton.x_align = this._clearAlign;
        this._header = this._quiet = this._settings = null;
    }
}
