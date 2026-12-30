// Test-only observer installed in the temporary home on the private bus.
import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {SwitcherPopup} from 'resource:///org/gnome/shell/ui/switcherPopup.js';

export default class Observer extends Extension {
    enable() {
        this._cards = 0;
        Main.uiGroup.connectObject('child-added', (_, popup) => {
            if (!(popup instanceof SwitcherPopup))
                return;
            popup.connect('child-added', (_, list) => {
                list.connect('child-added', (_, row) => {
                    if (row.has_style_class_name('horizon-row'))
                        row.connect('child-added', () => this._cards++);
                });
            });
        }, this);
        global.display.connectObject('notify::focus-window', () => {
            this._focusTime = GLib.get_monotonic_time();
        }, this);
        this._probe = Gio.DBusExportedObject.wrapJSObject(`
            <node><interface name="org.a5os.SwitcherTest">
                <method name="State"><arg type="s" direction="out"/></method>
                <method name="Overlap"><arg type="b" direction="in"/></method>
                <method name="Move"><arg type="s" direction="in"/><arg type="i" direction="in"/><arg type="i" direction="in"/></method>
                <method name="Capture"><arg type="s" direction="in"/></method>
            </interface></node>`, this);
        this._probe.export(Gio.DBus.session, '/org/a5os/SwitcherTest');
    }

    // Release Shift and press Alt+Tab within one frame. Shell runs the shortcut
    // first and delivers the older release afterwards. Alt stays down.
    Overlap(press) {
        this._keyboard ??= global.stage.context.get_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const {PRESSED, RELEASED} = Clutter.KeyState;
        const now = GLib.get_monotonic_time();
        const events = press ? [[-40, Clutter.KEY_Shift_L, PRESSED], [-30, Clutter.KEY_Shift_L, RELEASED],
            [-20, Clutter.KEY_Alt_L, PRESSED], [-10, Clutter.KEY_Tab, PRESSED], [-5, Clutter.KEY_Tab, RELEASED]]
            : [[0, Clutter.KEY_Alt_L, RELEASED]];
        for (const [offset, key, state] of events)
            this._keyboard.notify_keyval(now + offset * 1000, key, state);
    }

    State() {
        const popup = Main.uiGroup.get_children().find(c => c instanceof SwitcherPopup && c.opacity);
        const custom = popup?.has_style_class_name('horizon-popup');
        const list = popup?._switcherList;
        const selected = custom ? list._selected : null;
        const preview = selected?.child.get_first_child().child;
        const rows = custom ? list.get_children().filter(c => c.has_style_class_name('horizon-row')) : [];
        const buttons = rows.flatMap(row => row.get_children());
        const visible = buttons.filter(button => {
            const [x, y] = button.get_transformed_position();
            const [left, top] = list.get_transformed_position();
            return x >= left && x + button.width <= left + list.width &&
                y >= top && y + button.height <= top + list.height;
        });
        return JSON.stringify({
            cards: this._cards,
            pointer: global.get_pointer().slice(0, 2),
            preview: preview?.get_size(),
            source: preview?.source?.get_size(),
            rows: rows.map(row => row.get_n_children()),
            position: list?._position?.visible ? list._position.text : null,
            previewWidth: selected?.child.get_first_child().width,
            captionHeight: selected?.child.get_last_child().height,
            focusTime: this._focusTime,
            app: selected?.get_accessible().get_description(),
            ellipsized: selected?.label_actor.clutter_text.get_layout().is_ellipsized(),
            highlighted: buttons.filter(button =>
                button.has_style_pseudo_class('selected')).map(button => button.label_actor.text),
            visible: visible.map(button => button.label_actor.text),
            previews: visible.filter(button => button.child.get_first_child().child).length,
            loaded: buttons.filter(button => button.child.get_first_child().child).length,
            focus: global.display.focus_window?.title,
            monitor: global.display.focus_window?.get_monitor(),
            windows: global.display.get_tab_list(Meta.TabList.NORMAL, null).map(w => w.title),
            popup: popup ? (custom ? 'Horizon' : 'GNOME') : null,
            titles: custom ? popup._items.map(w => w.title) : [],
            selected: custom ? popup._items[popup._selectedIndex]?.title : null,
            accessible: buttons.filter(button =>
                button.get_accessible().ref_state_set().contains_state(Atk.StateType.SELECTED))
                .map(button => button.get_accessible().get_name()),
            bounds: list ? [...list.get_transformed_position(), ...list.get_transformed_size()] : [],
            blurred: !!popup?._backdrop,
            light: popup?.has_style_class_name('light'),
            contrast: popup?.has_style_class_name('high-contrast'),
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
        Main.uiGroup.disconnectObject(this);
        global.display.disconnectObject(this);
        this._probe.unexport();
    }
}
