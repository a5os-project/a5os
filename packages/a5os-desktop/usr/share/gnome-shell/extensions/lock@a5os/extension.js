import Clutter from 'gi://Clutter';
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
            x_align: Clutter.ActorAlign.CENTER,
        });
        this._wordmark.connect('destroy', () => {
            this._wordmark = null;
        });
        clock.insert_child_at_index(this._wordmark, 0);
        clock.add_style_class_name('a5os-lock-clock');
    }

    disable() {
        this._wordmark?.get_parent()?.remove_style_class_name('a5os-lock-clock');
        this._wordmark?.destroy();
    }
}
