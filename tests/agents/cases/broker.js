// org.a5os.Agents.Prompt: its caller, queue and refusal rules.
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {allow, Broker, calm, defaults, dialog, LIMITS, prompt, shown} from '../dialog.js';
import {capture, check, equal, tap, texts, until, wait} from '../support.js';

async function requests() {
    const stranger = new Broker(null);
    equal(await stranger.confirm().answer, 'AccessDenied', 'Request without a broker');
    const broker = new Broker();
    equal(await stranger.confirm().answer, 'AccessDenied', 'Request from another program');
    check(!dialog(), 'A stranger opened a dialog');

    let request = broker.confirm({client: 'codex', title: 'Change the desktop style?'});
    await shown('Change the desktop style?');
    equal(texts(dialog().dialogLayout), ['Change the desktop style?', 'Asked by a client calling itself “codex”',
        'From', 'Dark', 'To', 'Light', 'This allows the change once.', 'Cancel', 'Allow'], 'Broker request');
    await stranger.withdraw(request.id);
    await wait(100);
    check(dialog(), 'A stranger withdrew a request');
    await allow();
    equal(await request.answer, 'allowed', 'Allow');

    request = broker.confirm({kind: 'grant', workspace: 'ui-tests', title: 'Search file names?',
        details: [['Folder', 'a\u202eb\nc\u200bd\u3164']]});
    await shown('Search file names?');
    equal(texts(dialog().dialogLayout).slice(1, 5), ['Asked by the workspace “ui-tests”', 'Folder',
        'a\\u{202e}b\\u{a}c\\u{200b}d\\u{3164}',
        'This stays allowed until this workspace stops. Results may be sent to the client’s AI service.'],
    'Grant for a workspace');
    await capture('grant');
    await broker.withdraw(request.id);
    equal(await request.answer, 'closed', 'Withdraw');
    request = broker.confirm({kind: 'grant', title: 'Grant'});
    await shown('Grant');
    check(texts(dialog().dialogLayout).includes(
        'This stays allowed until you revoke it. Results may be sent to the client’s AI service.'), 'Grant text');
    await broker.withdraw(request.id);
    // A withdrawal can overtake the check of its sender.
    request = broker.confirm({title: 'Too late'});
    broker.withdraw(request.id);
    equal(await request.answer, 'closed', 'Immediate withdrawal');

    const ten = Array.from({length: 9}, () => ['a', 'b']);
    for (const bad of [{id: 'a b'}, {kind: 'always'}, {client: ''}, {client: 'x'.repeat(41)}, {workspace: '../x'},
        {title: ' '}, {title: 'x'.repeat(201)}, {details: ten}, {details: [['a', 'é'.repeat(501)]]},
        {details: [['', 'b']]}])
        equal(await broker.confirm(bad).answer, 'InvalidArgs', JSON.stringify(bad).slice(0, 60));
    check(!dialog(), 'An invalid request opened a dialog');
    return broker;
}

async function queue(broker) {
    const first = broker.confirm({title: 'First', client: 'a'});
    await shown('First');
    const others = ['b', 'c', 'd'].map(client => broker.confirm({title: `From ${client}`, client}));
    equal(await broker.confirm({client: 'b'}).answer, 'busy', 'Second request of a client');
    equal(await broker.confirm({client: 'e'}).answer, 'busy', 'Fifth request');
    // The next dialog ignores the key that answered the last one.
    await allow();
    await tap('Return');
    equal(await first.answer, 'allowed', 'First');
    await shown('From b');
    await wait(100);
    check(!others[0].result, 'One Enter answered two requests');
    await broker.withdraw(others[1].id);
    equal(await others[1].answer, 'closed', 'Withdraw while waiting');
    await broker.withdraw(others[0].id);
    await shown('From d');
    await broker.withdraw(others[2].id);

    // An open menu, another dialog and full screen come first.
    const {menu} = Main.panel.statusArea.dateMenu;
    menu.open();
    await wait(300);
    let request = broker.confirm({title: 'After the menu'});
    await wait(400);
    check(!dialog() && menu.isOpen, 'Interrupted a menu');
    await tap('Escape');
    await shown('After the menu');
    await broker.withdraw(request.id);
    Main.openRunDialog();
    await until(() => Main.actionMode !== Shell.ActionMode.NORMAL, 'No run dialog');
    request = broker.confirm({title: 'After the dialog'});
    await wait(400);
    check(!dialog(), 'Covered another dialog');
    await tap('Escape');
    await shown('After the dialog');
    await broker.withdraw(request.id);
    // Real clients cover the monitor in the packaged session. This replaces the query.
    let full = true;
    const original = global.display.get_monitor_in_fullscreen;
    global.display.get_monitor_in_fullscreen = () => full;
    request = broker.confirm({title: 'After full screen'});
    await wait(300);
    check(!dialog(), 'Covered a full screen window');
    LIMITS.wait = 1;
    equal(await broker.confirm({title: 'Too long'}).answer, 'expired', 'Waited too long');
    LIMITS.wait = defaults.wait;
    full = false;
    global.display.emit('in-fullscreen-changed');
    await shown('After full screen');
    global.display.get_monitor_in_fullscreen = original;
    await broker.withdraw(request.id);
    await request.answer;
}

async function refusals(broker) {
    const again = {title: 'Again', client: 'one'};
    const refuse = async options => {
        const request = broker.confirm(options);
        await shown(options.title);
        await tap('Escape');
        equal(await request.answer, 'denied', `Refuse ${options.title}`);
    };
    await refuse(again);
    // A new name does not help, but a different request may ask.
    equal(await broker.confirm({...again, client: 'two'}).answer, 'denied', 'Repeated request');
    check(!dialog(), 'Asked again');
    let request = broker.confirm({...again, details: [['To', 'Blue']]});
    await shown('Again');
    await broker.withdraw(request.id);
    LIMITS.again = 0.5;
    await refuse({title: 'Short'});
    await wait(700);
    request = broker.confirm({title: 'Short'});
    await shown('Short');
    await broker.withdraw(request.id);
    LIMITS.again = defaults.again;
}

async function interruptions(broker) {
    let request = broker.confirm({title: 'Lock', client: 'a'});
    await shown('Lock');
    const waiting = broker.confirm({title: 'Lock 2', client: 'b'});
    await wait(100);
    Main.sessionMode.pushMode('unlock-dialog');
    equal([await request.answer, await waiting.answer], ['locked', 'locked'], 'Lock');
    check(!Main.layoutManager.modalDialogGroup.get_children().some(child => child.visible), 'Dialog over the lock');
    check(['UnknownMethod', 'UnknownObject'].includes(await broker.confirm().answer), 'Request while locked');
    Main.sessionMode.popMode('unlock-dialog');
    await until(prompt, 'Unlock did not restore the extension');
    request = broker.confirm({title: 'Disable'});
    await shown('Disable');
    Main.extensionManager.disableExtension('agents@a5os');
    equal(await request.answer, 'closed', 'Disable');
    Main.extensionManager.enableExtension('agents@a5os');
    await until(prompt, 'Re-enable did not work');
    // The broker leaves the bus, or loses its name to another program.
    broker.confirm({title: 'Exit'});
    await shown('Exit');
    broker.bus.close_sync(null);
    await until(() => !dialog(), 'The dialog outlived the broker');
    const next = new Broker();
    request = next.confirm({title: 'Replaced'});
    await shown('Replaced');
    Gio.bus_unown_name(next.name);
    equal(await request.answer, 'closed', 'Broker without its name');
    check(!dialog(), 'The dialog outlived the name');
}

export async function test() {
    // The cases "pacing" and "block" test when a client may ask.
    calm();
    const broker = await requests();
    await queue(broker);
    await refusals(broker);
    await interruptions(broker);
}
