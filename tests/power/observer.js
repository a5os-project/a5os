import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as SystemActions from 'resource:///org/gnome/shell/misc/systemActions.js';
import {getDefault} from '../power@a5os/actions.js';

export default class Observer extends Extension {
    enable() {
        for (const id of ['lock-screen', 'suspend', 'logout', 'restart', 'power-off']) {
            if (typeof SystemActions.getDefault()[`can-${id}`] !== 'boolean')
                throw new Error(`Missing can-${id}`);
        }
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.PowerTest">
                <method name="State"><arg type="s" direction="out"/></method>
                <method name="Open"><arg type="b" direction="out"/></method>
                <method name="SetSuspend"><arg type="b" direction="in"/></method>
                <method name="NativeMenu"><arg type="b" direction="out"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/PowerTest');
    }

    get power() {
        return Main.extensionManager.lookup('power@a5os')?.stateObj;
    }

    Open() {
        return this.power?.open() ?? false;
    }

    SetSuspend(value) {
        getDefault().can_suspend = value;
    }

    NativeMenu() {
        const panel = Main.panel.statusArea.quickSettings;
        if (!panel.menu.isOpen)
            return false;
        const menu = panel._system.quickSettingsItems[0].menu;
        menu.open();
        return menu.isOpen;
    }

    State() {
        const dialog = this.power?._dialog;
        if (!dialog)
            return '{}';
        const buttons = {};
        const [header, row] = dialog.contentLayout.get_children();
        for (const actor of [...row.get_children(), ...dialog.buttonLayout.get_children()]) {
            if (!actor.mapped)
                continue;
            const [x, y] = actor.get_transformed_position();
            buttons[actor.label || actor.accessible_name] = [x, y, actor.width, actor.height];
        }
        const frame = dialog.contentLayout.get_parent();
        const [x, y] = frame.get_transformed_position();
        const [width, height] = frame.get_transformed_size();
        const focus = global.stage.key_focus;
        const pointer = global.get_pointer().slice(0, 2);
        return JSON.stringify({title: dialog.label_actor.text, buttons, pointer,
            description: header.get_last_child().text,
            bounds: [x, y, width, height], screen: [global.stage.width, global.stage.height],
            focus: focus?.label || focus?.accessible_name});
    }

    async CaptureAsync([label], invocation) {
        try {
            if (!/^power-[a-z-]+$/.test(label))
                throw new Error('Bad capture name');
            const file = Gio.File.new_for_path(`${GLib.get_home_dir()}/${label}.png`);
            const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot(false, stream);
            stream.close(null);
            invocation.return_value(null);
        } catch (error) {
            invocation.return_dbus_error('org.a5os.PowerTest.Failed', String(error));
        }
    }

    disable() {
        this._probe.unexport();
    }
}
