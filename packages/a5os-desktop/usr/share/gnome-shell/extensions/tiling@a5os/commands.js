import Atk from 'gi://Atk';
import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {followContrast} from './indicators.js';
import {nearest} from './layout.js';
import {active, movable, normal, windows} from './windows.js';

const STEPS = new Map([
    [Clutter.KEY_Left, [0, -1]], [Clutter.KEY_Right, [0, 1]],
    [Clutter.KEY_Up, [1, -1]], [Clutter.KEY_Down, [1, 1]],
]);

function resizeHint(w) {
    const {x, y, width, height} = w.get_work_area_current_monitor();
    const label = new St.BoxLayout({
        style_class: 'a5os-snap-label', orientation: Clutter.Orientation.VERTICAL,
        x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
    });
    const title = new St.Label({style_class: 'a5os-snap-title'});
    const hint = new St.Label({
        style_class: 'a5os-snap-detail',
        text: 'Arrows resize   ·   Shift for fine steps\nEnter to keep   ·   Esc to cancel',
    });
    label.add_child(title);
    label.add_child(hint);
    const overlay = new St.Bin({
        x, y, width, height, child: label, reactive: true, can_focus: true,
        style_class: 'a5os-resize-mode', accessible_role: Atk.Role.DIALOG,
    });
    const update = () => {
        const rect = w.get_frame_rect();
        title.text = `Resize   ${rect.width} × ${rect.height}`;
        overlay.accessible_name = title.text + ' ' + hint.text;
    };
    w.connectObject('size-changed', update, overlay);
    update();
    followContrast(overlay);
    Main.uiGroup.add_child(overlay);
    return overlay;
}

export class Commands {
    constructor(tiling, bind) {
        this._tiling = tiling;
        this._pads = new Map();
        bind('resize-mode', w => this._resize(w));
        bind('zoom', w => this._toggleZoom(w));
        bind('scratchpad', w => this._togglePad(w));
        bind('clear-scratchpad', () => this._releasePad(active()));
        for (const dir of ['left', 'right', 'up', 'down'])
            bind('monitor-' + dir, w => this._monitor(w, Meta.DisplayDirection[dir.toUpperCase()]));
    }

    _resize(w) {
        if (this._mode || this._tiling._drag || !movable(w) || w.is_maximized())
            return;
        const overlay = resizeHint(w);
        const cancel = () => this._finishResize(false);
        const finish = () => this._finishResize(true);
        overlay.connect('event', (_actor, event) => {
            if (event.type() === Clutter.EventType.KEY_PRESS) {
                const key = event.get_key_symbol();
                if (key === Clutter.KEY_Escape) {
                    cancel();
                } else if (key === Clutter.KEY_Return || key === Clutter.KEY_KP_Enter) {
                    finish();
                } else if (STEPS.has(key)) {
                    const [axis, sign] = STEPS.get(key);
                    // One undo record for the entire interaction, including key repeats.
                    this._mode.before ??= this._tiling._history.capture();
                    this._tiling._resize(w, axis, sign * (event.has_shift_modifier() ? 5 : 25));
                } else {
                    return Clutter.EVENT_PROPAGATE;
                }
            } else if (event.type() === Clutter.EventType.BUTTON_PRESS ||
                       event.type() === Clutter.EventType.TOUCH_BEGIN) {
                cancel();
            } else {
                return Clutter.EVENT_PROPAGATE;
            }
            return Clutter.EVENT_STOP;
        });
        // Do not block system shortcuts such as locking the session.
        const grab = Main.pushModal(overlay, {actionMode: Shell.ActionMode.POPUP});
        this._mode = {overlay, grab};
        if (grab.is_revoked()) {
            cancel();
            return;
        }
        grab.connectObject('notify::revoked', cancel, overlay);
        w.connectObject('unmanaging', finish, 'workspace-changed', finish, overlay);
        Main.layoutManager.connectObject('monitors-changed', finish, 'system-modal-opened', cancel, overlay);
        Main.sessionMode.connectObject('updated', cancel, overlay);
        global.workspace_manager.connectObject('active-workspace-changed', finish, overlay);
    }

    _finishResize(keep) {
        if (!this._mode)
            return;
        const {grab, overlay, before} = this._mode;
        this._mode = null;
        Main.popModal(grab);
        overlay.destroy();
        if (keep && before)
            this._tiling._history.checkpoint(before);
        else if (before)
            this._tiling._restore(before);
    }

    _tiled(w) {
        const tile = this._tiling._tiles.get(w);
        return tile?.cell && !tile.pop && !tile.away && !tile.parked;
    }

    _monitor(w, direction) {
        if (!normal(w) || w.fullscreen || !w.allows_move())
            return;
        const dest = global.display.get_monitor_neighbor_index(w.get_monitor(), direction);
        if (dest < 0)
            return;
        this._endZoom();
        this._tiling._checkpoint();
        if (this._tiled(w))
            this._tiling._transfer(w, dest);
        else
            w.move_to_monitor(dest);
    }

    // Zoom belongs to the focused tile. Never claim windows the user maximized.
    _toggleZoom(w) {
        if (this._zoom)
            return this._endZoom();
        if (!this._tiled(w) || !movable(w) || !w.can_maximize() || w.get_maximize_flags())
            return;
        const zoom = {w, origin: w.get_frame_rect()};
        this._zoom = zoom;
        w.maximize();
        const release = () => this._endZoom(false);
        w.connectObject('unmanaging', release, 'notify::maximized-horizontally', release,
            'notify::maximized-vertically', release, zoom);
        global.display.connectObject('notify::focus-window', () => {
            for (let focus = global.display.focus_window; focus; focus = focus.get_transient_for()) {
                if (focus === w)
                    return;
            }
            this._endZoom();
        }, zoom);
    }

    _endZoom(restore = true) {
        if (!this._zoom)
            return;
        const {w} = this._zoom;
        w.disconnectObject(this._zoom);
        global.display.disconnectObject(this._zoom);
        this._zoom = null;
        if (restore && w.get_workspace() && w.is_maximized()) {
            // Mutter may restore a stale position after a focus transfer.
            if (this._tiled(w))
                this._tiling._tiles.get(w).refreshOnRestore = true;
            w.unmaximize();
        }
    }

    zoomDirection(w, direction) {
        if (!this._zoom || this._zoom.w !== w)
            return false;
        const peers = windows()
            .filter(p => p !== w && this._tiled(p) && movable(p) &&
                !p.get_maximize_flags() && p.can_maximize())
            .map(p => [p, p.get_frame_rect()]);
        const other = nearest(this._zoom.origin, peers, direction);
        if (other) {
            this._endZoom();
            Main.activateWindow(other);
            this._toggleZoom(other);
        }
        return true;
    }

    // One slot per workspace. Never unminimize a window the user minimized
    // independently, or pull another workspace's window into this one.
    _togglePad(focus) {
        const ws = active();
        let pad = this._pads.get(ws);
        if (!pad) {
            if (!normal(focus) || focus.fullscreen || focus.is_on_all_workspaces() ||
                !focus.can_minimize() || focus.get_workspace() !== ws)
                return;
            pad = this.assignPad(focus, false);
        }
        const {w} = pad;
        if (w !== focus || w.minimized) {
            if (w.minimized)
                w.unminimize();
            Main.activateWindow(w);
        } else if (w.can_minimize()) {
            this._endZoom();
            pad.hidden = true;
            w.minimize();
        }
    }

    assignPad(w, hidden) {
        const ws = w.get_workspace();
        const pad = {w, hidden: hidden && w.minimized};
        this._pads.set(ws, pad);
        // Never unminimize a dying client or carry a pad to a new workspace.
        const forget = () => this._releasePad(ws, false);
        w.connectObject('unmanaging', forget, 'workspace-changed', forget,
            'notify::on-all-workspaces', forget,
            'notify::minimized', () => {
                if (!w.minimized)
                    pad.hidden = false;
            }, pad);
        return pad;
    }

    isHidden(w) {
        const pad = this._pads.get(w.get_workspace());
        return pad?.w === w && pad.hidden && w.minimized;
    }

    _releasePad(ws, restore = true) {
        const pad = this._pads.get(ws);
        if (!pad)
            return;
        this._pads.delete(ws);
        pad.w.disconnectObject(pad);
        if (restore && pad.hidden && pad.w.minimized && pad.w.get_workspace())
            pad.w.unminimize();
    }

    destroy(suspended) {
        this._finishResize(false);
        this._endZoom();
        for (const [ws, {w, hidden}] of this._pads) {
            suspended?.pads.set(w.get_stable_sequence(), {ws, hidden});
            this._releasePad(ws, !suspended);
        }
    }
}
