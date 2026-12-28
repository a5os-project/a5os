import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import St from 'gi://St';
import {InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import {CloseDialog} from 'resource:///org/gnome/shell/ui/closeDialog.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Mutter owns responsiveness checks, focus and both responses. Decorate the
// existing per-window prompt, including prompts created after a previous Wait.
export class Errors {
    enable() {
        if (this._injections)
            return;
        const owner = this;
        this._dialogs = new Map();
        this._injections = new InjectionManager();
        if (typeof CloseDialog.prototype._initDialog !== 'function')
            return;
        this._injections.overrideMethod(CloseDialog.prototype, '_initDialog', original =>
            function (...args) {
                original.apply(this, args);
                if (this._dialog && !Main.sessionMode.isLocked && !Main.sessionMode.isGreeter)
                    owner._decorate(this._dialog);
            });
    }

    _decorate(dialog) {
        const frame = dialog.contentLayout?.get_parent();
        const message = dialog.contentLayout?.get_first_child();
        if (!frame?.has_style_class_name('close-dialog') || !message?.title ||
            this._dialogs.has(dialog))
            return;

        const role = dialog.accessible_role;
        const name = dialog.accessible_name;
        dialog.accessible_role = Atk.Role.DIALOG;
        dialog.accessible_name = message.title;
        const icon = new St.Icon({
            icon_name: 'timer-symbolic', style_class: 'a5os-error-icon',
            x_align: Clutter.ActorAlign.CENTER, accessible_role: Atk.Role.REDUNDANT_OBJECT,
        });
        dialog.contentLayout.insert_child_at_index(icon, 0);
        frame.add_style_class_name('a5os-app-error');
        const settings = St.Settings.get();
        const sync = () => {
            frame.remove_style_class_name('error-light');
            frame.remove_style_class_name('error-dark');
            if (!settings.high_contrast)
                frame.add_style_class_name(`error-${Main.getStyleVariant()}`);
        };
        settings.connectObject('notify::high-contrast', sync, 'notify::color-scheme', sync,
            'notify::shell-color-scheme', sync, icon);
        sync();

        const scale = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        if (dialog.width < 480 * scale || dialog.height < 300 * scale) {
            frame.add_style_class_name('error-compact');
            icon.visible = dialog.height >= 300 * scale;
        }

        const destroy = dialog.connect('destroy', () => this._dialogs.delete(dialog));
        this._dialogs.set(dialog, () => {
            dialog.disconnect(destroy);
            icon.destroy();
            for (const style of ['a5os-app-error', 'error-light', 'error-dark', 'error-compact'])
                frame.remove_style_class_name(style);
            dialog.accessible_role = role;
            dialog.accessible_name = name;
        });
    }

    disable() {
        if (!this._injections)
            return;
        this._injections.clear();
        this._injections = null;
        for (const restore of this._dialogs.values())
            restore();
        this._dialogs.clear();
    }
}
