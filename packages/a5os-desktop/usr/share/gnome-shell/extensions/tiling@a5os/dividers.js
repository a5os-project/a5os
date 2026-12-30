import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {resizeEdge} from './layout.js';
import {active, movable, tileHidden} from './windows.js';

// Keep hit areas in the window stack. A floating client above a split must
// continue to receive clicks even where it covers the gap.
export class Dividers {
    constructor(owner) {
        this.owner = owner;
        this._handles = new Set();
        global.workspace_manager.connectObject('active-workspace-changed', () => {
            this.cancel();
            this.queue();
        }, this);
        Main.overview.connectObject('showing', () => this.cancel(), this);
        Main.layoutManager.connectObject('system-modal-opened', () => this.cancel(), this);
        global.display.connectObject('restacked', () => this.queue(), this);
    }

    queue() {
        if (this._later || this._drag || !this.owner ||
            (!this._handles.size && this.owner._tiles.size < 2))
            return;
        this._later = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._later = 0;
            if (!this._drag)
                this._rebuild();
            return false;
        });
    }

    _clear() {
        for (const handle of this._handles)
            handle.destroy();
        this._handles.clear();
    }

    _rebuild() {
        this._clear();
        const owner = this.owner;
        if (!owner._gap || owner._drag || owner._groups.mode() === 'monocle')
            return;
        for (const {index} of Main.layoutManager.monitors) {
            const members = owner._groups.members(active(), index);
            const visible = members.filter(([w, t]) => !tileHidden(w) && movable(w) && !t.pseudo);
            // The higher client's input region may extend into the gap.
            const stack = new Map(global.display.sort_windows_by_stacking(visible.map(([w]) => w))
                .map((w, index) => [w, index]));
            for (const [w, tile] of visible) {
                const a = w.get_frame_rect();
                for (const [other, peer] of visible) {
                    if (w === other)
                        continue;
                    for (const axis of [0, 1]) {
                        if (tile.cell[axis + 2] !== peer.cell[axis])
                            continue;
                        const b = other.get_frame_rect();
                        const start = axis ? Math.max(a.x, b.x) : Math.max(a.y, b.y);
                        const end = axis ? Math.min(a.x + a.width, b.x + b.width)
                            : Math.min(a.y + a.height, b.y + b.height);
                        const edge = axis ? a.y + a.height : a.x + a.width;
                        const gap = (axis ? b.y : b.x) - edge;
                        if (end > start && gap === owner._gap)
                            this._add(w, stack.get(w) > stack.get(other) ? w : other,
                                axis, edge, start, end - start, gap);
                    }
                }
            }
        }
    }

    _add(w, parent, axis, edge, start, length, gap) {
        const actor = parent.get_compositor_private();
        if (!actor)
            return;
        const buffer = parent.get_buffer_rect();
        const thickness = Math.min(8, gap);
        const pos = edge + Math.floor((gap - thickness) / 2);
        const handle = new St.Widget({
            style_class: 'a5os-divider', reactive: true, track_hover: true,
            cursor_type: axis ? Clutter.CursorType.NS_RESIZE : Clutter.CursorType.EW_RESIZE,
            x: (axis ? start : pos) - buffer.x, y: (axis ? pos : start) - buffer.y,
            width: axis ? length : thickness, height: axis ? thickness : length,
        });
        actor.add_child(handle);
        this._handles.add(handle);
        handle.connect('destroy', () => {
            this._handles.delete(handle);
            if (this._drag?.handle === handle)
                this.cancel();
        });
        handle.connect('button-press-event', (_, event) => {
            if (event.get_button() !== Clutter.BUTTON_PRIMARY || this._drag || this.owner._drag ||
                Main.actionMode !== Shell.ActionMode.NORMAL || Main.overview.visible)
                return Clutter.EVENT_PROPAGATE;
            const grab = Main.pushModal(handle, {actionMode: Shell.ActionMode.POPUP});
            if (grab.is_revoked()) {
                Main.popModal(grab);
                return Clutter.EVENT_STOP;
            }
            const entries = this.owner._entries(w);
            const area = w.get_work_area_current_monitor();
            handle.add_style_pseudo_class('active');
            this._drag = {handle, grab, entries, axis, fixed: parent === w, origin: event.get_coords()[axis],
                span: (axis ? area.height : area.width) - gap, gap};
            handle.connectObject('event', (_stage, e) => this._event(e), this);
            return Clutter.EVENT_STOP;
        });
    }

    _event(event) {
        const {axis, origin} = this._drag;
        switch (event.type()) {
        case Clutter.EventType.MOTION:
            this._drag.delta = event.get_coords()[axis] - origin;
            this._drag.later ??= global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
                this._drag.later = null;
                this._move();
                return false;
            });
            break;
        case Clutter.EventType.BUTTON_RELEASE:
            if (event.get_button() === Clutter.BUTTON_PRIMARY) {
                this._drag.delta = event.get_coords()[axis] - origin;
                this._move();
                this._finish(true);
            }
            break;
        case Clutter.EventType.KEY_PRESS:
            if (event.get_key_symbol() === Clutter.KEY_Escape)
                this.cancel();
            break;
        default:
            return Clutter.EVENT_PROPAGATE;
        }
        return Clutter.EVENT_STOP;
    }

    _move() {
        const drag = this._drag;
        const {axis, delta, entries, span, gap} = drag;
        if (delta === (drag.applied ?? 0))
            return;
        const changes = delta === 0 ? entries : resizeEdge(entries, axis, delta, span, false);
        if (!changes.length)
            return;
        drag.snapshot ??= this.owner._history.capture();
        if (this.owner._apply(changes, gap, axis ? 'height' : 'width')) {
            drag.applied = delta;
            if (drag.fixed)
                drag.handle[axis ? 'translation_y' : 'translation_x'] = delta;
        }
    }

    cancel() {
        if (this._drag?.snapshot)
            this.owner._restore(this._drag.snapshot);
        this._finish();
    }

    _finish(keep = false) {
        const drag = this._drag;
        if (!drag)
            return;
        this._drag = null;
        if (keep && drag.applied)
            this.owner._history.checkpoint(drag.snapshot);
        if (drag.later)
            global.compositor.get_laters().remove(drag.later);
        drag.handle.disconnectObject(this);
        Main.popModal(drag.grab);
        this.queue();
    }

    destroy() {
        this.cancel();
        if (this._later)
            global.compositor.get_laters().remove(this._later);
        global.workspace_manager.disconnectObject(this);
        Main.overview.disconnectObject(this);
        Main.layoutManager.disconnectObject(this);
        global.display.disconnectObject(this);
        this._clear();
        this.owner = null;
    }
}
