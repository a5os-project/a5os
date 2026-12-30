import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {MonitorConstraint} from 'resource:///org/gnome/shell/ui/layout.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const SERVICE = 'com.canonical.Myna.Dictation';
const HELPER = '/usr/lib/a5os/dictation';
const CENTER = Clutter.ActorAlign.CENTER;

export default class Dictation extends Extension {
    enable() {
        const sync = () => {
            if (Main.sessionMode.isLocked || Main.sessionMode.isGreeter || Main.screenShield?.locked)
                this._unwatch();
            else if (!this._watch)
                this._watch = Gio.bus_watch_name_on_connection(Gio.DBus.session, SERVICE,
                    Gio.BusNameWatcherFlags.NONE, (_bus, _name, owner) => this._start(owner),
                    () => this._stop());
        };
        Main.sessionMode.connectObject('updated', sync, this);
        Main.screenShield?.connectObject('locked-changed', sync, this);
        sync();
    }

    _start(owner) {
        this._stop();
        try {
            const child = Gio.Subprocess.new([HELPER, owner],
                Gio.SubprocessFlags.STDIN_PIPE | Gio.SubprocessFlags.STDOUT_PIPE);
            this._child = child;
            const input = new Gio.DataInputStream({base_stream: child.get_stdout_pipe()});
            const read = (stream, result) => {
                try {
                    const [line] = stream.read_line_finish_utf8(result);
                    if (child !== this._child)
                        return;
                    if (line === null) {
                        this._stop();
                        return;
                    }
                    if (line)
                        this._show(...line.split('\t'));
                    else
                        this._hide();
                    input.read_line_async(GLib.PRIORITY_DEFAULT, null, read);
                } catch {
                    if (child === this._child)
                        this._stop();
                }
            };
            input.read_line_async(GLib.PRIORITY_DEFAULT, null, read);
        } catch {
            // A missing helper leaves the publisher's notification fallback intact.
            this._stop();
        }
    }

    _show(icon, label, level) {
        if (!this._overlay) {
            // Shell chrome has no client window, input surface, focus or grab.
            this._overlay = new St.Bin({reactive: false, can_focus: false});
            const monitor = new MonitorConstraint({work_area: true});
            this._overlay.add_constraint(monitor);
            const place = () => {
                const index = Main.layoutManager.focusIndex;
                monitor.index = index >= 0 ? index : Main.layoutManager.primaryIndex;
            };
            place();
            global.display.connectObject('notify::focus-window', place, this._overlay);
            Main.layoutManager.connectObject('monitors-changed', place, this._overlay);

            const box = new St.BoxLayout({
                style_class: 'osd-window a5os-dictation',
                x_align: CENTER, y_align: Clutter.ActorAlign.END, y_expand: true,
            });
            this._icon = new St.Icon({y_align: CENTER});
            this._label = new St.Label({y_align: CENTER, accessible_role: Atk.Role.NOTIFICATION});
            this._meter = new St.BoxLayout({style_class: 'dictation-meter', y_align: CENTER});
            for (let i = 0; i < 7; i++)
                this._meter.add_child(new St.Widget({style: `height: ${6 + i * 2}px`, y_align: CENTER}));
            box.add_child(this._icon);
            box.add_child(this._label);
            box.add_child(this._meter);
            this._overlay.child = box;
            Main.uiGroup.add_child(this._overlay);
        }
        if (this._label.text !== label) {
            this._icon.icon_name = icon;
            this._label.text = label;
            this._label.get_accessible()?.emit('announcement', label);
        }
        this._meter.visible = level !== '-' && St.Settings.get().enable_animations;
        if (this._meter.visible)
            this._meter.get_children().forEach((bar, i) => bar.opacity = i < Number(level) ? 255 : 70);
    }

    _hide() {
        this._overlay?.destroy();
        this._overlay = this._icon = this._label = this._meter = null;
    }

    _stop() {
        this._hide();
        this._child?.get_stdin_pipe().close_async(GLib.PRIORITY_DEFAULT, null, null);
        this._child = null;
    }

    _unwatch() {
        if (this._watch)
            Gio.bus_unwatch_name(this._watch);
        this._watch = null;
        this._stop();
    }

    disable() {
        Main.sessionMode.disconnectObject(this);
        Main.screenShield?.disconnectObject(this);
        this._unwatch();
    }
}
