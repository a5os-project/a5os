import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class TestObserver extends Extension {
    enable() {
        Main.uiGroup.connectObject('child-added', (_, child) => {
            if (child.name !== 'a5os-workspace-overview')
                return;
            this._frame = 0;
            global.stage.connectObject('after-paint', () => {
                if (!child.mapped || !child.get_paint_opacity())
                    return;
                this._frame = GLib.get_monotonic_time();
                global.stage.disconnectObject(child);
            }, child);
        }, this);
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.OverviewTest">
                <method name="Snapshot"><arg type="s" direction="out"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/OverviewTest');
    }

    Snapshot() {
        const view = Main.extensionManager.lookup('overview@a5os')?.stateObj;
        const windows = global.display.get_tab_list(Meta.TabList.NORMAL, null);
        return JSON.stringify({
            frame: this._frame,
            active: global.workspace_manager.get_active_workspace_index() + 1,
            open: !!view?._root?.mapped, drag: !!view?._ghost,
            stock: Main.overview.visible, normal: Main.actionMode === Shell.ActionMode.NORMAL,
            pointer: global.get_pointer().slice(0, 2), selected: view?._selected?.workspace.index() + 1,
            cards: view?._cards?.map(c => ({bounds: c.bounds,
                items: c.windows.map(w => ({title: w.window.get_title(), bounds: w.bounds}))})),
            windows: windows.map(w => ({title: w.get_title(), workspace: w.get_workspace().index() + 1,
                monitor: w.get_monitor(), focus: w === global.display.focus_window})),
        });
    }

    async CaptureAsync([label], invocation) {
        try {
            if (!/^overview-[a-z]+$/.test(label))
                throw new Error('Bad capture name');
            const file = Gio.File.new_for_path(GLib.get_home_dir() + '/' + label + '.png');
            const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot(false, stream);
            stream.close(null);
            invocation.return_value(null);
        } catch (e) {
            invocation.return_dbus_error('org.a5os.OverviewTest.Failed', String(e));
        }
    }

    disable() {
        Main.uiGroup.disconnectObject(this);
        this._probe.unexport();
    }
}
