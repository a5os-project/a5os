import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {watchChooser} from './selector.js';

export default class Greeter extends Extension {
    enable() {
        if (Main.sessionMode.currentMode !== 'gdm' || !Main.sessionMode.isGreeter)
            return;

        this._cancel = watchChooser(Main.layoutManager,
            () => Main.sessionMode.currentMode === 'gdm' ? Main.screenShield?._dialog : null,
            prompt => this._singleUser(prompt));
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
        this._cancel?.();
        this._cancel = null;
        this._restore?.();
    }
}
