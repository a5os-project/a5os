import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class TestObserver extends Extension {
    enable() {
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.TilingTest">
                <method name="Geometry"><arg type="s" direction="out"/></method>
                <method name="Workspace"><arg type="s" direction="in"/><arg type="i" direction="in"/></method>
                <method name="LockMode"><arg type="b" direction="in"/></method>
                <method name="Unminimize"><arg type="s" direction="in"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/TilingTest');
    }

    Unminimize(title) {
        global.get_window_actors().find(a => a.meta_window.title === title).meta_window.unminimize();
    }

    Workspace(title, index) {
        const ws = global.workspace_manager.get_workspace_by_index(index);
        global.get_window_actors().find(a => a.meta_window.title === title).meta_window.change_workspace(ws);
    }

    // Exercise Shell's temporary extension teardown on the private display.
    LockMode(enter) {
        if (GLib.getenv('WAYLAND_DISPLAY') !== 'lumen-test' || GLib.getenv('GSETTINGS_BACKEND') !== 'keyfile')
            throw new Error('Expected the private tiling fixture');
        if (enter)
            Main.sessionMode.pushMode('unlock-dialog');
        else
            Main.sessionMode.popMode('unlock-dialog');
    }

    Geometry() {
        const windows = {};
        const dividers = [];
        const borders = [];
        for (const actor of global.get_window_actors()) {
            const w = actor.meta_window;
            const {x, y, width, height} = w.get_frame_rect();
            windows[w.title] = {x, y, width, height, monitor: w.get_monitor(), sticky: w.is_on_all_workspaces(), minimized: w.minimized};
            for (const child of actor.get_children()) {
                if (child.style_class === 'a5os-divider')
                    dividers.push([w.title, ...child.get_transformed_position(), ...child.get_transformed_size(), child.hover]);
                if (child.style_class === 'a5os-focus-border' && child.visible) {
                    borders.push({title: w.title, reactive: child.reactive,
                        rect: [...child.get_transformed_position(), ...child.get_transformed_size()].map(Math.round),
                        contrast: child.has_style_pseudo_class('high-contrast')});
                }
            }
        }
        const overlay = Main.uiGroup.get_children().find(c => c.style_class === 'a5os-snap' && c.visible);
        const area = Main.layoutManager.monitors.map(m => {
            const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(m.index);
            return {x, y, width, height};
        });
        return JSON.stringify({windows, borders, area, dividers, pointer: global.get_pointer(), focus: global.display.focus_window?.title,
            preview: overlay?.accessible_name ?? null,
            outline: overlay ? [overlay.x, overlay.y, overlay.width, overlay.height] : null,
            detail: overlay?.child.visible ? overlay.child.get_last_child().text : null,
            clipped: overlay?.child.get_children().some(c =>
                c.visible && c.clutter_text.get_layout().is_ellipsized()) ?? false,
            contrast: overlay?.has_style_pseudo_class('high-contrast') ?? false});
    }

    async CaptureAsync([label], invocation) {
        try {
            if (!/^[a-z-]+$/.test(label))
                throw new Error('Bad capture name');
            const file = Gio.File.new_for_path(GLib.get_home_dir() + '/tiling-' + label + '.png');
            const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot(false, stream);
            stream.close(null);
            invocation.return_value(null);
        } catch (e) {
            invocation.return_dbus_error('org.a5os.TilingTest.Failed', String(e));
        }
    }

    disable() {
        this._probe.unexport();
    }
}
