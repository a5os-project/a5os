import Atk from 'gi://Atk';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class Observer extends Extension {
    enable() {
        if (!global.backend.is_headless() || !GLib.getenv('ERROR_SHOTS'))
            return;
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.ErrorsTest">
                <method name="Show"/>
                <method name="Hide"/>
                <method name="Focus"/>
                <method name="Bounds"><arg type="s" direction="out"/></method>
                <method name="State"><arg type="s" direction="out"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/ErrorsTest');
    }

    Show() {
        Main.overview.hide();
        const win = global.get_window_actors().map(a => a.meta_window)
            .find(w => w.title === 'Private document');
        this._answers = [];
        const close = Main.wm._createCloseDialog(null, win);
        close.connect('response', (_obj, answer) => {
            this._answers.push(answer === Meta.CloseDialogResponse.WAIT ? 'wait' : 'quit');
        });
        close.show();
        close.show();
        close.focus();
        this._close = close;
    }

    State() {
        const dialog = this._close._dialog;
        if (!dialog)
            return JSON.stringify({answers: this._answers});
        const frame = dialog.contentLayout.get_parent();
        const [x, y] = frame.get_transformed_position();
        const [w, h] = frame.get_transformed_size();
        return JSON.stringify({
            answers: this._answers,
            buttons: dialog.buttonLayout.get_children().map(b => b.get_accessible().get_name()),
            role: dialog.accessible_role === Atk.Role.DIALOG,
            name: dialog.get_accessible().get_name(),
            children: dialog.contentLayout.get_n_children(),
            classes: frame.style_class,
            fits: x >= 0 && y >= 0 && x + w <= global.stage.width && y + h <= global.stage.height,
        });
    }

    _crashWindow() {
        return global.get_window_actors().map(a => a.meta_window)
            .find(w => w.title === 'App Closed');
    }

    Focus() {
        Main.activateWindow(this._crashWindow(), global.display.get_current_time_roundtrip());
    }

    Bounds() {
        const win = this._crashWindow();
        const {x, y, width, height} = win.get_frame_rect();
        return JSON.stringify([x, y, width, height]);
    }

    Hide() {
        this._close?.hide();
        this._close = null;
    }

    async CaptureAsync([label], invocation) {
        try {
            if (!/^[a-z-]+$/.test(label))
                throw new Error('Invalid capture label');
            const file = Gio.File.new_for_path(`${GLib.getenv('ERROR_SHOTS')}-${label}.png`);
            const stream = file.create(Gio.FileCreateFlags.NONE, null);
            await new Shell.Screenshot().screenshot(false, stream);
            stream.close(null);
            invocation.return_value(null);
        } catch (error) {
            invocation.return_dbus_error('org.a5os.ErrorsTest.Failed', String(error));
        }
    }

    disable() {
        this.Hide();
        this._probe?.unexport();
    }
}
