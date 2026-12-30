import Gio from 'gi://Gio';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {ExtensionState} from 'resource:///org/gnome/shell/misc/extensionUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Stands in for the lock screen and the permission dialog, and reports what has
// or had the focus.
export default class Observer extends Extension {
    enable() {
        if (this._probe || !global.backend.is_headless())
            return;
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.AgentsTest">
                <method name="Lock"/><method name="Unlock"/>
                <method name="Active"><arg type="as" direction="out"/></method>
                <method name="Starting"><arg type="b" direction="out"/></method>
                <method name="Focus"><arg type="s" direction="out"/></method>
                <method name="Focused"><arg type="as" direction="out"/></method>
                <method name="Marked"><arg type="as" direction="out"/></method>
                <method name="Notices"><arg type="as" direction="out"/></method>
                <method name="Overview"><arg type="b" direction="out"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/AgentsTest');
        this._answers = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.Agents.Prompt">
                <method name="Confirm">
                    <arg type="s"/><arg type="s"/><arg type="s"/><arg type="s"/><arg type="s"/><arg type="a(ss)"/>
                    <arg type="s" direction="out"/>
                </method>
                <method name="Withdraw"><arg type="s"/></method>
            </interface></node>`, {Confirm: () => 'allowed', Withdraw: () => {}});
        this._answers.export(Gio.DBus.session, '/org/a5os/Agents/Prompt');
        this._focused = [];
        global.display.connect('notify::focus-window', () => this._focused.push(this.Focus()));
    }

    Lock() {
        Main.sessionMode.pushMode('unlock-dialog');
    }

    Unlock() {
        Main.sessionMode.popMode('unlock-dialog');
    }

    Active() {
        return Main.extensionManager.getUuids().filter(uuid =>
            Main.extensionManager.lookup(uuid).state === ExtensionState.ACTIVE);
    }

    Starting() {
        return Main.layoutManager._startingUp;
    }

    Focus() {
        return global.display.focus_window?.get_title() ?? '';
    }

    // Every window that had the focus since the last call, however briefly.
    Focused() {
        return this._focused.splice(0);
    }

    Marked() {
        return global.display.list_all_windows().filter(w => w.demands_attention).map(w => w.get_title());
    }

    Notices() {
        return Main.messageTray.getSources().flatMap(source => source.notifications).map(n => n.body);
    }

    Overview() {
        return Main.layoutManager._startingUp || Main.overview.visible;
    }

    disable() {
    }
}
