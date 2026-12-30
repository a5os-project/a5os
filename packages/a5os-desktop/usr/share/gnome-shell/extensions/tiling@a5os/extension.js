import Clutter from 'gi://Clutter';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {ExtensionState} from 'resource:///org/gnome/shell/misc/extensionUtils.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {focusBorder, showPreview, snapPreview} from './indicators.js';
import {detach, disjoint, fit, frame, FULL, nearest, resize, snap, split} from './layout.js';
import {active, displays, fits, movable, move, normal, pointer, tileHidden, windows} from './windows.js';
import {Groups} from './groups.js';
import {History} from './history.js';
import {Dividers} from './dividers.js';
import {Commands} from './commands.js';

export default class Tiling extends Extension {
    enable() {
        this._settings = this.getSettings();
        this._tiles = new Map();
        this._displays = displays();
        const saved = this._suspended;
        this._suspended = null;
        this._history = saved?.history ?? new History(this);
        this._dividers = new Dividers(this);
        this._groups = new Groups(this, saved?.groups);
        this._bindings = [];
        const bind = (key, action, repeat = false) => {
            const name = 'a5os-' + key;
            const flags = repeat ? Meta.KeyBindingFlags.NONE : Meta.KeyBindingFlags.IGNORE_AUTOREPEAT;
            Main.wm.addKeybinding(name, this._settings, flags, Shell.ActionMode.NORMAL,
                (_display, _window, event) => action(global.display.focus_window, event));
            this._bindings.push(name);
        };
        const change = (key, action, repeat) => bind(key, (w, event) => {
            if (!(event?.get_flags() & Clutter.EventFlags.FLAG_REPEATED))
                this._checkpoint();
            action(w);
        }, repeat);
        for (const dir of ['left', 'right', 'up', 'down']) {
            bind('focus-' + dir, w => this._direction(w, dir, false));
            change('swap-' + dir, w => this._direction(w, dir, true), true);
        }
        change('split', w => this._split(w));
        change('layout', () => this._groups.cycle(false));
        change('cycle-layout', () => this._groups.cycle(true));
        bind('undo', () => this._history.undo());
        change('floating', w => this._float(w));
        change('pseudo', w => this._pseudo(w));
        change('pop', w => this._pop(w));
        bind('gaps', () => this._settings.set_boolean('gaps-enabled',
            !this._settings.get_boolean('gaps-enabled')));
        change('narrower', w => this._resize(w, 0, -100), true);
        change('wider', w => this._resize(w, 0, 100), true);
        change('shorter', w => this._resize(w, 1, -100), true);
        change('taller', w => this._resize(w, 1, 100), true);

        this._commands = new Commands(this, bind);
        if (saved)
            this._resume(saved);
        const refresh = () => this._refresh();
        const focus = () => this._focusBorder();
        this._settings.connectObject('changed::gaps-enabled', refresh, 'changed::gap-size', refresh,
            'changed::smart-gaps', refresh, 'changed::show-dimensions', refresh,
            'changed::border-width', focus, 'changed::border-maximized', focus, this);
        Main.layoutManager.connectObject('monitors-changed', () => this._monitorsChanged(), this);
        global.display.connectObject(
            'notify::focus-window', () => this._focusBorder(),
            'workareas-changed', refresh,
            'grab-op-begin', (_, w, op, sprite) => this._begin(w, op, sprite),
            'grab-op-end', (_, w) => this._end(w), this);
        this._focusBorder();
    }

    _resume(saved) {
        for (const w of windows(null, true)) {
            const id = w.get_stable_sequence();
            const pad = saved.pads.get(id);
            if (pad && pad.ws === w.get_workspace() && !w.is_on_all_workspaces())
                this._commands.assignPad(w, pad.hidden);
            const entry = saved.tiles.get(id);
            if (!entry || !w.get_workspace() || w.get_monitor() < 0)
                continue;
            if (entry.ws !== w.get_workspace() && !entry.tile.pop) {
                if (entry.tile.parked)
                    w.unminimize();
                continue;
            }
            const {tile} = entry;
            Object.assign(this._track(w, tile.saved, tile.monitor), tile);
            saved.tiles.delete(id);
        }
        // The display configuration and the set of clients can change while locked.
        if (saved.displays.size !== this._displays.size ||
            [...saved.displays].some(([i, id]) => this._displays.get(i) !== id))
            this._monitorsChanged();
        else
            this._refresh();
        for (const {ws, monitor, tile} of saved.tiles.values()) {
            this._history.clear(ws);
            if (this._displays.get(monitor) === tile.connector)
                this._groups.close(tile, ws, monitor);
        }
    }

    disable() {
        // Shell pauses the user session at lock and briefly disables later
        // extensions when an earlier one changes. Remove every hook and actor
        // in both cases, leaving the actual windows and user pins in place.
        const pause = Main.sessionMode.isLocked ||
            Main.extensionManager.lookup(this.uuid)?.state === ExtensionState.ACTIVE;
        this._cancel();
        this._dividers.cancel();
        if (pause)
            this._suspended = {tiles: new Map(), pads: new Map(), history: this._history,
                groups: this._groups.suspend(), displays: this._displays};
        this._commands.destroy(this._suspended);
        this._dividers.destroy();
        this._groups.destroy();
        Main.layoutManager.disconnectObject(this);
        for (const name of this._bindings)
            Main.wm.removeKeybinding(name);
        global.display.disconnectObject(this);
        this._border?.destroy();
        this._settings.disconnectObject(this);
        for (const w of this._tiles.keys()) {
            if (pause) {
                this._suspended.tiles.set(w.get_stable_sequence(),
                    {ws: w.get_workspace(), monitor: w.get_monitor(), tile: this._tiles.get(w)});
                w.disconnectObject(this);
                continue;
            }
            const tile = this._forget(w);
            if (movable(w) && !w.is_maximized() && w.get_monitor() >= 0)
                move(w, fit(tile.saved, w.get_work_area_current_monitor(), tile.monitor !== w.get_monitor()));
        }
        this._tiles.clear();
        this._settings = null;
    }

    _focusBorder() {
        this._border?.destroy();
        const w = global.display.focus_window;
        this._border = normal(w) ? focusBorder(w, this._settings) : null;
        this._border?.connect('destroy', () => this._border = null);
    }

    get _gap() {
        return this._settings.get_boolean('gaps-enabled') ? this._settings.get_int('gap-size') : 0;
    }

    _frame(cell, area, gap = this._gap) {
        const full = cell.every((v, i) => v === FULL[i]);
        return frame(cell, area, full && this._settings.get_boolean('smart-gaps') ? 0 : gap);
    }

    _checkpoint() {
        return this._history.checkpoint();
    }

    _restore(snapshot) {
        return this._history.restore(snapshot);
    }

    _track(w, saved, monitor) {
        if (this._tiles.has(w))
            return this._tiles.get(w);
        const tile = {saved: saved ?? w.get_frame_rect(), monitor: monitor ?? w.get_monitor()};
        tile.connector = this._displays.get(w.get_monitor());
        this._tiles.set(w, tile);
        // Mutter restores the old frame even if gaps, dividers or the work
        // area changed. Recompute just that tile when it returns.
        const resume = () => {
            this._dividers.queue();
            if (!w.get_workspace() || tile.away || w.get_monitor() < 0)
                return;
            if (tile.parked)
                this._groups.reveal(w);
            else if (tile.refreshOnRestore && !tileHidden(w) && movable(w))
                this._apply([[w, tile.cell]]);
        };
        w.connectObject('notify::minimized', resume, 'notify::fullscreen', resume,
            'notify::maximized-horizontally', resume, 'notify::maximized-vertically', resume,
            'size-changed', () => this._dividers.queue(),
            'unmanaging', () => {
                this._dividers.cancel();
                w.disconnectObject(this);
                this._tiles.delete(w);
                this._history.clear(w.get_workspace());
                this._groups.close(tile, w.get_workspace(), w.get_monitor());
                this._dividers.queue();
            }, this);
        return tile;
    }

    _forget(w) {
        const tile = this._tiles.get(w);
        w.disconnectObject(this);
        this._tiles.delete(w);
        if (tile?.pinned)
            w.unstick();
        if (tile?.parked && w.minimized)
            w.unminimize();
        this._dividers.queue();
        return tile;
    }

    _place(w, cell, monitor, rect) {
        const tile = this._track(w);
        if (tile.pinned) {
            w.unstick();
            tile.pinned = false;
        }
        tile.pop = false;
        tile.cover = tile.cover && cell === tile.cell;
        tile.away = false;
        tile.connector = this._displays.get(monitor);
        if (tile.parked) {
            tile.parked = false;
            w.unminimize();
        }
        tile.refreshOnRestore = false;
        tile.cell = cell;
        if (monitor !== w.get_monitor())
            w.move_to_monitor(monitor);
        move(w, tile.pseudo ? fit(tile.saved, rect, true) : rect);
        this._dividers.queue();
    }

    // Reject a split as a unit if a client cannot shrink to fit its slot.
    _apply(entries, gap = this._gap, resizeDimension = null, destination = null) {
        const placements = this._placements(entries, destination, gap, resizeDimension);
        if (!placements)
            return false;
        this._commit(placements, resizeDimension);
        return true;
    }

    _placements(entries, destination, gap = this._gap, resizeDimension = null) {
        const placements = [];
        for (const [w, cell] of entries) {
            const monitor = destination ?? w.get_monitor();
            const rect = this._frame(cell, w.get_work_area_for_monitor(monitor), gap);
            if ((resizeDimension && rect[resizeDimension] < 100) || !fits(w, rect))
                return null;
            placements.push({w, cell, monitor, rect});
        }
        return placements;
    }

    _commit(placements, resizeDimension = null) {
        for (const {w, cell, monitor, rect} of placements) {
            // A divider still bounds hidden neighbors. Update their cells
            // without moving their live windows or bringing them forward.
            const tile = this._tiles.get(w);
            if (tile && !tile.parked && (w.minimized || w.fullscreen ||
                (resizeDimension && w !== placements[0].w && w.is_maximized()))) {
                tile.cell = cell;
                tile.refreshOnRestore = true;
            } else {
                this._place(w, cell, monitor, rect);
            }
        }
    }

    _monitorsChanged() {
        this._cancel();
        this._dividers.cancel();
        this._history = new History(this);
        this._displays = displays();
        const scrolling = new Map();
        for (const [w, tile] of this._tiles) {
            if (tile.pop || !w.get_workspace())
                continue;
            const target = [...this._displays].find(([, id]) => id === tile.connector)?.[0];
            // Keep a disconnected display's cut separate from the surviving
            // layout. Explicitly retiling this window adopts its new display.
            tile.away = target === undefined;
            if (tile.away) {
                if (tile.parked) {
                    tile.offscreen = true;
                    tile.parked = false;
                    w.unminimize();
                }
                if (!tileHidden(w) && movable(w) && w.get_monitor() >= 0)
                    move(w, fit(tile.saved, w.get_work_area_current_monitor(), true));
            } else {
                if (w.get_monitor() !== target)
                    w.move_to_monitor(target);
                const ws = w.get_workspace();
                if (this._groups.mode(ws) === 'scrolling')
                    scrolling.set(`${ws.index()}:${target}`, [ws, target]);
            }
        }
        for (const [ws, monitor] of scrolling.values())
            this._groups.reflow(ws, monitor);
        this._refresh();
    }

    _refresh() {
        this._dividers.cancel();
        this._dividers.queue();
        if (this._drag?.moving) {
            this._drag.target = null;
            this._preview();
        }
        const groups = new Map();
        for (const [w, tile] of this._tiles) {
            const monitor = w.get_monitor();
            if (!w.get_workspace() || tile.pop || tile.away || tile.parked || w === this._drag?.w || monitor < 0 ||
                this._displays.get(monitor) !== tile.connector)
                continue;
            if (tileHidden(w)) {
                tile.refreshOnRestore = true;
                continue;
            }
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
            if (this._groups.auto(w.get_workspace()))
                this._groups.close(tile, w.get_workspace(), w.get_monitor());
            return;
        }
        this._join(w);
    }

    _join(w) {
        if (this._groups.auto(w.get_workspace()) || this._groups.hasVacancy(w) ||
            this._groups.mode() === 'scrolling')
            return this._groups.join(w);
        const peers = this._group(w).filter(other => this._tiles.has(other));
        return this._groups.arrange([...peers, w], this._groups.mode());
    }

    _pseudo(w) {
        if (!movable(w))
            return;
        // A pop-out from a floating window has a saved frame but no tile yet.
        if (!this._tiles.get(w)?.cell)
            this._join(w);
        const tile = this._tiles.get(w);
        if (!tile?.cell)
            return;
        const previous = tile.pseudo;
        tile.pseudo = !previous;
        if (!this._apply([[w, tile.cell]]))
            tile.pseudo = previous;
    }

    _pop(w) {
        if (!movable(w)) {
            // A client can become fixed-size while popped out. Release our pin
            // even if the old size can no longer be restored.
            if (this._tiles.get(w)?.pop && !w.fullscreen && !w.is_maximized())
                this._forget(w);
            return;
        }
        const tile = this._track(w);
        if (tile.pop) {
            // The client may have acquired a larger minimum while popped out.
            if (!tile.cell || !this._apply([[w, tile.cell]]))
                this._float(w);
            return;
        }
        tile.pop = true;
        tile.refreshOnRestore = false;
        tile.pinned = !w.is_on_all_workspaces();
        if (tile.pinned)
            w.stick();
        move(w, fit({width: 1300, height: 900}, w.get_work_area_current_monitor(), true));
        w.raise();
    }

    _transfer(w, monitor) {
        const tile = this._tiles.get(w);
        if (!tile?.cell || tile.pop || !this._displays.has(monitor))
            return false;
        const origin = w.get_monitor();
        const previous = {...tile};
        if (!this._groups.join(w, monitor)) {
            const rect = fit(tile.saved, w.get_work_area_for_monitor(monitor), true);
            if (!fits(w, rect))
                return false;
            this._forget(w);
            w.move_to_monitor(monitor);
            move(w, rect);
        }
        this._groups.close(previous, w.get_workspace(), origin);
        return true;
    }

    _split(w) {
        if (!movable(w))
            return;
        const peers = this._group(w);
        const tiled = peers.filter(p => this._tiles.has(p));
        const group = [w, ...(tiled.length ? tiled : peers.slice(0, 1))];
        const entries = group.map(p => [p, this._tiles.get(p)?.cell]);
        this._apply(split(entries, this._groups.mode() === 'columns'));
    }

    _direction(w, direction, swap) {
        if (!normal(w))
            return;
        const tile = this._tiles.get(w);
        if (swap && (!tile?.cell || tile.pop || tile.away)) {
            if (w.fullscreen || w.is_maximized() || !w.allows_move())
                return;
            // A move should work for fixed-size windows too.
            const rect = w.get_frame_rect();
            const axis = direction === 'left' || direction === 'right' ? 'x' : 'y';
            rect[axis] += direction === 'left' || direction === 'up' ? -64 : 64;
            const target = fit(rect, w.get_work_area_current_monitor());
            w.move_frame(true, target.x, target.y);
            return;
        }
        if (this._groups.step(w, direction, swap) || (!swap && this._commands.zoomDirection(w, direction)))
            return;
        const other = nearest(w.get_frame_rect(), windows().filter(p => {
            if (p === w)
                return false;
            const peer = this._tiles.get(p);
            return !swap || (peer?.cell && !peer.pop && !peer.away && !peer.cover && movable(p));
        }).map(p => [p, p.get_frame_rect()]), direction);
        if (!other) {
            if (swap && movable(w) && !w.is_maximized()) {
                const cell = {
                    left: [0, 0, .5, 1], right: [.5, 0, 1, 1],
                    up: [0, 0, 1, .5], down: [0, .5, 1, 1],
                }[direction];
                if (cell.some((v, i) => v !== tile.cell[i]) &&
                    disjoint([[w, cell], ...this._entries(w).slice(1)]))
                    this._apply([[w, cell]]);
            }
            return;
        }
        if (!swap) {
            Main.activateWindow(other);
            return;
        }
        this._swap(w, other);
    }

    _swap(w, other, original = null) {
        if (!movable(w) || !movable(other))
            return;
        // A centered window can be smaller than its slot, and a maximized
        // one larger. Validate both destinations before moving either client.
        const slots = [other, w].map(p => {
            const tile = this._tiles.get(p);
            const cell = tile?.pop ? null : tile?.cell;
            const monitor = p === w && original ? original.monitor : p.get_monitor();
            const rect = cell ? this._frame(cell, p.get_work_area_for_monitor(monitor)) : p.get_frame_rect();
            return {cell, monitor, rect, order: tile?.order};
        });
        if ([w, other].some((p, i) => !fits(p, slots[i].rect)))
            return;
        [w, other].forEach((p, i) => {
            const {cell, monitor, rect, order} = slots[i];
            if (cell) {
                this._place(p, cell, monitor, rect);
                this._tiles.get(p).order = order;
            } else {
                this._forget(p);
                move(p, rect);
            }
        });
    }

    _entries(w) {
        const peers = this._groups.members(w.get_workspace(), w.get_monitor())
            .filter(([p, t]) => p !== w && !t.parked && (movable(p) || tileHidden(p)));
        return [[w, this._tiles.get(w).cell], ...peers.map(([p, tile]) => [p, tile.cell])];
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
        const entries = this._entries(w);
        this._apply(resize(entries, axis, delta, area[size] - gap), gap, size);
    }

    _begin(w, op, sprite) {
        if (this._drag || !movable(w))
            return;
        const moving = op === Meta.GrabOp.MOVING || op === Meta.GrabOp.MOVING_UNCONSTRAINED;
        if (!moving && !this._tiles.has(w))
            return;
        const drag = {w, sprite, moving, start: w.get_frame_rect(), monitor: w.get_monitor()};
        this._drag = drag;
        this._dividers.queue();
        drag.before = this._history.capture();
        w.connectObject('unmanaged', () => this._cancel(), drag);
        if (!moving)
            return;
        // The titlebar can hit the work area limit before the pointer reaches
        // the snap zone. Follow mouse motion even when the frame stands still.
        if (sprite?.get_role() === Clutter.SpriteRole.POINTER) {
            drag.cursor = global.backend.get_cursor_tracker();
            drag.cursor.connectObject('position-invalidated', () => {
                if (drag.later)
                    return;
                drag.later = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
                    drag.later = 0;
                    this._preview();
                    return false;
                });
            }, drag);
        } else {
            w.connectObject('position-changed', () => this._preview(), drag);
        }
    }

    _target({x, y, monitor}) {
        if (monitor === undefined)
            return null;
        const {w} = this._drag;
        const area = w.get_work_area_for_monitor(monitor);
        const current = this._tiles.get(w);
        const members = () => this._groups.members(active(), monitor)
            .filter(([p, t]) => p !== w && !t.parked);
        const target = snap(x, y, area, () => members()
            .filter(([p]) => !tileHidden(p)).map(([, t]) => t.cell));
        if (target) {
            const rect = this._frame(target.cell, area);
            if (!fits(w, rect))
                return null;
            // Top is an explicit temporary cover. Other edge drops must
            // leave every neighboring tile and its restore slot intact.
            const cover = target.cell === FULL && members().length > 0;
            if (!cover && !disjoint([[w, target.cell], ...members().map(([p, t]) => [p, t.cell])]))
                return null;
            return {...target, monitor, rect, cover};
        }
        if (!current?.cell || current.pop || current.cover || current.away ||
            ['monocle', 'scrolling'].includes(this._groups.mode()))
            return null;
        // Only a deliberate drop in the central area of a different tile
        // swaps. The remaining area still detaches the window as usual.
        for (const [other, tile] of members()) {
            if (tileHidden(other) || !movable(other))
                continue;
            const r = other.get_frame_rect();
            if (Math.abs(x - r.x - r.width / 2) > r.width / 5 ||
                Math.abs(y - r.y - r.height / 2) > r.height / 5)
                continue;
            const rect = this._frame(tile.cell, area);
            if (fits(w, rect) && fits(other, this._frame(current.cell,
                w.get_work_area_for_monitor(this._drag.monitor))))
                return {title: 'Swap', other, cell: tile.cell, rect, monitor};
        }
        return null;
    }

    _preview() {
        const target = this._target(pointer(this._drag.sprite));
        const previous = this._drag.target;
        this._drag.target = target;
        if (!target) {
            this._overlay?.hide();
            return;
        }
        if (previous?.monitor === target.monitor && previous.title === target.title &&
            target.cell.every((v, i) => v === previous.cell[i]))
            return;
        this._overlay ??= snapPreview();
        showPreview(this._overlay, target, this._settings.get_boolean('show-dimensions'));
    }

    _end(w) {
        if (w !== this._drag?.w)
            return;
        const {start, monitor, moving, sprite, before} = this._drag;
        const rect = w.get_frame_rect();
        const event = Clutter.get_current_event();
        const type = event?.type();
        const released = type === Clutter.EventType.BUTTON_RELEASE || type === Clutter.EventType.TOUCH_END;
        // A gapless tile can stay flush with the panel for the whole drag.
        // Honor an explicit drop on its preview, but leave a click or Escape alone.
        if ((!released || !this._drag.target) && rect.x === start.x && rect.y === start.y &&
            rect.width === start.width && rect.height === start.height) {
            this._cancel();
            return;
        }
        // Mutter consumes Escape before stage capture. On Wayland a client
        // may still have the last interactive resize when the grab ends.
        if (type === Clutter.EventType.TOUCH_CANCEL ||
            (type === Clutter.EventType.KEY_PRESS && event.get_key_symbol() === Clutter.KEY_Escape)) {
            this._cancel();
            if (this._tiles.has(w) && movable(w))
                move(w, start);
            return;
        }
        // The last motion can reach a new monitor before Mutter moves the frame.
        const point = moving && pointer(sprite);
        const target = moving && this._target(point);
        this._cancel();
        this._history.checkpoint(before);
        if (!target && this._tiles.get(w)?.pop)
            return;
        if (!moving) {
            // A committed manual resize establishes a new floating rectangle.
            const tile = this._forget(w);
            if (this._groups.auto(w.get_workspace()))
                this._groups.close(tile, w.get_workspace(), monitor);
            return;
        }
        if (target?.other) {
            this._swap(w, target.other, {monitor});
        } else if (target) {
            const tile = this._track(w, start, monitor);
            const previous = monitor !== target.monitor && this._groups.auto(w.get_workspace())
                ? {...tile} : null;
            tile.pseudo = false;
            this._place(w, target.cell, target.monitor, target.rect);
            tile.cover = target.cover;
            if (previous)
                this._groups.close(previous, w.get_workspace(), monitor);
        } else if (this._tiles.has(w)) {
            const tile = this._forget(w);
            const {saved} = tile;
            if (this._groups.auto(w.get_workspace()))
                this._groups.close(tile, w.get_workspace(), monitor);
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
        this._drag.cursor?.disconnectObject(this._drag);
        if (this._drag.later)
            global.compositor.get_laters().remove(this._drag.later);
        this._drag.w.disconnectObject(this._drag);
        this._drag = null;
        this._dividers.queue();
        this._overlay?.destroy();
        this._overlay = null;
    }
}
