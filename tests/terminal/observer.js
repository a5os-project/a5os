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
    }

    State() {
        const windows = global.display.get_tab_list(Meta.TabList.NORMAL, null).map(w => {
            const {x, y, width, height} = w.get_frame_rect();
            return {id: w.get_stable_sequence(), app: w.get_wm_class(), minimized: w.minimized,
                monitor: w.get_monitor(), workspace: w.get_workspace().index(), rect: [x, y, width, height]};
        });
        const areas = Main.layoutManager.monitors.map(m => {
            const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(m.index);
            return [x, y, width, height];
        });
        return JSON.stringify({windows, areas, overview: Main.overview.visible, normal: Main.actionMode === Shell.ActionMode.NORMAL,
            monitor: global.display.get_current_monitor(),
            focus: global.display.focus_window?.get_stable_sequence()});
    }

    async CaptureAsync(_, invocation) {
        try {
            const file = Gio.File.new_for_path(GLib.get_home_dir() + '/terminal.png');
            const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot(false, stream);
            stream.close(null);
            invocation.return_value(null);
        } catch (e) {
            invocation.return_dbus_error('org.a5os.TerminalTest.Failed', String(e));
        }
    }

    disable() {
        this._probe.unexport();
    }
}
