import {fit} from './layout.js';
import {active, fits, movable, move, windows} from './windows.js';

function unchanged(a, b) {
    if (!a || !b || a.mode !== b.mode || a.items.size !== b.items.size)
        return false;
    for (const [id, left] of a.items) {
        const right = b.items.get(id);
        if (!right || left.monitor !== right.monitor || left.maximized !== right.maximized ||
            !['x', 'y', 'width', 'height'].every(k => left.frame[k] === right.frame[k]) ||
            !!left.tile !== !!right.tile)
            return false;
        if (left.tile && (!['pop', 'pinned', 'pseudo', 'parked', 'cover', 'order', 'away']
            .every(k => left.tile[k] === right.tile[k]) ||
            ![0, 1, 2, 3].every(i => left.tile.cell?.[i] === right.tile.cell?.[i])))
            return false;
    }
    return true;
}

// Keep snapshots per workspace. Store sequence numbers rather than references
// to clients, so a closed window cannot be retained or resurrected by undo.
export class History {
    constructor(tiling) {
        this._tiling = tiling;
        this._stacks = new WeakMap();
    }

    clear(workspace) {
        this._stacks.delete(workspace);
    }

    capture() {
        const owner = this._tiling;
        const workspace = active();
        const items = new Map();
        for (const w of windows(workspace, true)) {
            const tile = owner._tiles.get(w);
            if (!tile && (w.minimized || w.fullscreen || !w.allows_move()))
                continue;
            const {x, y, width, height} = w.get_frame_rect();
            items.set(w.get_stable_sequence(), {
                frame: {x, y, width, height}, monitor: w.get_monitor(),
                maximized: w.is_maximized(), tile: tile ? {...tile} : null,
            });
        }
        return {workspace, items, mode: owner._groups.mode(workspace)};
    }

    checkpoint(snapshot = this.capture()) {
        const {workspace} = snapshot;
        const stack = this._stacks.get(workspace) ?? [];
        if (unchanged(stack.at(-1), snapshot))
            return snapshot;
        stack.push(snapshot);
        if (stack.length > 12)
            stack.shift();
        this._stacks.set(workspace, stack);
        return snapshot;
    }

    undo() {
        const stack = this._stacks.get(active());
        while (stack?.length) {
            if (this.restore(stack.pop()))
                return;
        }
    }

    restore({workspace, items, mode}) {
        if (active() !== workspace)
            return false;
        const owner = this._tiling;
        const changes = [];
        for (const w of windows(workspace, true)) {
            const saved = items.get(w.get_stable_sequence());
            const tile = owner._tiles.get(w);
            if (!saved || w.fullscreen || (!w.allows_move() && !w.is_maximized()))
                continue;
            const {tile: previous, monitor, frame, maximized} = saved;
            // A fixed-size floating window can still move by keyboard. Never
            // recreate an old tile if its client stopped allowing resize.
            if ((previous || tile) && !movable(w) && !w.is_maximized())
                continue;
            if (monitor < 0 || !owner._displays.has(monitor))
                return false;
            const current = w.get_frame_rect();
            const sameFrame = ['x', 'y', 'width', 'height'].every(k => frame[k] === current[k]);
            if (monitor === w.get_monitor() && maximized === w.is_maximized() && sameFrame &&
                !!tile === !!previous && tile?.cell === previous?.cell &&
                tile?.pop === previous?.pop && tile?.pseudo === previous?.pseudo &&
                tile?.parked === previous?.parked && tile?.order === previous?.order)
                continue;
            const area = w.get_work_area_for_monitor(monitor);
            const rect = previous?.cell && !previous.pop && !previous.parked
                ? owner._frame(previous.cell, area) : fit(frame, area);
            if (!previous?.parked && !fits(w, rect))
                return false;
            changes.push({w, previous, rect, monitor, maximized});
        }
        if (!changes.length && owner._groups.mode(workspace) === mode)
            return false;
        owner._groups.modes.set(workspace, mode);
        for (const {w, previous, rect, monitor, maximized} of changes) {
            owner._forget(w);
            if (monitor !== w.get_monitor())
                w.move_to_monitor(monitor);
            if (previous) {
                const tile = owner._track(w, previous.saved, previous.monitor);
                Object.assign(tile, previous);
                if (previous.pinned)
                    w.stick();
                if (previous.parked) {
                    w.minimize();
                    continue;
                }
            }
            if (!w.allows_resize() && !maximized)
                w.move_frame(true, rect.x, rect.y);
            else
                move(w, previous?.pseudo && !previous.pop ? fit(previous.saved, rect, true) : rect);
            if (maximized && w.can_maximize())
                w.maximize();
        }
        owner._dividers.queue();
        return true;
    }
}
