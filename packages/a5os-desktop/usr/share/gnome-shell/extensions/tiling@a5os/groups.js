import Meta from 'gi://Meta';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {fit, FULL, insert, layout, preset, remove} from './layout.js';
import {active, movable, move, normal, tileHidden, windows} from './windows.js';

const MODES = ['split', 'columns', 'master', 'centered', 'three-column', 'monocle', 'scrolling'];

function canonical(id) {
    return id?.toLowerCase().replace(/\.desktop$/, '');
}

function sequence(a, b) {
    return a.get_stable_sequence() - b.get_stable_sequence();
}

export class Groups {
    constructor(tiling, saved) {
        this.owner = tiling;
        this.modes = saved?.modes ?? new WeakMap();
        this._vacancies = saved?.vacancies ?? new WeakMap();
        this._automatic = saved?.automatic;
        this._pending = new Map();
        this._watched = new Set();
        for (const w of windows(null, true))
            this._watch(w);
        const settings = tiling._settings;
        this._updateRules();
        settings.connectObject(
            'changed::auto-workspaces', () => this._updateRules(),
            'changed::floating-apps', () => this._updateRules(),
            'changed::layout', () => {
                this.modes = new WeakMap();
                this._vacancies = new WeakMap();
                for (const ws of this._workspaces())
                    this.arrangeWorkspace(ws, this.mode(ws), true);
            }, this);
        // A map can also be an unminimize. Only add genuinely new windows.
        const newClients = new WeakSet();
        global.display.connectObject('window-created', (_display, w) => {
            if (this._automatic.size)
                newClients.add(w);
        }, this);
        global.window_manager.connectObject('map', (_manager, actor) => {
            const w = actor.meta_window;
            if (normal(w))
                this._watch(w);
            if (w && newClients.delete(w) && !tiling._tiles.has(w))
                this._queue(w);
        }, this);
    }

    // Both Shell and the workspace overview can move existing clients. A
    // remap alone cannot distinguish a transfer from an unminimize.
    _watch(w) {
        if (this._watched.has(w))
            return;
        this._watched.add(w);
        let ws = w.get_workspace();
        w.connectObject('workspace-changed', () => {
            const previous = ws;
            ws = w.get_workspace();
            const owner = this.owner;
            const tile = owner._tiles.get(w);
            if (!previous || !ws || ws === previous || w.is_on_all_workspaces() ||
                tile?.pop || tile?.pinned || w.get_monitor() < 0)
                return;
            owner._history.clear(previous);
            owner._history.clear(ws);
            if (tile) {
                owner._dividers.cancel();
                owner._forget(w);
                this.close(tile, previous, w.get_monitor());
                if (!tileHidden(w) && movable(w))
                    move(w, fit(tile.saved, w.get_work_area_current_monitor(), tile.monitor !== w.get_monitor()));
            }
            if (this.auto(ws))
                this._queue(w, tile);
        }, 'unmanaging', () => {
            this._watched.delete(w);
            this._pending.delete(w);
            w.disconnectObject(this);
        }, this);
    }

    *_workspaces() {
        const manager = global.workspace_manager;
        for (let i = 0; i < manager.n_workspaces; i++)
            yield manager.get_workspace_by_index(i);
    }

    _updateRules() {
        const settings = this.owner._settings;
        const previous = this._automatic;
        this._automatic = new Set(settings.get_value('auto-workspaces').deepUnpack());
        this._floating = new Set(settings.get_strv('floating-apps').map(canonical));
        for (const ws of this._workspaces()) {
            if (this.auto(ws) && !previous?.has(ws.index() + 1))
                this.arrangeWorkspace(ws, this.mode(ws), false, true);
        }
    }

    auto(ws) {
        return ws && this._automatic.has(ws.index() + 1);
    }

    _eligible(w) {
        return movable(w) && !tileHidden(w) && !w.is_on_all_workspaces() &&
            ![w.get_gtk_application_id(), w.get_wm_class(), w.get_sandboxed_app_id()]
                .some(id => id && this._floating.has(canonical(id)));
    }

    // Wait for the client's first configure and work area. Never force focus
    // or an unmaximize, including for a newly mapped background application.
    _queue(w, previous = null) {
        this._pending.set(w, previous);
        if (this._later)
            return;
        this._later = global.compositor.get_laters().add(Meta.LaterType.BEFORE_REDRAW, () => {
            this._later = 0;
            for (const [client, tile] of this._pending) {
                if (client.get_compositor_private() && this.auto(client.get_workspace()) &&
                    !this.owner._tiles.has(client) && this._eligible(client) &&
                    client.get_monitor() >= 0 && this.join(client)) {
                    if (tile)
                        Object.assign(this.owner._tiles.get(client), {saved: tile.saved, monitor: tile.monitor});
                    this.owner._history.clear(client.get_workspace());
                }
            }
            this._pending.clear();
            return false;
        });
    }

    hasVacancy(w) {
        return !!this._vacancies.get(w.get_workspace())?.get(w.get_monitor())?.length;
    }

    mode(ws = active()) {
        return this.modes.get(ws) ?? this.owner._settings.get_string('layout');
    }

    cycle(extended) {
        const mode = this.mode();
        const i = MODES.indexOf(mode);
        const choices = extended ? [...MODES.slice(i + 1), ...MODES.slice(0, i)]
            : [mode === 'columns' ? 'split' : 'columns'];
        for (const next of choices) {
            if (this.arrangeWorkspace(active(), next, false, false, !extended)) {
                this.modes.set(active(), next);
                this._vacancies.delete(active());
                break;
            }
        }
    }

    _order(a, b) {
        const tiles = this.owner._tiles;
        return (tiles.get(a)?.order ?? Infinity) - (tiles.get(b)?.order ?? Infinity) || sequence(a, b);
    }

    arrangeWorkspace(ws, mode, trackedOnly = false, auto = false, toggle = false) {
        const owner = this.owner;
        const clients = windows(ws, true).filter(w => {
            const tile = owner._tiles.get(w);
            if (tile?.pop || tile?.away)
                return false;
            // Keep a slot for a minimized or fullscreen tile. Only our own
            // offscreen columns may be unminimized by an arrangement.
            if (w.fullscreen || w.minimized)
                return !!tile && (mode !== 'scrolling' || tile.parked);
            return movable(w) && (!auto || this._eligible(w)) && (!trackedOnly || !!tile);
        }).sort((a, b) => this._order(a, b));
        // Validate every display before changing the workspace layout.
        const plans = [];
        for (const {index} of Main.layoutManager.monitors) {
            const group = clients.filter(w => w.get_monitor() === index);
            if (!group.length)
                continue;
            const plan = this._plan(group, mode, toggle);
            if (!plan)
                return false;
            plans.push(plan);
        }
        for (const plan of plans)
            this._commit(plan);
        return true;
    }

    arrange(...args) {
        const plan = this._plan(...args);
        if (!plan)
            return false;
        this._commit(plan);
        return true;
    }

    _plan(group, mode, toggle = false, focus = global.display.focus_window, start = 0,
        monitor = group[0]?.get_monitor()) {
        if (!group.length)
            return false;
        const owner = this.owner;
        const scrolling = mode === 'scrolling';
        const area = group[0].get_work_area_for_monitor(monitor);
        const capacity = Math.max(1, Math.min(3, Math.floor(area.width / 620)));
        let count = scrolling ? Math.min(group.length, capacity) : group.length;
        // A scrolling viewport can shrink to one column for wide clients.
        for (; count > 0; count--) {
            const at = group.indexOf(focus);
            const first = Math.max(0, Math.min(group.length - count,
                at < 0 ? start : Math.max(at - count + 1, Math.min(start, at))));
            const cells = mode === 'split' && toggle ? layout(count, false, true) : preset(count, mode);
            if (cells.length !== count)
                return false;
            const visible = group.slice(first, first + count);
            const entries = visible.map((w, i) => [w, cells[i]]);
            if (scrolling && group.some(w => !visible.includes(w) && !w.can_minimize()))
                return false;
            const placements = owner._placements(entries, monitor);
            if (placements)
                return {group, placements, first, count};
            if (!scrolling)
                return false;
        }
        return false;
    }

    _commit({group, placements, first, count}) {
        this.owner._commit(placements);
        group.forEach((w, i) => {
            const tile = this.owner._track(w);
            tile.order = i;
            tile.cover = false;
            tile.offscreen = false;
            if (i < first || i >= first + count) {
                tile.parked = true;
                tile.cell = FULL;
                w.minimize();
            }
        });
    }

    members(ws, monitor) {
        return [...this.owner._tiles].filter(([w, tile]) =>
            w.get_monitor() === monitor && w.located_on_workspace(ws) && tile.cell &&
            !tile.pop && !tile.away && !tile.cover);
    }

    _ordered(ws, monitor) {
        return this.members(ws, monitor)
            .filter(([w, tile]) => (!w.minimized || tile.parked) && !w.fullscreen &&
                !this.owner._commands?.isHidden(w))
            .sort(([a], [b]) => this._order(a, b))
            .map(([w]) => w);
    }

    // Only the windows hidden by this viewport are ours to restore.
    reveal(w) {
        const tile = this.owner._tiles.get(w);
        if (!tile?.parked || w.minimized)
            return;
        const group = this._ordered(w.get_workspace(), w.get_monitor());
        this.arrange(group, 'scrolling', false, w);
    }

    step(w, direction, swap) {
        const mode = this.mode();
        if (!['monocle', 'scrolling'].includes(mode) || !['left', 'right'].includes(direction))
            return false;
        const owner = this.owner;
        const group = this._ordered(active(), w.get_monitor());
        const from = group.indexOf(w);
        const to = from + (direction === 'right' ? 1 : -1);
        if (from < 0 || !group[to])
            return false;
        if (swap)
            [group[from], group[to]] = [group[to], group[from]];
        const other = group[to];
        const start = group.findIndex(p => !owner._tiles.get(p).parked);
        if ((swap || owner._tiles.get(other).parked) &&
            !this.arrange(group, mode, false, other, start))
            return true;
        Main.activateWindow(other);
        return true;
    }

    join(w, monitor = w.get_monitor()) {
        const ws = w.get_workspace();
        const owner = this.owner;
        const mode = this.mode(ws);
        const peers = this.members(ws, monitor).filter(([p, t]) => p !== w && !t.parked);
        const byWindow = new Map(peers);
        const entries = windows(ws, true).filter(p => byWindow.has(p))
            .map(p => [p, byWindow.get(p).cell]);
        const stack = this._vacancies.get(ws)?.get(monitor);
        const vacancy = stack?.at(-1);
        // Unedited cells keep their identity even if a different client takes
        // the slot. This also handles reopening several windows in succession.
        if (vacancy && entries.length === vacancy.before.size &&
            entries.every(([, cell]) => vacancy.before.has(cell))) {
            const changes = entries.map(([p, cell]) => [p, vacancy.before.get(cell)]);
            if (owner._apply([...changes, [w, vacancy.cell]], owner._gap, null, monitor)) {
                stack.pop();
                return true;
            }
        }
        if (mode !== 'split') {
            const group = mode === 'scrolling' ? this._ordered(ws, monitor).filter(p => p !== w)
                : peers.map(([p]) => p).sort((a, b) => this._order(a, b));
            return this.arrange([...group, w], mode, false, w, 0, monitor);
        }
        const area = w.get_work_area_for_monitor(monitor);
        // Prefer the active neighbor, then try another if the minimum size
        // of either client prevents a legal split.
        for (let i = 0; i < Math.max(1, entries.length); i++) {
            const changes = insert(entries, w, area);
            if (changes.length && owner._apply(changes, owner._gap, null, monitor))
                return true;
            if (entries.length)
                entries.push(entries.shift());
        }
        return false;
    }

    reflow(ws, monitor) {
        const group = this._ordered(ws, monitor);
        const start = group.findIndex(w => {
            const tile = this.owner._tiles.get(w);
            return !tile.parked && !tile.offscreen;
        });
        this.arrange(group, this.mode(ws), false, global.display.focus_window, Math.max(0, start), monitor);
    }

    // Merge only the branch facing the vacated slot. Save the original cut
    // until the next edit, so reopening a window recovers a custom divider.
    close(tile, ws, monitor) {
        if (!ws || !tile?.cell || tile.pop || tile.away || tile.cover || monitor < 0)
            return;
        const mode = this.mode(ws);
        if (mode === 'scrolling' || mode === 'monocle') {
            this.reflow(ws, monitor);
            return;
        }
        const peers = this.members(ws, monitor);
        if (!peers.length) {
            this._vacancies.get(ws)?.delete(monitor);
            return;
        }
        const entries = peers.map(([w, t]) => [w, t.cell]);
        const changes = remove([[null, tile.cell], ...entries]);
        if (!changes.length || !this.owner._apply(changes))
            return;
        const vacancies = this._vacancies.get(ws) ?? new Map();
        const stack = vacancies.get(monitor) ?? [];
        const before = new Map(peers.map(([, t], i) => [t.cell, entries[i][1]]));
        stack.push({before, cell: tile.cell});
        if (stack.length > 12)
            stack.shift();
        vacancies.set(monitor, stack);
        this._vacancies.set(ws, vacancies);
    }

    suspend() {
        return {modes: this.modes, vacancies: this._vacancies, automatic: this._automatic};
    }

    destroy() {
        for (const w of this._watched)
            w.disconnectObject(this);
        this._watched.clear();
        global.window_manager.disconnectObject(this);
        global.display.disconnectObject(this);
        this.owner._settings.disconnectObject(this);
        if (this._later)
            global.compositor.get_laters().remove(this._later);
        this._pending.clear();
    }
}
