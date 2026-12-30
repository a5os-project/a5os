// A mock systemd user manager on its own bus connection.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {connect} from './support.js';

const NAME = 'org.freedesktop.systemd1';
const ROOT = '/org/freedesktop/systemd1';
const arg = (type, direction = 'in') => `<arg type="${type}" direction="${direction}"/>`;
const MANAGER = `<node><interface name="${NAME}.Manager">
  <method name="Subscribe"/>
  <method name="ListUnitsByPatterns">${arg('as')}${arg('as')}${arg('a(ssssssouso)', 'out')}</method>
  <method name="StopUnit">${arg('s')}${arg('s')}${arg('o', 'out')}</method>
  <method name="GetUnitByPID">${arg('u')}${arg('o', 'out')}</method>
  <method name="GetUnit">${arg('s')}${arg('o', 'out')}</method>
  <method name="KillUnit">${arg('s')}${arg('s')}${arg('i')}</method>
</interface></node>`;
const property = (name, type) => `<property name="${name}" type="${type}" access="read"/>`;
const UNIT = `<node><interface name="${NAME}.Unit">
  ${property('Id', 's')}${property('InvocationID', 'ay')}
  ${property('ActiveState', 's')}${property('ActiveEnterTimestamp', 't')}</interface></node>`;
const SERVICE = `<node><interface name="${NAME}.Service">
  ${property('StatusText', 's')}${property('ExecStart', 'a(sasbttttuii)')}</interface></node>`;

export const seconds = () => Math.floor(Date.now() / 1000);

class MockUnit {
    constructor(manager, name, argv, {state = 'active', status = '', started = seconds() - 3600, description = name} = {}) {
        Object.assign(this, {manager, id: `${name}.service`, description, ActiveState: state, StatusText: status});
        this.ActiveEnterTimestamp = started * 1e6;
        this.path = `${ROOT}/unit/${name.replace(/[^a-zA-Z0-9]/g, c => `_${c.charCodeAt(0).toString(16)}`)}`;
        this._argv = argv;
        this._objects = [UNIT, SERVICE].map(xml => Gio.DBusExportedObject.wrapJSObject(xml, {
            Id: this.id,
            InvocationID: new Uint8Array(16).fill(7),
            get ActiveState() { return manager.read(unit, 'ActiveState'); },
            get ActiveEnterTimestamp() { return manager.read(unit, 'ActiveEnterTimestamp'); },
            get StatusText() { return manager.read(unit, 'StatusText'); },
            get ExecStart() { return manager.read(unit, 'ExecStart'); },
        }));
        const unit = this;
        this.export();
    }

    export() {
        if (this.manager.bus)
            this._objects.forEach(object => object.export(this.manager.bus, this.path));
    }

    get ExecStart() {
        return [['/usr/bin/a5os-agent', this._argv, false, 0, 0, 0, 0, 0, 0, 0]];
    }

    set(values) {
        Object.assign(this, values);
        const types = {ActiveState: 's', ActiveEnterTimestamp: 't', StatusText: 's', Result: 's'};
        this.manager.bus.emit_signal(null, this.path, 'org.freedesktop.DBus.Properties', 'PropertiesChanged',
            new GLib.Variant('(sa{sv}as)', [`${NAME}.Service`, Object.fromEntries(
                Object.entries(values).map(([key, value]) => [key, new GLib.Variant(types[key], value)])), []]));
    }

    status(word, message = '', time = seconds()) {
        this.set({StatusText: word ? `${word} ${time} ${message}`.trim() : ''});
    }

    remove() {
        this.manager.units.delete(this.id);
        this._objects.forEach(object => object.unexport());
        this.manager.emit('UnitRemoved', '(so)', [this.id, this.path]);
    }
}

export class Manager {
    constructor() {
        this.units = new Map();
        this.calls = [];
        this.reads = 0;
    }

    start() {
        this.bus = connect();
        this.units.forEach(unit => unit.export());
        this._object = Gio.DBusExportedObject.wrapJSObject(MANAGER, this);
        this._object.export(this.bus, ROOT);
        Gio.bus_own_name_on_connection(this.bus, NAME, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    // Replace the manager and its connection, as daemon-reexec does.
    stop() {
        this.units.clear();
        this.bus.close_sync(null);
        this.bus = null;
    }

    read(unit, key) {
        this.reads++;
        const value = unit[key];
        this.reading?.(unit, key);
        return value;
    }

    emit(signal, type, values) {
        this.bus?.emit_signal(null, ROOT, `${NAME}.Manager`, signal, new GLib.Variant(type, values));
    }

    add(name, argv, options = {}) {
        const unit = new MockUnit(this, name, argv, options);
        this.units.set(unit.id, unit);
        this.emit('UnitNew', '(so)', [unit.id, unit.path]);
        return unit;
    }

    workspace(name, kind = 'start', options = {}, ...extra) {
        return this.add(`a5os-agent-${name}`, ['/usr/bin/a5os-agent', 'server', name, kind, ...extra], options);
    }

    client(pid, description, options = {}) {
        return this.add(`a5os-client-${pid}`, ['/usr/lib/a5os/agent-state', 'hold', `${pid}`], {...options, description});
    }

    Subscribe() {
        this.calls.push('Subscribe');
    }

    ListUnitsByPatternsAsync([, patterns], invocation) {
        this.calls.push(`List ${patterns}`);
        const match = id => patterns.some(p => GLib.pattern_match_simple(p, id));
        const reply = [...this.units.values()].filter(unit => match(unit.id)).map(unit =>
            [unit.id, unit.description, 'loaded', unit.ActiveState, '', '', unit.path, 0, '', '/']);
        const send = () => invocation.return_value(new GLib.Variant('(a(ssssssouso))', [reply]));
        if (this.failing)
            invocation.return_dbus_error('org.freedesktop.DBus.Error.NoMemory', 'Fixture');
        else if (this.hold)
            this.hold(send);
        else
            send();
    }

    StopUnit(id, mode) {
        this.calls.push(`Stop ${id} ${mode}`);
        this.units.get(id)?.set({ActiveState: 'deactivating'});
        return '/org/freedesktop/systemd1/job/1';
    }

    // This process stands in for a program of the first workspace.
    GetUnitByPID() {
        return [...this.units.values()][0].path;
    }

    GetUnit(id) {
        return this.units.get(id).path;
    }

    KillUnit(id, whom, signal) {
        this.calls.push(`Kill ${id} ${whom} ${signal}`);
    }
}
