import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

const SYSTEMD = 'org.freedesktop.systemd1';
const ROOT = '/org/freedesktop/systemd1';
const MANAGER = `${SYSTEMD}.Manager`;
const PROPERTIES = 'org.freedesktop.DBus.Properties';
const PATTERNS = ['a5os-agent-*.service', 'a5os-client-*.service'];
const NAME = /^a5os-(agent|client)-([a-zA-Z0-9][a-zA-Z0-9_-]{0,39})\.service$/;
const RUNNING = ['activating', 'active', 'deactivating'];
// GetAll would also return the environment. The start time comes before the
// status, because it limits the time that a status can claim.
const DETAILS = [
    ['Unit', 'ActiveState'], ['Unit', 'ActiveEnterTimestamp'],
    ['Service', 'StatusText'], ['Service', 'ExecStart'],
];
const CHANGES = ['ActiveState', 'ActiveEnterTimestamp', 'StatusText', 'Result'];

export function plain(text, limit) {
    const clean = text.replace(/[\p{Cc}\p{Zl}\p{Zp}]+/gu, ' ')
        .replace(/[\p{Cf}\p{Default_Ignorable_Code_Point}]/gu, '').trim();
    const letters = [...clean];
    return letters.length > limit ? `${letters.slice(0, limit - 1).join('')}…` : clean;
}

// Any process of the user can write this text. It is a hint for display only.
export function parseState(text, start, now) {
    const match = /^(working|waiting|done) (\d{1,12})(?: ([^]*))?$/.exec(text);
    if (!match)
        return null;
    return {
        word: match[1],
        since: Math.max(start, Math.min(now, Number(match[2]))),
        message: plain(match[3] ?? '', 120),
    };
}

class Unit {
    constructor(id, path, quiet) {
        const [, kind, name] = NAME.exec(id);
        this.id = id;
        this.path = path;
        this.name = name;
        this.client = kind === 'client';
        // States found at login or unlock are not news.
        this.quiet = quiet;
        this.description = '';
        this.state = null;
        // When a signal last set each value.
        this.told = {};
        this.values = {ActiveState: 'inactive', ActiveEnterTimestamp: 0, StatusText: '', Result: 'success'};
    }

    get running() {
        return RUNNING.includes(this.values.ActiveState) && this.values.ExecStart !== undefined;
    }

    // Set as soon as the person confirms, before systemd reports it.
    get stopping() {
        return this.stopped || this.values.ActiveState === 'deactivating';
    }

    // The unit runs "a5os-agent server NAME KIND [--sandbox]". The action
    // broker recognizes a sandbox by the same rule.
    get _command() {
        const [, server, name, ...rest] = this.values.ExecStart?.[0]?.[1] ?? [];
        return server === 'server' && name === this.name ? rest : [];
    }

    get desktop() {
        return !this.client && ['desktop', 'temporary'].includes(this._command[0]);
    }

    get temporary() {
        return !this.client && this._command[0] === 'temporary';
    }

    get sandboxed() {
        return !this.client && this._command[1] === '--sandbox';
    }

    get label() {
        if (this.client)
            return plain(this.description, 80) || 'Coding agent';
        return this.temporary ? 'Temporary desktop' : this.name;
    }
}

// Follows agent units in the systemd user manager, which holds all the state.
// "changed" runs after every change to a unit and after a unit disappears.
export class Units {
    constructor(changed) {
        this._changed = changed;
        this._units = new Map();
        this._signals = [];
        this._listings = new Set();
        this._signalled = 0;
        this._cancel = new Gio.Cancellable();
        // systemd sends signals only to connections that called Subscribe, and
        // refuses a second call. A private connection avoids clashes with other
        // extensions, and closing it ends the subscription.
        Gio.DBusConnection.new_for_address(
            Gio.dbus_address_get_for_bus_sync(Gio.BusType.SESSION, null),
            Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT |
            Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION, null, this._cancel,
            (_, result) => this._connected(result));
    }

    _connected(result) {
        let bus;
        try {
            bus = Gio.DBusConnection.new_for_address_finish(result);
        } catch (error) {
            if (!this._cancel.is_cancelled())
                console.warn(`Cannot watch agents: ${error.message}`);
            return;
        }
        if (this._cancel.is_cancelled()) {
            bus.close(null, null);
            return;
        }
        this._bus = bus;
        this._watch = Gio.bus_watch_name_on_connection(bus, SYSTEMD, Gio.BusNameWatcherFlags.NONE,
            (_bus, _name, owner) => this._attach(owner), () => this._detach());
    }

    _attach(owner) {
        this._detach();
        this._owner = owner;
        const on = (signal, callback) => this._signals.push(this._bus.signal_subscribe(owner,
            MANAGER, signal, ROOT, null, Gio.DBusSignalFlags.NONE,
            (_bus, _sender, _path, _iface, _name, args) => callback(...args.deepUnpack())));
        on('UnitNew', (id, path) => {
            if (NAME.test(id)) {
                this._listings.forEach(gone => gone.delete(id));
                this._track(id, path, false);
                // Reading a property loads a unit that is already gone, which
                // sends UnitNew again without end. Listing never loads one.
                this._list([id]).catch(error => this._failed(error));
            }
            this._recover();
        });
        on('UnitRemoved', id => {
            this._listings.forEach(gone => gone.add(id));
            this._drop(id);
            this._recover();
        });
        on('Reloading', active => {
            if (!active)
                this._refresh();
        });
        this._refresh();
    }

    _detach() {
        this._signals.splice(0).forEach(id => this._bus.signal_unsubscribe(id));
        this._owner = null;
        this._stale = false;
        [...this._units.keys()].forEach(id => this._drop(id));
    }

    async _call(path, iface, method, args) {
        const owner = this._owner;
        const reply = await this._bus.call(owner, path, iface, method, args, null,
            Gio.DBusCallFlags.NO_AUTO_START, 25000, this._cancel);
        if (owner !== this._owner)
            throw new Gio.IOErrorEnum({code: Gio.IOErrorEnum.CANCELLED, message: 'Manager replaced'});
        return reply.deepUnpack();
    }

    _failed(error) {
        if (error instanceof GLib.Error && error.matches(Gio.IOErrorEnum, Gio.IOErrorEnum.CANCELLED))
            return;
        if (!this._stale)
            console.warn(`Cannot read agent state: ${error.message}`);
        this._stale = true;
    }

    // Keep the rows after a failed call, and try again when systemd next speaks.
    _recover() {
        if (this._stale) {
            this._stale = false;
            this._refresh();
        }
    }

    async _refresh() {
        try {
            await this._call(ROOT, MANAGER, 'Subscribe', null).catch(error => {
                if (Gio.DBusError.get_remote_error(error) !== `${SYSTEMD}.AlreadySubscribed`)
                    throw error;
            });
            for (const unit of this._units.values()) {
                unit.asked = false;
                unit.quiet = true;
            }
            const found = await this._list(PATTERNS);
            for (const id of this._units.keys()) {
                if (!found.has(id))
                    this._drop(id);
            }
        } catch (error) {
            this._failed(error);
        }
    }

    async _list(patterns) {
        const gone = new Set();
        const found = new Set();
        const asked = this._signalled;
        this._listings.add(gone);
        try {
            const [units] = await this._call(ROOT, MANAGER, 'ListUnitsByPatterns',
                new GLib.Variant('(asas)', [[], patterns]));
            for (const [id, description, , active, , , path] of units) {
                if (gone.has(id) || !NAME.test(id))
                    continue;
                found.add(id);
                const unit = this._track(id, path, true);
                unit.description = description;
                this._answer(unit, 'ActiveState', active, asked);
            }
        } finally {
            this._listings.delete(gone);
        }
        return found;
    }

    _track(id, path, quiet) {
        let unit = this._units.get(id);
        if (!unit) {
            unit = new Unit(id, path, quiet);
            unit.match = this._bus.signal_subscribe(this._owner, PROPERTIES, 'PropertiesChanged',
                path, null, Gio.DBusSignalFlags.NONE, (_bus, _sender, _path, _iface, _name, args) => {
                    const values = args.get_child_value(1);
                    const changes = CHANGES
                        .map(key => [key, values.lookup_value(key, null)?.deepUnpack()])
                        .filter(([, value]) => value !== undefined);
                    this._signalled++;
                    changes.forEach(([key]) => { unit.told[key] = this._signalled; });
                    this._merge(unit, Object.fromEntries(changes));
                });
            this._units.set(id, unit);
        }
        return unit;
    }

    // A signal can overtake the reply to an earlier call. Its value is at least
    // as new, so the reply must not replace it.
    _answer(unit, key, value, asked) {
        if (!(unit.told[key] > asked))
            this._merge(unit, {[key]: value});
    }

    _merge(unit, values) {
        if (this._units.get(unit.id) !== unit)
            return;
        const old = unit.state;
        Object.assign(unit.values, values);
        if (RUNNING.includes(unit.values.ActiveState) && !unit.asked) {
            unit.asked = true;
            this._read(unit).catch(error => this._failed(error));
        }
        if (values.StatusText !== undefined) {
            const now = Date.now() / 1000;
            unit.state = parseState(values.StatusText,
                unit.values.ActiveEnterTimestamp / 1e6 || now, now);
            // A repeated report does not restart the clock.
            const {state} = unit;
            if (state && state.word === old?.word)
                Object.assign(state, {since: old.since, worked: old.worked});
            else if (state)
                state.worked = old?.word === 'working' ? state.since - old.since : 0;
        }
        this._changed(unit);
    }

    async _read(unit) {
        const asked = this._signalled;
        await Promise.all(DETAILS.map(async ([iface, key]) => {
            const [value] = await this._call(unit.path, PROPERTIES, 'Get',
                new GLib.Variant('(ss)', [`${SYSTEMD}.${iface}`, key]));
            this._answer(unit, key, value.deepUnpack(), asked);
        })).catch(error => {
            unit.asked = false;
            throw error;
        });
        unit.quiet = false;
    }

    _drop(id) {
        const unit = this._units.get(id);
        if (!unit)
            return;
        this._units.delete(id);
        this._bus.signal_unsubscribe(unit.match);
        unit.gone = true;
        this._changed(unit);
    }

    // A later unit with the same name is another object, so an old request never
    // stops it.
    async stop(unit) {
        if (unit.gone)
            return;
        unit.stopped = true;
        this._changed(unit);
        try {
            await this._call(ROOT, MANAGER, 'StopUnit', new GLib.Variant('(ss)', [unit.id, 'replace']));
        } catch (error) {
            unit.stopped = false;
            this._changed(unit);
            throw error;
        }
    }

    async kill(unit) {
        if (!unit.gone)
            await this._call(ROOT, MANAGER, 'KillUnit', new GLib.Variant('(ssi)', [unit.id, 'all', 9]));
    }

    get running() {
        return [...this._units.values()].filter(unit => unit.running);
    }

    destroy() {
        this._changed = () => {};
        this._cancel.cancel();
        if (this._watch)
            Gio.bus_unwatch_name(this._watch);
        if (this._bus) {
            this._detach();
            this._bus.close(null, null);
        }
    }
}
