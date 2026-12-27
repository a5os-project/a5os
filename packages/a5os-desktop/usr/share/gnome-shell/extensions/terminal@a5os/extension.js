import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const QUICK = 'org.a5os.QuickTerminal';

function isQuick(window) {
    return window.get_window_type() === Meta.WindowType.NORMAL &&
        window.get_wm_class() === QUICK && !window.get_transient_for();
}

export default class Terminal extends Extension {
    enable() {
        const settings = this.getSettings();
        Main.wm.addKeybinding('a5os-open-terminal', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => Gio.Subprocess.new(['/usr/bin/xdg-terminal-exec'], Gio.SubprocessFlags.NONE));
        Main.wm.addKeybinding('a5os-quick-terminal', settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
            Shell.ActionMode.NORMAL, () => this._toggle());
        global.display.connectObject('workareas-changed', () => {
            if (this._window && !this._window.minimized)
                this._fit(this._window.get_monitor());
        }, this);
    }

    _track(window) {
        this._window = window;
        window.connectObject('unmanaged', () => {
            window.disconnectObject(this);
            this._window = null;
        }, this);
    }

    _toggle() {
        if (this._starting) {
            // Remember every press while GTK starts, without spawning another shell.
            this._showOnMap = !this._showOnMap;
            return;
        }

        if (!this._window) {
            // Reclaim a surviving window after unlock or extension reload.
            const existing = global.display.get_tab_list(Meta.TabList.NORMAL, null).find(isQuick);
            if (!existing) {
                this._launch();
                return;
            }
            this._track(existing);
        }

        const focus = global.display.focus_window;
        if (focus?.get_transient_for() === this._window)
            return;
        if (focus === this._window && !this._window.minimized) {
            // Mutter restores the most recently focused window on this workspace.
            this._window.minimize();
        } else {
            this._show();
        }
    }

    _launch() {
        // GNOME lacks layer-shell. Use a separate GTK application ID so
        // toggling never minimizes a regular Ghostty project window.
        this._starting = Gio.Subprocess.new(['/usr/bin/ghostty', '--class=' + QUICK,
            '--gtk-single-instance=false', '--window-decoration=none'], Gio.SubprocessFlags.NONE);
        this._showOnMap = true;
        global.window_manager.connectObject('map', (_wm, actor) => {
            const window = actor.meta_window;
            if (window.get_pid() !== Number(this._starting.get_identifier()) || !isQuick(window))
                return;
            this._finishLaunch();
            this._track(window);
            if (this._showOnMap && Main.actionMode === Shell.ActionMode.NORMAL)
                this._show();
            else
                window.minimize();
        }, this);
        this._starting.wait_async(null, (process, result) => {
            process.wait_finish(result);
            if (process === this._starting)
                this._finishLaunch();
        });
    }

    _finishLaunch() {
        global.window_manager.disconnectObject(this);
        this._starting = null;
    }

    _show() {
        const workspace = global.workspace_manager.get_active_workspace();
        const monitor = global.display.get_current_monitor();
        const window = this._window;
        if (!window.located_on_workspace(workspace))
            window.change_workspace(workspace);
        if (monitor !== window.get_monitor())
            window.move_to_monitor(monitor);
        this._fit(monitor);
        if (window.minimized)
            window.unminimize();
        Main.activateWindow(window);
    }

    _fit(monitor) {
        const window = this._window;
        if (monitor < 0 || !Main.layoutManager.monitors[monitor] || window.fullscreen || window.is_maximized())
            return;
        const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(monitor);
        const half = Math.round(height / 2);
        const frame = window.get_frame_rect();
        if (frame.x !== x || frame.y !== y || frame.width !== width || frame.height !== half)
            window.move_resize_frame(false, x, y, width, half);
    }

    disable() {
        Main.wm.removeKeybinding('a5os-open-terminal');
        Main.wm.removeKeybinding('a5os-quick-terminal');
        global.display.disconnectObject(this);
        this._window?.disconnectObject(this);
        this._window = null;
        this._finishLaunch();
    }
}
