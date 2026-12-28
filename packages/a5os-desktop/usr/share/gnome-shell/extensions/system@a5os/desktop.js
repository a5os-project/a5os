import Gio from 'gi://Gio';
import St from 'gi://St';
import {InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import {BackgroundMenu} from 'resource:///org/gnome/shell/ui/backgroundMenu.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const SETTINGS = '/usr/bin/a5os-settings';
const ACTIONS = [
    ['Wallpaper', 'preferences-desktop-wallpaper-symbolic', [SETTINGS, 'wallpaper']],
    ['Display Settings', 'video-display-symbolic', [SETTINGS, 'display']],
    ['Terminal', 'utilities-terminal-symbolic', ['/usr/bin/ghostty']],
    ['Settings', 'preferences-system-symbolic', [SETTINGS]],
];

export class Desktop {
    enable() {
        this._menus = new Map();
        this._lockdown = new Gio.Settings({schema_id: 'org.gnome.desktop.lockdown'});
        this._hooks = new InjectionManager();
        // Keep Shell's own placement, gestures, keyboard grab and per-monitor
        // menu lifecycle, including actors created when the wallpaper changes.
        const desktop = this;
        this._hooks.overrideMethod(BackgroundMenu.prototype, 'open', original => function (...args) {
            if (Main.sessionMode.allowSettings && !Main.sessionMode.isLocked)
                desktop._prepare(this);
            else
                desktop._restore(this);
            return original.apply(this, args);
        });
    }

    _prepare(menu) {
        if (!this._menus.has(menu)) {
            const stock = menu.box.get_children().map(child => [child, child.visible]);
            const items = ACTIONS.map(([label, icon, argv]) => menu.addAction(label, () => {
                if (!Main.sessionMode.allowSettings || Main.sessionMode.isLocked ||
                    (argv[0] !== SETTINGS && this._lockdown.get_boolean('disable-command-line')))
                    return;
                try {
                    Gio.Subprocess.new(argv, Gio.SubprocessFlags.NONE);
                } catch (error) {
                    Main.notifyError(`Could not open ${label}`, error.message);
                }
            }, icon));
            const signal = menu.connect('destroy', () => this._menus.delete(menu));
            this._menus.set(menu, {stock, items, signal});
        }
        const {stock, items} = this._menus.get(menu);
        for (const [child] of stock)
            child.hide();
        items[2].visible = !this._lockdown.get_boolean('disable-command-line');
        menu.box.add_style_class_name('a5os-desktop-menu');
        menu.box.remove_style_class_name('desktop-light');
        menu.box.remove_style_class_name('desktop-dark');
        if (!St.Settings.get().high_contrast)
            menu.box.add_style_class_name(Main.getStyleVariant() === 'light' ? 'desktop-light' : 'desktop-dark');
    }

    _restore(menu) {
        const saved = this._menus.get(menu);
        if (!saved)
            return;
        this._menus.delete(menu);
        menu.disconnect(saved.signal);
        menu.close(false);
        for (const item of saved.items)
            item.destroy();
        for (const [child, visible] of saved.stock)
            child.visible = visible && Main.sessionMode.allowSettings;
        for (const name of ['a5os-desktop-menu', 'desktop-light', 'desktop-dark'])
            menu.box.remove_style_class_name(name);
    }

    disable() {
        this._hooks.clear();
        for (const menu of this._menus.keys())
            this._restore(menu);
        this._lockdown = null;
    }
}
