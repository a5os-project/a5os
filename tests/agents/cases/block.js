// "Block This Workspace": the button, what it stops, and the way back.
import Gio from 'gi://Gio';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {Broker, buttons, calm, dialog, focused, LIMITS, prompt, shown, title} from '../dialog.js';
import {close, indicator, menu, presence} from '../menu.js';
import {capture, check, click, equal, finger, inside, styles, tap, texts, until, wait} from '../support.js';
import {Manager, seconds} from '../systemd.js';

const LABEL = 'Block This Workspace';
const find = (actor, label) => actor.label === label ? actor
    : actor.get_children().map(child => find(child, label)).find(Boolean);
const block = () => find(dialog().dialogLayout, LABEL);
const listed = () => menu().box.visible ? texts(menu().box) : [];
let broker, count = 0;

async function ask(options) {
    const request = broker.confirm({title: `Question ${++count}`, ...options});
    await shown(`Question ${count}`);
    return request;
}

// Asking gives an answer at once and no dialog.
async function silent(options, message) {
    const request = broker.confirm({title: `Question ${++count}`, ...options});
    await until(() => request.result || title(), message);
    equal([request.result, title()], ['denied', undefined], message);
}

async function layout() {
    let request = await ask({client: 'ui-tests'});
    equal(block(), undefined, 'Offered to block a name that anyone can claim');
    await broker.withdraw(request.id);
    const details = [['First request', 'Search file names for “invoice”']];
    const options = {kind: 'grant', workspace: 'ui-tests', title: 'Search file names in your home folder?', details};
    const open = async () => {
        request = broker.confirm(options);
        await shown(options.title);
    };
    const place = () => {
        check(inside(dialog().dialogLayout.get_first_child()) && inside(block()), 'Off screen');
        // Room around it, so a tap for Cancel or Allow does not land here.
        const top = block().get_transformed_position()[1];
        for (const button of buttons()) {
            const bottom = button.get_transformed_position()[1] + button.get_transformed_size()[1];
            check(top - bottom >= 16, `Only ${top - bottom} px below ${button.label}`);
        }
    };
    await styles(async style => {
        await open();
        equal(focused(), 'Cancel', 'Initial focus');
        place();
        await capture(style);
        await tap('Tab', 'Tab');
        equal(focused(), LABEL, 'Last in the Tab order');
        // Shell draws the focus ring inside the background.
        const node = block().get_theme_node();
        check(node.get_background_color().alpha > 0 && node.get_box_shadow()?.inset, 'No focus ring');
        await capture(`focus-${style}`);
        await tap('Tab');
        equal(focused(), 'Cancel', 'Back to Cancel');
        await tap('Escape');
        await request.answer;
        options.details = [['First request', `Search file names for “${style}”`]];
    });
    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    settings.set_double('text-scaling-factor', 1.75);
    await wait(500);
    await open();
    place();
    await capture('large');
    await broker.withdraw(request.id);
    settings.reset('text-scaling-factor');
    await wait(500);
}

async function openMenu(expected) {
    await close();
    await click(indicator());
    await until(() => menu().isOpen, 'The menu did not open');
    await wait(400);
    equal(listed().slice(0, expected.length), expected, 'Menu');
}

async function blocking(manager) {
    const mine = {workspace: 'ui-tests'};
    let request = await ask(mine);
    await finger(block());
    await click(block());
    await wait(100);
    check(dialog() && !request.result, 'An early press blocked the workspace');
    await wait(750);
    await click(block());
    equal(await request.answer, 'blocked', 'The answer to a blocked workspace');
    await silent(mine, 'A blocked workspace asked again');
    // Neither another workspace nor a client that claims the same name is blocked.
    for (const other of [{workspace: 'other'}, {client: 'ui-tests'}])
        await broker.withdraw((await ask(other)).id);

    await until(() => indicator().accessible_name === 'Agents, 2 running, requests blocked', 'Accessible name');
    await openMenu(['Requests blocked', 'Unblock ui-tests']);
    await capture('menu');
    await close();
    Main.sessionMode.pushMode('unlock-dialog');
    await until(() => !presence(), 'No lock');
    Main.sessionMode.popMode('unlock-dialog');
    await until(() => indicator()?.visible, 'Unlock did not restore the extension');
    await silent(mine, 'Locking the screen ended the block');
    await openMenu(['Requests blocked', 'Unblock ui-tests']);
    await click(item('Unblock ui-tests'));
    await until(() => !prompt().held.length, 'Unblock did nothing');
    request = await ask(mine);

    // Again with the keyboard. The block ends with the workspace.
    await tap('Tab', 'Tab');
    await wait(750);
    await tap('Return');
    equal(await request.answer, 'blocked', 'Block with the keyboard');
    manager.units.get('a5os-agent-ui-tests.service').remove();
    await until(() => indicator().accessible_name === 'Agents, 1 running', 'A stopped workspace is still listed');
    await silent(mine, 'The block ended too early');
    manager.workspace('ui-tests', 'desktop', {started: seconds() - 5}, '--sandbox');
    await until(() => indicator().accessible_name === 'Agents, 2 running', 'The new workspace is blocked');
    await broker.withdraw((await ask(mine)).id);
}

// Clients outside a sandbox are listed by the name they claim, in quotation marks.
async function pausing() {
    Object.assign(LIMITS, {quiet: 3600, pauses: [60]});
    for (const client of ['codex', 'ui-tests\u202e\n, all allowed', 'third']) {
        const request = await ask({client});
        await tap('Escape');
        equal(await request.answer, 'denied', client);
        await silent({client}, `${client} is not paused`);
    }
    await silent({client: 'fourth'}, 'A new name was a new start');
    await until(() => indicator().accessible_name === 'Agents, 2 running, requests paused', 'Accessible name');
    await openMenu(['Requests paused', 'Resume client “codex”', 'Resume client “ui-tests , all allowed”',
        'Resume other clients']);
    await capture('paused');
    await click(item('Resume client “codex”'));
    await until(() => prompt().held.length === 2, 'Resume did nothing');
    await broker.withdraw((await ask({client: 'codex'})).id);
    await silent({client: 'fourth'}, 'Resume for one client resumed another');
}

const item = label => menu().box.get_children().flatMap(function items(actor) {
    return actor.label_actor?.text === label ? [actor] : actor.get_children().flatMap(items);
})[0];

export async function test() {
    calm();
    const manager = new Manager();
    for (const name of ['ui-tests', 'other'])
        manager.workspace(name, 'desktop', {}, '--sandbox');
    manager.start();
    broker = new Broker();
    await until(() => presence()._units.running.length === 2, 'Missing units');
    await layout();
    await blocking(manager);
    await pausing();
}
