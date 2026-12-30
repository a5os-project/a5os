// Test-only. Time the compositor paint before collecting state or sending IPC.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

export default class Timing extends Extension {
    enable() {
        this._reported = false;
        global.stage.connectObject('after-paint', (_stage, view) => {
            const now = GLib.get_monotonic_time();
            const focus = global.display.focus_window;
            if (!this._reported) {
                if (!focus?.get_gtk_application_id()?.startsWith('org.a5os.TilingTiming.'))
                    return;
                this._reported = true;
                print(`Tiling accelerated=${global.backend.is_rendering_hardware_accelerated()} ` +
                    `scale=${view.get_scale()} refresh=${view.get_refresh_rate()} ` +
                    `animations=${St.Settings.get().enable_animations}`);
            }
            const widths = {Left: 0, Right: 0};
            let border = false;
            for (const actor of global.get_window_actors()) {
                const w = actor.meta_window;
                if (!actor.mapped || !w.get_gtk_application_id()?.startsWith('org.a5os.TilingTiming.'))
                    continue;
                const frame = w.get_frame_rect();
                if (Math.round(actor.width) === w.get_buffer_rect().width)
                    widths[w.title] = frame.width;
                if (w === focus)
                    border = actor.get_children().some(c => c.style_class === 'a5os-focus-border' &&
                        c.mapped && c.get_paint_opacity() > 0 && Math.round(c.width) === frame.width);
            }
            Gio.DBus.session.emit_signal(null, '/org/a5os/TilingTiming', 'org.a5os.TilingTiming',
                'Paint', new GLib.Variant('(xsiib)', [now, focus?.title ?? '', widths.Left, widths.Right, border]));
        }, this);
    }

    disable() {
        global.stage.disconnectObject(this);
    }
}
