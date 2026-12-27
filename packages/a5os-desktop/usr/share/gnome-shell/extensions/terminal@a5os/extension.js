import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const QUICK = 'org.a5os.QuickTerminal';

export default class Terminal extends Extension {
    enable() {
        const settings = this.getSettings();
        Main.wm.addKeybinding('a5os-open-terminal', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => Gio.Subprocess.new(['/usr/bin/xdg-terminal-exec'], Gio.SubprocessFlags.NONE));
        Main.wm.addKeybinding('a5os-quick-terminal', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => this._toggle());
        global.window_manager.connectObject('map', (_wm, actor) => {
            const window = actor.meta_window;
            if (this._starting && this._isQuick(window)) {
                this._starting = null;
                this._show(window);
            }
        }, this);
    }

    _isQuick(window) {
        return window.get_window_type() === Meta.WindowType.NORMAL &&
            window.get_wm_class() === QUICK && !window.get_transient_for();
    }

    _toggle() {
        const window = global.display.get_tab_list(Meta.TabList.NORMAL, null)
            .find(w => this._isQuick(w));
        if (window) {
            if (!window.minimized && window.located_on_workspace(global.workspace_manager.get_active_workspace()))
                window.minimize();
            else
                this._show(window);
        } else if (!this._starting) {
            // GNOME lacks layer-shell. Use a separate GTK application ID so
            // toggling never minimizes a regular Ghostty project window.
            this._starting = Gio.Subprocess.new(['/usr/bin/ghostty', '--class=' + QUICK,
                '--gtk-single-instance=false', '--window-decoration=none'], Gio.SubprocessFlags.NONE);
            this._starting.wait_async(null, (process, result) => {
                process.wait_finish(result);
                if (process === this._starting)
                    this._starting = null;
            });
        }
    }

    _show(window) {
        const monitor = global.display.get_current_monitor();
        const area = Main.layoutManager.getWorkAreaForMonitor(monitor);
        window.change_workspace(global.workspace_manager.get_active_workspace());
        window.move_to_monitor(monitor);
        window.move_resize_frame(false, area.x, area.y, area.width, Math.round(area.height / 2));
        window.unminimize();
        Main.activateWindow(window);
    }

    disable() {
        Main.wm.removeKeybinding('a5os-open-terminal');
        Main.wm.removeKeybinding('a5os-quick-terminal');
        global.window_manager.disconnectObject(this);
        this._starting = null;
    }
}
