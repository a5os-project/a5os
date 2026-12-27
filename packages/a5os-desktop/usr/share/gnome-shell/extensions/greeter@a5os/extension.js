import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {createSelector} from './selector.js';

export default class Greeter extends Extension {
    enable() {
        if (Main.sessionMode.currentMode !== 'gdm' || !Main.sessionMode.isGreeter)
            return;

        // GDM creates the dialog during startup and loads its user list later.
        // Leave the native chooser alone if Shell changes or takes too long.
        const poll = createSelector(prompt => this._singleUser(prompt));
        const deadline = GLib.get_monotonic_time() + 5 * GLib.USEC_PER_SEC;
        this._source = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 50, () => {
            try {
                if (Main.sessionMode.currentMode === 'gdm' &&
                    GLib.get_monotonic_time() < deadline &&
                    poll(Main.screenShield?._dialog))
                    return GLib.SOURCE_CONTINUE;
            } catch {
                console.warn('A5OS could not select an account. Using the standard chooser.');
            }
            this._source = 0;
            return GLib.SOURCE_REMOVE;
        });
    }

    _singleUser(prompt) {
        // Keep the spacer for a centered entry. Escape still uses GDM's
        // cancel action. Restore Back for all subsequent manual selections.
        const button = prompt.cancelButton;
        if (!button)
            return;
        const {opacity, reactive, can_focus: canFocus} = button;
        button.set({opacity: 0, reactive: false, can_focus: false});
        const reset = prompt.connect('reset', () => this._restore?.());
        this._restore = () => {
            this._restore = null;
            prompt.disconnect(reset);
            button.set({opacity, reactive, can_focus: canFocus});
        };
    }

    disable() {
        this._restore?.();
        if (this._source) {
            GLib.Source.remove(this._source);
            this._source = 0;
        }
    }
}
