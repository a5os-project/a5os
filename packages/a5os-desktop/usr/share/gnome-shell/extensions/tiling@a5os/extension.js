import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {FULL, detach, fit, frame, layout, nearest, resize, snap, split} from './layout.js';

const EXCLUDED = new Set(['org.a5os.QuickTerminal', 'org.a5os.Dock', 'io.github.lumen.Launcher']);

function normal(w) {
    return w && w.get_window_type() === Meta.WindowType.NORMAL && !w.skip_taskbar &&
        !w.get_transient_for() && !EXCLUDED.has(w.get_wm_class()) &&
        !EXCLUDED.has(w.get_gtk_application_id());
}

function movable(w) {
    return normal(w) && !w.fullscreen && w.allows_move() && w.allows_resize();
}

function fits(w, rect) {
    const [width, height] = w.get_min_size();
    return rect.width >= Math.max(1, width) && rect.height >= Math.max(1, height);
}

function move(w, rect) {
    if (w.is_maximized())
        w.unmaximize();
    w.move_resize_frame(true, rect.x, rect.y, rect.width, rect.height);
}

function pointer(sprite) {
    const coords = sprite?.get_coords();
    const [x, y] = coords ? [coords.x, coords.y] : global.get_pointer();
    const monitor = Main.layoutManager.monitors.find(m =>
        x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height);
    return {x, y, monitor: monitor?.index};
}

function active() {
    return global.workspace_manager.get_active_workspace();
}

function windows() {
    return global.display.get_tab_list(Meta.TabList.NORMAL, active())
        .filter(w => !w.minimized && normal(w));
}

function followContrast(actor) {
    const settings = St.Settings.get();
    const sync = () => {
        if (settings.high_contrast)
            actor.add_style_pseudo_class('high-contrast');
        else
            actor.remove_style_pseudo_class('high-contrast');
    };
    settings.connectObject('notify::high-contrast', sync, actor);
    sync();
}

export default class Tiling extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._tiles = new Map();
        this._columns = new WeakSet();
        this._bindings = [];
        const bind = (key, action, repeat = false) => {
            const name = 'a5os-' + key;
            const flags = repeat ? Meta.KeyBindingFlags.NONE : Meta.KeyBindingFlags.IGNORE_AUTOREPEAT;
            Main.wm.addKeybinding(name, this._settings, flags, Shell.ActionMode.NORMAL,
                () => action(global.display.focus_window));
            this._bindings.push(name);
        };
        for (const dir of ['left', 'right', 'up', 'down']) {
            bind('focus-' + dir, w => this._direction(w, dir, false));
            bind('swap-' + dir, w => this._direction(w, dir, true));
        }
        bind('split', w => this._split(w));
        bind('layout', () => this._layout());
        bind('floating', w => this._float(w));
        bind('pseudo', w => this._pseudo(w));
        bind('pop', w => this._pop(w));
        bind('gaps', () => this._settings.set_boolean('gaps-enabled',
            !this._settings.get_boolean('gaps-enabled')));
        bind('narrower', w => this._resize(w, 0, -100), true);
        bind('wider', w => this._resize(w, 0, 100), true);
        bind('shorter', w => this._resize(w, 1, -100), true);
        bind('taller', w => this._resize(w, 1, 100), true);

        const refresh = () => this._refresh();
        this._settings.connectObject('changed::gaps-enabled', refresh, 'changed::gap-size', refresh, this);
        global.display.connectObject(
            'notify::focus-window', () => this._focusBorder(),
            'workareas-changed', refresh,
            'grab-op-begin', (_, w, op, sprite) => this._begin(w, op, sprite),
            'grab-op-end', (_, w) => this._end(w), this);
        this._focusBorder();
    }

    disable() {
        this._cancel();
        for (const name of this._bindings)
            Main.wm.removeKeybinding(name);
        global.display.disconnectObject(this);
        this._border?.destroy();
        this._settings.disconnectObject(this);
        for (const w of this._tiles.keys()) {
            const tile = this._forget(w);
            if (movable(w) && !w.is_maximized() && w.get_monitor() >= 0)
                move(w, fit(tile.saved, w.get_work_area_current_monitor(), tile.monitor !== w.get_monitor()));
        }
        this._settings = null;
    }

    _focusBorder() {
        this._border?.destroy();
        const w = global.display.focus_window;
        const actor = normal(w) && w.get_compositor_private();
        if (!actor)
            return;

        // Stay in the window's stacking order and inherit its movement and animations.
        const border = new St.Widget({style_class: 'a5os-focus-border', reactive: false});
        this._border = border;
        border.connect('destroy', () => this._border = null);
        actor.add_child(border);
        followContrast(border);
        const sync = () => {
            border.visible = !w.fullscreen && !w.minimized;
            if (!border.visible)
                return;
            // Client-side shadows occupy the space between the buffer and frame.
            const frame = w.get_frame_rect();
            const buffer = w.get_buffer_rect();
            border.set_position(frame.x - buffer.x, frame.y - buffer.y);
            border.set_size(frame.width, frame.height);
            if (w.is_maximized() || buffer.width === frame.width)
                border.add_style_pseudo_class('square');
            else
                border.remove_style_pseudo_class('square');
        };
        w.connectObject('size-changed', sync, 'notify::fullscreen', sync,
            'notify::minimized', sync, 'unmanaged', () => border.destroy(), border);
        sync();
    }

    get _gap() {
        return this._settings.get_boolean('gaps-enabled') ? this._settings.get_int('gap-size') : 0;
    }

    _track(w, saved, monitor) {
        if (!this._tiles.has(w)) {
            this._tiles.set(w, {saved: saved ?? w.get_frame_rect(), monitor: monitor ?? w.get_monitor()});
            w.connectObject('unmanaged', () => {
                w.disconnectObject(this);
                this._tiles.delete(w);
            }, this);
        }
        return this._tiles.get(w);
    }

    _forget(w) {
        const tile = this._tiles.get(w);
        if (tile?.pinned)
            w.unstick();
        w.disconnectObject(this);
        this._tiles.delete(w);
        return tile;
    }

    _place(w, cell, monitor = w.get_monitor(), rect = null) {
        const tile = this._track(w);
        if (tile.pinned) {
            w.unstick();
            tile.pinned = false;
        }
        tile.pop = false;
        tile.cell = cell;
        if (monitor !== w.get_monitor())
            w.move_to_monitor(monitor);
        rect ??= frame(cell, w.get_work_area_for_monitor(monitor), this._gap);
        move(w, tile.pseudo ? fit(tile.saved, rect, true) : rect);
    }

    // Reject a split as a unit if a client cannot shrink to fit its slot.
    _apply(entries, gap = this._gap, resizeDimension = null) {
        const placements = [];
        for (const [w, cell] of entries) {
            const monitor = w.get_monitor();
            const rect = frame(cell, w.get_work_area_for_monitor(monitor), gap);
            if ((resizeDimension && rect[resizeDimension] < 100) || !fits(w, rect))
                return;
            placements.push({w, cell, monitor, rect});
        }
        for (const {w, cell, monitor, rect} of placements)
            this._place(w, cell, monitor, rect);
    }

    _refresh() {
        if (this._drag?.moving) {
            this._drag.target = null;
            this._preview();
        }
        const groups = new Map();
        for (const [w, tile] of this._tiles) {
            const monitor = w.get_monitor();
            if (tile.pop || w === this._drag?.w || monitor < 0 || w.fullscreen || w.is_maximized())
                continue;
            const key = `${w.get_workspace().index()}:${monitor}`;
            if (!groups.has(key))
                groups.set(key, []);
            groups.get(key).push([w, tile.cell]);
        }
        for (const entries of groups.values())
            this._apply(entries);
    }

    _group(w, monitor = w.get_monitor()) {
        return windows().filter(other => other !== w && other.get_monitor() === monitor &&
            movable(other) && !this._tiles.get(other)?.pop);
    }

    _float(w) {
        if (!movable(w))
            return;
        const tile = this._forget(w);
        if (tile) {
            move(w, fit(tile.saved, w.get_work_area_current_monitor(), tile.monitor !== w.get_monitor()));
            return;
        }
        const peers = this._group(w).filter(other => this._tiles.has(other));
        if (!peers.length)
            this._place(w, FULL);
        else
            this._arrange([...peers, w]);
    }

    _pseudo(w) {
        if (!movable(w))
            return;
        if (!this._tiles.has(w))
            this._float(w);
        const tile = this._tiles.get(w);
        if (!tile)
            return;
        tile.pseudo = !tile.pseudo;
        this._place(w, tile.cell ?? FULL);
    }

    _pop(w) {
        if (!movable(w))
            return;
        const tile = this._track(w);
        if (tile.pop) {
            if (tile.cell)
                this._place(w, tile.cell);
            else
                this._float(w);
            return;
        }
        tile.pop = true;
        tile.pinned = !w.is_on_all_workspaces();
        if (tile.pinned)
            w.stick();
        move(w, fit({width: 1300, height: 900}, w.get_work_area_current_monitor(), true));
        w.raise();
    }

    _arrange(group, toggle = false) {
        const cells = layout(group.length, this._columns.has(active()), toggle);
        this._apply(cells.map((cell, i) => [group[i], cell]));
    }

    _layout() {
        if (this._columns.has(active()))
            this._columns.delete(active());
        else
            this._columns.add(active());
        for (const {index} of Main.layoutManager.monitors) {
            const group = this._group(null, index)
                .sort((a, b) => a.get_stable_sequence() - b.get_stable_sequence());
            this._arrange(group, true);
        }
    }

    _split(w) {
        if (!movable(w))
            return;
        const peers = this._group(w);
        const tiled = peers.filter(p => this._tiles.has(p));
        const group = [w, ...(tiled.length ? tiled : peers.slice(0, 1))];
        const entries = group.map(p => [p, this._tiles.get(p)?.cell]);
        this._apply(split(entries, this._columns.has(active())));
    }

    _direction(w, direction, swap) {
        if (!normal(w))
            return;
        const other = nearest(w.get_frame_rect(), windows().filter(p => p !== w)
            .map(p => [p, p.get_frame_rect()]), direction);
        if (!other)
            return;
        if (!swap) {
            Main.activateWindow(other);
            return;
        }
        if (!movable(w) || !movable(other))
            return;
        const slots = [other, w].map(p => ({
            cell: this._tiles.get(p)?.cell, monitor: p.get_monitor(), rect: p.get_frame_rect(),
        }));
        if ([w, other].some((p, i) => !fits(p, slots[i].rect)))
            return;
        [w, other].forEach((p, i) => {
            const {cell, monitor, rect} = slots[i];
            if (cell)
                this._place(p, cell, monitor);
            else {
                this._forget(p);
                move(p, rect);
            }
        });
    }

    _resize(w, axis, delta) {
        if (!movable(w))
            return;
        const area = w.get_work_area_current_monitor();
        const size = axis ? 'height' : 'width';
        const tile = this._tiles.get(w);
        const cell = tile?.pop ? null : tile?.cell;
        if (!cell) {
            const rect = w.get_frame_rect();
            rect[size] = Math.max(100, rect[size] + delta);
            move(w, fit(rect, area));
            return;
        }
        const gap = this._gap;
        const entries = [[w, cell]];
        // Only tracked tiles can share this divider. Avoid traversing the
        // workspace's floating windows on every repeated resize key.
        if (cell[axis] > 0 || cell[axis + 2] < 1) {
            const monitor = w.get_monitor();
            const workspace = active();
            for (const [peer, other] of this._tiles) {
                if (peer !== w && !other.pop && other.cell && peer.get_monitor() === monitor &&
                    peer.located_on_workspace(workspace) && !peer.minimized && movable(peer))
                    entries.push([peer, other.cell]);
            }
        }
        this._apply(resize(entries, axis, delta, area[size] - gap), gap, size);
    }

    _begin(w, op, sprite) {
        if (!movable(w))
            return;
        const moving = op === Meta.GrabOp.MOVING || op === Meta.GrabOp.MOVING_UNCONSTRAINED;
        if (!moving && !this._tiles.has(w))
            return;
        this._drag = {w, sprite, moving, start: w.get_frame_rect(), monitor: w.get_monitor()};
        w.connectObject('unmanaged', () => this._cancel(), this._drag);
        if (moving)
            w.connectObject('position-changed', () => this._preview(), this._drag);
    }

    _target({x, y, monitor}) {
        if (monitor === undefined)
            return null;
        const {w} = this._drag;
        const area = w.get_work_area_for_monitor(monitor);
        // Avoid inspecting other clients during normal motion in the interior.
        const target = snap(x, y, area, () => [...this._tiles]
            .filter(([p, t]) => p !== w && !t.pop && p.get_monitor() === monitor &&
                p.located_on_workspace(active()) && !p.minimized && !p.fullscreen && !p.is_maximized())
            .map(([, t]) => t.cell));
        const rect = target && frame(target.cell, area, this._gap);
        return rect && fits(w, rect) ? {...target, monitor, rect} : null;
    }

    _preview() {
        const target = this._target(pointer(this._drag.sprite));
        const previous = this._drag.target;
        this._drag.target = target;
        if (!target) {
            this._overlay?.hide();
            return;
        }
        const {rect, title} = target;
        if (previous?.monitor === target.monitor && previous.title === title &&
            target.cell.every((v, i) => v === previous.cell[i]))
            return;
        if (!this._overlay) {
            const label = new St.BoxLayout({
                style_class: 'a5os-snap-label',
                orientation: Clutter.Orientation.VERTICAL,
                x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
            });
            label.add_child(new St.Label({style_class: 'a5os-snap-title'}));
            label.add_child(new St.Label({style_class: 'a5os-snap-detail'}));
            this._overlay = new St.Bin({style_class: 'a5os-snap', child: label});
            followContrast(this._overlay);
            Main.uiGroup.add_child(this._overlay);
        }
        const size = `${rect.width} × ${rect.height}`;
        const label = this._overlay.child;
        label.get_first_child().text = title;
        label.get_last_child().text = `${size}   ·   Esc to cancel`;
        this._overlay.accessible_name = `${title}   ·   ${size}`;
        this._overlay.set_position(rect.x, rect.y);
        this._overlay.set_size(rect.width, rect.height);
        this._overlay.show();
    }

    _end(w) {
        if (w !== this._drag?.w)
            return;
        const {start, monitor, moving, sprite} = this._drag;
        const rect = w.get_frame_rect();
        if (rect.x === start.x && rect.y === start.y &&
            rect.width === start.width && rect.height === start.height) {
            this._cancel();
            return;
        }
        // Mutter consumes Escape before stage capture. On Wayland a client
        // may still have the last interactive resize when the grab ends.
        const event = Clutter.get_current_event();
        if (event?.type() === Clutter.EventType.TOUCH_CANCEL ||
            (event?.type() === Clutter.EventType.KEY_PRESS && event.get_key_symbol() === Clutter.KEY_Escape)) {
            this._cancel();
            if (this._tiles.has(w) && movable(w))
                move(w, start);
            return;
        }
        // The last motion can reach a new monitor before Mutter moves the frame.
        const point = moving && pointer(sprite);
        const target = moving && this._target(point);
        this._cancel();
        if (!target && this._tiles.get(w)?.pop)
            return;
        if (!moving) {
            // A committed manual resize establishes a new floating rectangle.
            this._forget(w);
            return;
        }
        if (target) {
            const tile = this._track(w, start, monitor);
            tile.pseudo = false;
            this._place(w, target.cell, target.monitor);
        } else if (this._tiles.has(w)) {
            const {saved} = this._forget(w);
            const destination = point.monitor ?? w.get_monitor();
            const area = w.get_work_area_for_monitor(destination);
            if (destination !== w.get_monitor())
                w.move_to_monitor(destination);
            move(w, detach(rect, saved, area, point.x, point.y));
        }
    }

    _cancel() {
        if (!this._drag)
            return;
        this._drag.w.disconnectObject(this._drag);
        this._drag = null;
        this._overlay?.destroy();
        this._overlay = null;
    }
}
