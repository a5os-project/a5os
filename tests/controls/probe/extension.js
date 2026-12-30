import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {getMixerControl} from 'resource:///org/gnome/shell/ui/status/volume.js';
import {QuickMenuToggle} from 'resource:///org/gnome/shell/ui/quickSettings.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class Probe extends Extension {
    enable() {
        if (GLib.getenv('A5OS_CONTROLS_TEST') !== '1')
            return;
        this._panel ??= Main.panel.statusArea.quickSettings;
        this._menu ??= this._panel.menu;
        this._captures = 0;
        Main.layoutManager.screenTransition.connectObject('show', () => this._captures++, this);
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.ControlsTest">
                <method name="Snapshot"><arg type="s" direction="out"/></method>
                <method name="Devices"><arg type="b" direction="in"/></method>
                <method name="Split"><arg type="b" direction="in"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/ControlsTest');
    }

    Devices(enabled) {
        this._devices?.forEach(item => item.destroy());
        this._devices = [];
        if (!enabled)
            return;
        // Simulate a display reporting support after the popup has opened.
        this._panel._nightLight.quickSettingsItems[0].show();
        const power = this._panel._powerProfiles.quickSettingsItems[0];
        const wifi = new QuickMenuToggle({title: 'Wi-Fi', subtitle: 'Horizon wireless network upstairs',
            icon_name: 'network-wireless-symbolic', checked: true});
        const bluetooth = new QuickMenuToggle({title: 'Bluetooth',
            icon_name: 'bluetooth-active-symbolic', checked: true});
        this._devices = [wifi, bluetooth];
        this._menu.insertItemBefore(wifi, power);
        this._menu.insertItemBefore(bluetooth, power);
    }

    Split(enabled) {
        // Model the popup surface moving to the grid without depending on
        // a particular third-party extension or changing the user's settings.
        const grid = this._panel.menu._grid;
        if (enabled)
            grid.add_style_class_name('popup-menu-content');
        else
            grid.remove_style_class_name('popup-menu-content');
        this._panel.emit('menu-set');
    }

    Snapshot() {
        const panel = Main.panel.statusArea.quickSettings;
        const {menu} = panel;
        const state = {
            awake: null, quiet: null, columns: menu._grid.layout_manager.n_columns,
            statusIcon: panel._system._indicator.icon_name,
            same: panel === this._panel && menu === this._menu,
            active: menu.box.has_style_class_name('a5os-controls'),
            gridStyled: menu._grid.has_style_class_name('a5os-controls'),
            gridControls: menu._grid.get_children().some(a => a.has_style_class_name?.('cc-scroll')),
            themed: menu.box.has_style_class_name('cc-dark') || menu.box.has_style_class_name('cc-light'),
            desktop: Main.layoutManager._bgManagers.map(bg => bg.backgroundActor._backgroundMenu)
                .filter(popup => popup?.isOpen).flatMap(popup => popup.box.get_children()
                    .filter(child => child.visible && child.label?.text).map(child => child.label.text)),
            animations: St.Settings.get().enable_animations,
            captures: this._captures,
            dark: panel._darkMode.quickSettingsItems[0].checked,
            width: global.stage.width,
            open: menu.isOpen, actors: {}, labels: [], height: global.stage.height,
            focused: global.stage.key_focus?.accessible_name,
        };
        const mixer = getMixerControl();
        state.audio = mixer.get_sink_inputs().map(stream =>
            [stream.name, Math.round(100 * stream.volume / mixer.get_vol_max_norm()), stream.is_muted]);
        const scroll = menu.box.get_children().find(a => a.has_style_class_name('cc-scroll'));
        const content = scroll?.child.get_children().find(a => a.has_style_class_name('cc-content'));
        const page = scroll?.child.get_children().find(a => a.visible);
        if (page)
            state.page = [page.opacity, page.translation_y, !!page.get_transition('opacity')];
        const apps = content?.get_children().find(a => a.has_style_class_name('cc-mixer'));
        state.rows = apps?.get_children().filter(a => a.has_style_class_name('cc-stream')).length;
        function record(actor, name) {
            const [x, y] = actor.get_transformed_position();
            const [w, h] = actor.get_transformed_size();
            state.actors[name] = [x, y, w, h];
        }
        function visit(actor) {
            if (!actor.mapped)
                return;
            if (actor.accessible_name === 'Do Not Disturb')
                state.quiet = actor.checked;
            if (actor.title === 'Keep Awake')
                state.awake = actor.checked ? 'On' : 'Off';
            if (actor.has_style_class_name?.('cc-scroll'))
                record(actor, 'Viewport');
            if (actor.reactive && (actor.title || actor.accessible_name))
                record(actor, actor.title || actor.accessible_name);
            if (actor.has_style_class_name?.('popup-menu-item') && actor.label?.text)
                record(actor, actor.label.text);
            if (actor.text && actor.clutter_text)
                state.labels.push(actor.text);
            for (const child of actor)
                visit(child);
        }
        record(panel, 'Panel');
        if (menu.isOpen) {
            record(menu.box, 'Menu');
            visit(menu.box);
            visit(menu._overlay);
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
        Main.layoutManager.screenTransition.disconnectObject(this);
        this.Devices(false);
        this._probe?.unexport();
    }
}
