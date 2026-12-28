import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// St stylesheets have no color-scheme selector. Mark the existing group
// only, without looking up dialogs, connecting to agents or inspecting fields.
export class Prompts {
    enable() {
        const settings = St.Settings.get();
        const sync = () => {
            this._clear();
            const variant = Main.getStyleVariant();
            if (!settings.high_contrast && variant)
                Main.layoutManager.modalDialogGroup.add_style_class_name(`a5os-prompts-${variant}`);
        };
        settings.connectObject('notify::high-contrast', sync,
            'notify::color-scheme', sync, 'notify::shell-color-scheme', sync, this);
        sync();
    }

    _clear() {
        const group = Main.layoutManager.modalDialogGroup;
        group.remove_style_class_name('a5os-prompts-light');
        group.remove_style_class_name('a5os-prompts-dark');
    }

    disable() {
        St.Settings.get().disconnectObject(this);
        this._clear();
    }
}
