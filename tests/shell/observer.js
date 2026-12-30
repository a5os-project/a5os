// Test-only observer staged after the packaged extensions on a private bus.
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class ShellObserver extends Extension {
    enable() {
        Main.uiGroup.connectObject('child-added', (_, child) => {
            if (child.name === 'a5os-workspace-overview') {
                print('A5OS-OVERVIEW open');
                child.connect('destroy', () => print('A5OS-OVERVIEW closed'));
            }
        }, this);
        global.display.connectObject('notify::focus-window', () => {
            const focused = global.display.focus_window;
            if (focused?.get_gtk_application_id() === 'org.a5os.Monitor' && focused.get_title() === 'Mini Monitor') {
                const report = () => print(`A5OS-Mini pinned ${focused.is_above()}`);
                focused.connectObject('notify::above', report, this);
                report();
            }
            if (global.display.focus_window?.get_gtk_application_id() === 'org.a5os.Monitor')
                print('A5OS-Monitor focused');
            if (global.display.focus_window?.get_gtk_application_id() === 'org.a5os.Editor')
                print('A5OS-Editor focused');
            if (focused?.get_gtk_application_id() === 'org.a5os.Wallpaper') {
                print('A5OS-Wallpaper focused');
                focused.connectObject('unmanaged', () => print('A5OS-Wallpaper closed'), this);
            }
            if (global.display.focus_window?.get_gtk_application_id() === 'org.a5os.Calculator')
                print('A5OS-Calculator focused');
        }, this);
        this._menus = ['dateMenu', 'quickSettings'].map(name => {
            const menu = Main.panel.statusArea[name].menu;
            const signal = menu.connect('open-state-changed', (_, open) => {
                const panel = Main.panel.has_style_class_name('a5os-panel');
                const style = name === 'dateMenu' ? 'a5os-calendar' : 'a5os-controls';
                const custom = menu.box.has_style_class_name(style);
                print(`A5OS-MENU ${name} ${open ? 'open' : 'closed'} ${panel} ${custom}`);
                if (open) {
                    this._frame = global.stage.connect('after-paint', () => {
                        if (!menu.box.mapped || !menu.box.get_paint_opacity())
                            return;
                        print(`A5OS-FRAME ${name} ${GLib.get_monotonic_time()}`);
                        this._stopFrame();
                    });
                } else {
                    this._stopFrame();
                }
            });
            return [menu, signal];
        });
        print('A5OS-MENU ready');
    }

    _stopFrame() {
        if (this._frame)
            global.stage.disconnect(this._frame);
        this._frame = 0;
    }

    disable() {
        global.display.disconnectObject(this);
        Main.uiGroup.disconnectObject(this);
        this._stopFrame();
        for (const [menu, signal] of this._menus)
            menu.disconnect(signal);
        this._menus = [];
    }
}
