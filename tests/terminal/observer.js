import GDesktopEnums from 'gi://GDesktopEnums';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class TestObserver extends Extension {
    enable() {
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.TerminalTest">
                <method name="State"><arg type="s" direction="out"/></method>
                <method name="Capture"/>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/TerminalTest');
        // Include windows that were minimized or destroyed before the first
        // state query. Wayland may set the app ID after window-created.
        this._created = new Set();
        global.display.connectObject('window-created', (_display, window) => {
            const record = () => {
                if (window.get_wm_class() === 'com.mitchellh.ghostty')
                    this._created.add(window.get_stable_sequence());
            };
            record();
            window.connectObject('notify::wm-class', record, this);
        }, this);
        this._frames = new WeakMap();
        this._paint = global.stage.connect('after-paint', () => {
            const window = global.display.focus_window;
            if (window?.get_wm_class() !== 'com.mitchellh.ghostty')
                return;
            const actor = window.get_compositor_private();
            if (!actor?.mapped)
                return;
            const now = GLib.get_monotonic_time();
            let frame = this._frames.get(window);
            if (!frame) {
                frame = {first: now};
                // Ghostty 1.3 maps the GTK frame before initializing its
                // terminal. Observe the next client update separately.
                const id = actor.connect('damaged', () => {
                    actor.disconnect(id);
                    frame.updated = true;
                });
                this._frames.set(window, frame);
            } else if (frame.updated && !frame.content) {
                frame.content = now;
            }
            if (!frame.full && actor.opacity === 255 && actor.scale_x === 1 && actor.scale_y === 1)
                frame.full = now;
        });
    }

    State() {
        const windows = global.display.get_tab_list(Meta.TabList.NORMAL, null).map(w => {
            const {x, y, width, height} = w.get_frame_rect();
            return {id: w.get_stable_sequence(), app: w.get_wm_class(), pid: w.get_pid(),
                ...this._frames.get(w), minimized: w.minimized,
                monitor: w.get_monitor(), workspace: w.get_workspace().index(), rect: [x, y, width, height]};
        });
        const areas = Main.layoutManager.monitors.map(m => {
            const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(m.index);
            return [x, y, width, height];
        });
        return JSON.stringify({windows, areas, created: this._created.size,
            strict: Meta.prefs_get_focus_new_windows() === GDesktopEnums.FocusNewWindows.STRICT,
            overview: Main.overview.visible, normal: Main.actionMode === Shell.ActionMode.NORMAL,
            monitor: global.display.get_current_monitor(),
            focus: global.display.focus_window?.get_stable_sequence()});
    }

    async CaptureAsync(_, invocation) {
        try {
            const file = Gio.File.new_for_path(GLib.get_home_dir() + '/terminal.png');
            const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
            const {x, y, width, height} = Main.layoutManager.primaryMonitor;
            try {
                await new Shell.Screenshot().screenshot_area(x, y, width, height, stream);
            } finally {
                stream.close(null);
            }
            invocation.return_value(null);
        } catch (e) {
            invocation.return_dbus_error('org.a5os.TerminalTest.Failed', String(e));
        }
    }

    disable() {
        global.display.disconnectObject(this);
        global.stage.disconnect(this._paint);
        this._probe.unexport();
    }
}
