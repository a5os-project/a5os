import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class LockScreen extends Extension {
    enable() {
        const clock = Main.screenShield?._dialog?._clock;
        if (!(clock instanceof St.BoxLayout) ||
            !clock.has_style_class_name('unlock-dialog-clock'))
            return;

        // Stay inside the native clock page so Shell handles the transition,
        // primary display, notifications and prompt without an overlay.
        this._wordmark = new St.Widget({
            style_class: 'a5os-lock-wordmark',
            accessible_role: Atk.Role.STATIC,
            accessible_name: 'A5OS',
            x_align: Clutter.ActorAlign.CENTER,
        });
        const art = this.dir.resolve_relative_path('../../../backgrounds/a5os/wordmarks');
        const prefs = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
        const updateMark = () => {
            const file = art.get_child(`${prefs.get_string('accent-color')}.svg`);
            this._wordmark.set_style(`background-image: url("${file.get_uri()}");`);
        };
        prefs.connectObject('changed::accent-color', updateMark, this._wordmark);
        updateMark();
        clock.insert_child_at_index(this._wordmark, 0);
        clock.add_style_class_name('a5os-lock-clock');

        const syncSize = () => {
            const monitor = Main.layoutManager.primaryMonitor;
            if (monitor && (monitor.width <= 720 || monitor.height <= 720))
                clock.add_style_class_name('a5os-lock-compact');
            else
                clock.remove_style_class_name('a5os-lock-compact');
        };
        Main.layoutManager.connectObject('monitors-changed', syncSize, this._wordmark);
        syncSize();

        const settings = St.Settings.get();
        const syncContrast = () => {
            if (settings.high_contrast)
                this._wordmark.add_style_class_name('a5os-lock-contrast');
            else
                this._wordmark.remove_style_class_name('a5os-lock-contrast');
        };
        settings.connectObject('notify::high-contrast', syncContrast, this._wordmark);
        syncContrast();

        this._wordmark.connect('destroy', () => {
            this._wordmark = null;
        });
    }

    disable() {
        const clock = this._wordmark?.get_parent();
        clock?.remove_style_class_name('a5os-lock-compact');
        clock?.remove_style_class_name('a5os-lock-clock');
        this._wordmark?.destroy();
    }
}
