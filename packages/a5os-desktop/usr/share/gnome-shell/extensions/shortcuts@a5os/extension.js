import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class Shortcuts extends Extension {
    enable() {
        const settings = this.getSettings();
        this._bindings = [];
        const bind = (key, action) => {
            const name = `a5os-${key}`;
            Main.wm.addKeybinding(name, settings, Meta.KeyBindingFlags.IGNORE_AUTOREPEAT,
                Shell.ActionMode.NORMAL, action);
            this._bindings.push(name);
        };

        // Keep references, not indices. Removing a dynamic workspace can
        // change every subsequent index, including the previous workspace.
        const wm = global.workspace_manager;
        this._active = wm.get_active_workspace();
        wm.connectObject('active-workspace-changed', () => {
            this._previous = this._active;
            this._active = wm.get_active_workspace();
        }, this);
        const cycle = step => {
            const index = (wm.get_active_workspace_index() + step + wm.n_workspaces) % wm.n_workspaces;
            Main.wm.actionMoveWorkspace(wm.get_workspace_by_index(index));
        };
        bind('next-workspace', () => cycle(1));
        bind('previous-workspace', () => cycle(-1));
        bind('former-workspace', () => {
            for (let i = 0; i < wm.n_workspaces; i++) {
                if (wm.get_workspace_by_index(i) === this._previous) {
                    Main.wm.actionMoveWorkspace(this._previous);
                    break;
                }
            }
        });
        for (let i = 0; i < 10; i++) {
            bind(`send-to-workspace-${i + 1}`, () => {
                const window = global.display.focus_window;
                if (i < wm.n_workspaces && window && !window.skip_taskbar &&
                    !window.is_on_all_workspaces() && window.get_window_type() === Meta.WindowType.NORMAL)
                    window.change_workspace(wm.get_workspace_by_index(i));
            });
        }

        for (const [action, route] of [
            ['shortcuts', 'shortcuts'], ['sound', 'sound'], ['bluetooth', 'bluetooth'],
            ['wifi', 'wifi'], ['wallpaper', 'wallpaper'],
        ]) {
            bind(action, () => {
                try {
                    Gio.Subprocess.new(['/usr/bin/a5os-settings', route], Gio.SubprocessFlags.NONE);
                } catch (error) {
                    Main.notifyError('Could not open Settings', error.message);
                }
            });
        }
        for (const [action, id] of [
            ['files', 'io.github.andershfranzen.Harbor.desktop'],
            ['monitor', 'org.a5os.Monitor.desktop'],
            ['calculator', 'org.a5os.Calculator.desktop'],
            ['editor', 'org.a5os.Editor.desktop'],
            ['browser', 'org.chromium.Chromium.desktop'],
        ]) {
            bind(action, () => {
                const app = Shell.AppSystem.get_default().lookup_app(id);
                if (app)
                    app.open_new_window(-1);
                else
                    Main.notifyError('Application unavailable', id);
            });
        }
    }

    disable() {
        global.workspace_manager.disconnectObject(this);
        for (const name of this._bindings)
            Main.wm.removeKeybinding(name);
        this._bindings = [];
        this._active = this._previous = null;
    }
}
