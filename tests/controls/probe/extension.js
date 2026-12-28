import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import {getMixerControl} from 'resource:///org/gnome/shell/ui/status/volume.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class Probe extends Extension {
    enable() {
        if (GLib.getenv('A5OS_CONTROLS_TEST') !== '1')
            return;
        this._panel ??= Main.panel.statusArea.quickSettings;
        this._menu ??= this._panel.menu;
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.ControlsTest">
                <method name="Snapshot"><arg type="s" direction="out"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/ControlsTest');
    }

    Snapshot() {
        const panel = Main.panel.statusArea.quickSettings;
        const {menu} = panel;
        const state = {
            power: !!Main.extensionManager.lookup('power@a5os')?.stateObj?._dialog,
            same: panel === this._panel && menu === this._menu,
            active: menu.box.has_style_class_name('a5os-controls'),
            themed: menu.box.has_style_class_name('cc-dark') || menu.box.has_style_class_name('cc-light'),
            desktop: Main.layoutManager._bgManagers.map(bg => bg.backgroundActor._backgroundMenu)
                .filter(popup => popup?.isOpen).flatMap(popup => popup.box.get_children()
                    .filter(child => child.visible && child.label?.text).map(child => child.label.text)),
            width: global.stage.width,
            open: menu.isOpen, actors: {}, labels: [], height: global.stage.height,
            focused: global.stage.key_focus?.accessible_name,
        };
        const mixer = getMixerControl();
        state.audio = mixer.get_sink_inputs().map(stream =>
            [stream.name, Math.round(100 * stream.volume / mixer.get_vol_max_norm()), stream.is_muted]);
        const scroll = menu.box.get_children().find(a => a.has_style_class_name('cc-scroll'));
        const apps = scroll?.child.get_children().find(a => a.has_style_class_name('cc-mixer'));
        state.rows = apps?.get_children().filter(a => a.has_style_class_name('cc-stream')).length;
        function record(actor, name) {
            const [x, y] = actor.get_transformed_position();
            const [w, h] = actor.get_transformed_size();
            state.actors[name] = [x, y, w, h];
        }
        function visit(actor) {
            if (!actor.mapped)
                return;
            if (actor.has_style_class_name?.('cc-scroll'))
                record(actor, 'Viewport');
            if (actor.reactive && (actor.title || actor.accessible_name))
                record(actor, actor.title || actor.accessible_name);
            if (actor.text && actor.clutter_text)
                state.labels.push(actor.text);
            for (const child of actor)
                visit(child);
        }
        record(panel, 'Panel');
        if (menu.isOpen) {
            record(menu.box, 'Menu');
            visit(menu.box);
            record(panel._volumeOutput.quickSettingsItems[0].slider, 'Output');
        }
        return JSON.stringify(state);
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
            invocation.return_dbus_error('org.a5os.ControlsTest.Failed', String(e));
        }
    }

    disable() {
        this._probe?.unexport();
    }
}
