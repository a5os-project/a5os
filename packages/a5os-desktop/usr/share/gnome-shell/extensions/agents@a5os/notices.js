import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';

const now = () => GLib.get_monotonic_time() / GLib.USEC_PER_SEC;

// At most one notification per agent, for a state that needs the person.
// Shell's own policy handles Do Not Disturb and full screen.
export class Notices {
    // "actions" returns the [label, callback] pairs of a unit's row, and
    // "watched" whether the person already looks at it.
    constructor(icon, actions, watched, times) {
        this._icon = icon;
        this._actions = actions;
        this._watched = watched;
        this._times = times;
        this._notices = new Map();
    }

    sync(unit) {
        if (unit.values.Result === 'oom-kill' && !unit.killed) {
            unit.killed = true;
            this._show(unit, `${unit.label} ran out of memory and stopped`, '');
        }
        // The last notice of a unit that ran out of memory outlives it.
        if (unit.killed)
            return;
        if (unit.gone) {
            this._remove(unit);
            return;
        }
        const {word, message, worked} = unit.state ?? {};
        const seen = JSON.stringify([word, message]);
        if (seen === unit.seen)
            return;
        unit.seen = seen;
        if (unit.quiet)
            return;
        if (['waiting', 'done'].includes(word) && this._watched(unit)) {
            this._remove(unit);
            return;
        }
        const body = message ? `“${message}”` : '';
        if (word === 'waiting')
            this._show(unit, `${unit.label} is waiting for you`, body);
        else if (word === 'done' && worked >= this._times.done)
            this._show(unit, `${unit.label} is done`, body);
        else
            this._remove(unit);
    }

    _show(unit, title, body) {
        const again = now() - (unit.announced ?? -Infinity) >= this._times.banner;
        if (again)
            unit.announced = now();
        const old = this._notices.get(unit);
        if (old) {
            old.set({title, body});
            // Asks for a banner only if this one was already seen.
            if (again)
                old.acknowledged = false;
            return;
        }
        if (!this._source) {
            this._source = new MessageTray.Source({title: 'Agents', icon: this._icon});
            this._source.connect('destroy', () => { this._source = null; });
            Main.messageTray.add(this._source);
        }
        const notice = new MessageTray.Notification({
            source: this._source, title, body, acknowledged: !again,
        });
        this._notices.set(unit, notice);
        notice.connect('destroy', () => this._notices.delete(unit));
        const [action] = unit.killed ? [] : this._actions(unit);
        if (action) {
            notice.addAction(...action);
            notice.connect('activated', action[1]);
        }
        this._source.addNotification(notice);
    }

    _remove(unit) {
        this._notices.get(unit)?.destroy(MessageTray.NotificationDestroyedReason.EXPIRED);
    }

    clear() {
        this._source?.destroy(MessageTray.NotificationDestroyedReason.EXPIRED);
    }
}
