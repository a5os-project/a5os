// Test-only observer installed in the temporary home on the private bus.
import Atk from 'gi://Atk';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {SwitcherPopup} from 'resource:///org/gnome/shell/ui/switcherPopup.js';

export default class Observer extends Extension {
    enable() {
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.SwitcherTest">
                <method name="State"><arg type="s" direction="out"/></method>
                <method name="Move"><arg type="s" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/SwitcherTest');
    }

    State() {
        const popup = Main.uiGroup.get_children().find(c => c instanceof SwitcherPopup && c.opacity);
        const custom = popup?.has_style_class_name('horizon-popup');
        const list = popup?._switcherList;
        return JSON.stringify({
            focus: global.display.focus_window?.title,
            monitor: global.display.focus_window?.get_monitor(),
            windows: global.display.get_tab_list(Meta.TabList.NORMAL, null).map(w => w.title),
            popup: popup ? (custom ? 'Horizon' : 'GNOME') : null,
            titles: custom ? popup._items.map(w => w.title) : [],
            selected: custom ? popup._items[popup._selectedIndex]?.title : null,
            accessible: custom ? list._items.filter(button =>
                button.get_accessible().ref_state_set().contains_state(Atk.StateType.SELECTED))
                .map(button => button.get_accessible().get_name()) : [],
            bounds: list ? [list.x, list.y, list.width, list.height] : [],
        });
    }

    Move(title, workspace, monitor) {
        const win = global.display.get_tab_list(Meta.TabList.NORMAL, null).find(w => w.title === title);
        win.change_workspace_by_index(workspace, false);
        win.move_to_monitor(monitor);
    }

    async CaptureAsync([label], invocation) {
        try {
            if (!/^[a-z-]+$/.test(label))
                throw new Error('Bad capture name');
            const file = Gio.File.new_for_path(GLib.get_home_dir() + '/' + label + '.png');
            const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot(false, stream);
            stream.close(null);
            invocation.return_value(null);
        } catch (e) {
            invocation.return_dbus_error('org.a5os.SwitcherTest.Failed', String(e));
        }
    }

    disable() {
        this._probe.unexport();
    }
}
