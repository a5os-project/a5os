// How the extension follows a mock systemd manager.
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {close, indicator, menu, open, presence, rows} from '../menu.js';
import {capture, check, equal, inside, until, wait} from '../support.js';
import {Manager, seconds} from '../systemd.js';

async function events(manager) {
    check(!indicator().visible, 'Visible without a manager');
    const early = manager.workspace('early');
    const removed = manager.workspace('removed');
    manager.workspace('stale', 'start', {state: 'inactive'});
    manager.workspace('b', 'start', {description: '<b>'});
    let reply;
    manager.hold = send => { reply = send; };
    manager.start();
    await until(() => reply, 'No listing');
    equal(manager.calls, ['Subscribe', 'List a5os-agent-*.service,a5os-client-*.service'], 'Startup calls');
    manager.hold = null;
    // The reply still contains the unit, but its removal arrived first.
    manager.emit('UnitRemoved', '(so)', [removed.id, removed.path]);
    reply();
    await until(() => indicator().visible, 'The indicator did not appear');
    await wait(200);
    equal(presence()._units.running.map(unit => unit.name).sort(), ['b', 'early'], 'Units after the listing');
    equal(manager.reads, 8, 'Property reads for two units');
    equal(indicator().accessible_name, 'Agents, 2 running', 'Accessible name');
    removed.remove();

    // systemd loads a name when anything asks about it. That must not start a loop.
    const {reads} = manager;
    for (let i = 0; i < 5; i++)
        manager.emit('UnitNew', '(so)', ['a5os-agent-ghost.service', '/org/freedesktop/systemd1/unit/ghost']);
    manager.emit('UnitNew', '(so)', ['unrelated.service', '/org/freedesktop/systemd1/unit/unrelated']);
    await wait(300);
    equal(manager.reads, reads, 'Read an unloaded unit');
    check(!manager.calls.some(call => call.includes('unrelated')), 'Asked about an unrelated unit');
    manager.emit('UnitRemoved', '(so)', ['a5os-agent-ghost.service', '/org/freedesktop/systemd1/unit/ghost']);

    // A workspace appears when it starts and goes with its unit.
    const late = manager.workspace('late', 'desktop', {state: 'inactive'});
    await wait(200);
    check(!presence()._units.running.some(unit => unit.name === 'late'), 'Showed an inactive unit');
    late.set({ActiveState: 'activating'});
    late.set({ActiveState: 'active', ActiveEnterTimestamp: seconds() * 1e6});
    await until(() => presence()._units.running.some(unit => unit.name === 'late'), 'Missed a start');

    // A signal can overtake the reply to an earlier call. The newer value wins.
    manager.reading = (unit, key) => {
        if (unit.id === 'a5os-agent-racing.service' && key === 'StatusText') {
            manager.reading = null;
            unit.status('waiting', 'Newer');
        }
    };
    const racing = manager.workspace('racing', 'start', {status: `working ${seconds()}`});
    const known = name => presence()._units.running.find(unit => unit.name === name);
    await until(() => !manager.reading && known('racing')?.state, 'No state');
    await wait(200);
    equal(known('racing').state.word, 'waiting', 'An older status replaced a newer one');
    racing.remove();
    reply = null;
    manager.hold = send => { reply = send; };
    const starting = manager.workspace('starting', 'start', {state: 'inactive'});
    await until(() => reply, 'No listing for a new unit');
    manager.hold = null;
    starting.set({ActiveState: 'active'});
    await until(() => known('starting'), 'Missed a start during a listing');
    reply();
    await wait(200);
    check(known('starting'), 'An older listing hid a running unit');
    starting.remove();
    await until(() => presence()._units.running.length === 3, 'Rows stayed');

    // Keep the rows after a failed call and list again on the next signal.
    manager.failing = true;
    manager.emit('Reloading', '(b)', [true]);
    manager.emit('Reloading', '(b)', [false]);
    await wait(200);
    equal(presence()._units.running.length, 3, 'Rows after a failed listing');
    manager.failing = false;
    manager.units.delete(early.id);
    manager.emit('UnitRemoved', '(so)', ['other.service', '/org/freedesktop/systemd1/unit/other']);
    await until(() => presence()._units.running.length === 2, 'No recovery after a failed listing');

    manager.stop();
    await until(() => !indicator().visible, 'Rows survived the manager');
    manager.start();
    manager.calls = [];
    for (const name of ['one', 'two'])
        manager.workspace(name);
    await until(() => presence()._units.running.length === 2, 'No rows after a manager restart');
    equal(manager.calls.filter(call => call === 'Subscribe').length, 1, 'Subscribe calls');
    [...manager.units.values()].forEach(unit => unit.remove());
    await until(() => !indicator().visible, 'The indicator stayed without agents');
}

async function many(manager) {
    const extra = [];
    for (let i = 10; i < 31; i++)
        extra.push(manager.workspace(`batch-${i}`, 'desktop'));
    await until(() => presence()._units.running.length === 21, 'Missing units');
    await open();
    equal(rows().length, 20, 'Row limit');
    equal(presence()._more.label.text, '1 more in agent-list', 'Hidden rows');
    check(inside(menu().box), 'The menu is taller than the screen');
    const last = rows().at(-1);
    last.grab_key_focus();
    await wait(400);
    check(inside(last), 'Focus did not scroll to the last row');
    await capture('menu-many');
    await close();
    extra.splice(9).forEach(unit => unit.remove());
    await until(() => presence()._units.running.length === 9, 'Rows stayed');
    manager.workspace('tenth');
    await wait(500);
    equal(presence()._units.running.length, 10, 'Workspaces before the idle time');
    // Nothing runs while nothing happens.
    const before = [manager.reads, manager.calls.length];
    await wait(10000);
    equal([manager.reads, manager.calls.length], before, 'Calls while idle');
}

async function lifecycle() {
    Main.sessionMode.pushMode('unlock-dialog');
    await until(() => !indicator() && !presence(), 'The indicator survived a lock');
    Main.sessionMode.popMode('unlock-dialog');
    await until(() => indicator()?.visible, 'Unlock did not restore the indicator');
    equal(presence()._units.running.length, 10, 'Rows after unlock');
    Main.extensionManager.disableExtension('agents@a5os');
    await until(() => !indicator(), 'The indicator survived disable');
    Main.extensionManager.enableExtension('agents@a5os');
    await until(() => indicator()?.visible, 'Re-enable did not restore the indicator');
}

export async function test() {
    const manager = new Manager();
    await events(manager);
    await many(manager);
    await lifecycle();
}
