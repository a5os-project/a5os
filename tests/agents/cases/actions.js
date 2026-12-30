// The real broker, bridge and dialog together. Only systemd is a mock.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {allow, buttons, dialog, prompt} from '../dialog.js';
import {capture, check, connect, equal, extension, tap, texts, until, wait} from '../support.js';
import {Manager} from '../systemd.js';

const bus = connect();
let count = 0;
// No window is open. The broker sorts its keys.
const NONE = {truncated: false, windows: []};

function call(client, action, args = {}) {
    const request = {result: null};
    request.answer = bus.call('org.a5os.Actions', '/org/a5os/Actions', 'org.a5os.Actions', 'Call',
        new GLib.Variant('(ssss)', [`r${++count}`, client, action, JSON.stringify(args)]), null,
        Gio.DBusCallFlags.NONE, 60000, null).then(reply => JSON.parse(reply.deepUnpack()[0]),
        error => Gio.DBusError.get_remote_error(error)?.split('.').at(-1) ?? `${error}`);
    request.answer.then(result => { request.result = result; });
    return request;
}

// Everything between the title and the buttons.
function body() {
    const all = texts(dialog().dialogLayout);
    return all.slice(1, all.indexOf('Cancel'));
}

async function shown(title) {
    await until(() => dialog() && buttons()[1].get_transformed_position()[0] > 0, `“${title}” did not appear`);
    equal(dialog().label_actor.text, title, 'Title');
    return body();
}

export async function test() {
    const manager = new Manager();
    manager.workspace('ui-tests', 'start', {}, '--sandbox');
    manager.start();
    const broker = Gio.Subprocess.new([extension().dir.resolve_relative_path('../../../../bin/actions').get_path()],
        Gio.SubprocessFlags.NONE);
    await until(() => bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
        'NameHasOwner', new GLib.Variant('(s)', ['org.a5os.Actions']), null, 0, 1000, null).deepUnpack()[0],
    'The broker did not start');

    // A grant asks once and lasts.
    let request = call('label:codex', 'windows.list');
    let lines = await shown('See open windows and their titles?');
    equal(lines[0], 'Asked by a client calling itself “codex”', 'Requester');
    check(lines.at(-1).startsWith('This stays allowed until you revoke it.'), lines.at(-1));
    await capture('real-grant');
    await allow();
    equal(await request.answer, NONE, 'Window list');
    equal(await call('label:codex', 'windows.list').answer, NONE, 'Second call');
    check(!dialog(), 'Asked twice for one permission');

    // A refusal holds, also for the same request under another name.
    request = call('label:codex', 'settings.open', {panel: 'dock'});
    await until(dialog, 'No question about Settings');
    await tap('Escape');
    equal(await request.answer, 'Denied', 'Refusal');
    equal(await call('label:other', 'settings.open', {panel: 'dock'}).answer, 'Denied', 'Repeated request');
    check(!dialog(), 'Asked again after a refusal');

    // A verified sandbox may ask for a change. The broker reads the real value.
    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    request = call('workspace:ui-tests', 'settings.set', {key: 'appearance.style', value: 'light'});
    await until(dialog, 'No question about the style');
    lines = body();
    equal([lines[0], ...lines.slice(-1)],
        ['Asked by the workspace “ui-tests”', 'This allows the change once.'], 'Change');
    equal(lines.slice(1, -1), ['From', 'Dark', 'To', 'Light'], 'Old and new value');
    equal(settings.get_string('color-scheme'), 'prefer-dark', 'Changed before the answer');
    await capture('real-change');
    await allow();
    await request.answer;
    await until(() => settings.get_string('color-scheme') !== 'prefer-dark', 'The change did nothing');
    settings.set_string('color-scheme', 'prefer-dark');

    // The file name tries to look like another one.
    const name = 'invoice\u202efdp.txt';
    const file = Gio.File.new_for_path(`${GLib.get_home_dir()}/${name}`);
    file.replace_contents('text', null, false, Gio.FileCreateFlags.NONE, null);
    request = call('workspace:ui-tests', 'files.open', {uri: file.get_uri()});
    lines = await shown('Open this file in its default app?');
    check(lines.some(line => line.includes('invoice\\u{202e}fdp.txt')), `File name: ${lines}`);
    await capture('real-file');
    await tap('Escape');
    equal(await request.answer, 'Denied', 'Refused file');

    // Locking answers an open question and stops permissions that were given.
    request = call('label:codex', 'settings.open', {panel: 'display'});
    await until(dialog, 'No question before the lock');
    Main.sessionMode.pushMode('unlock-dialog');
    equal(await request.answer, 'Unavailable', 'Question during a lock');
    equal(await call('label:codex', 'windows.list').answer, 'Unavailable', 'Permission during a lock');
    Main.sessionMode.popMode('unlock-dialog');
    await until(prompt, 'Unlock did not restore the extension');
    equal(await call('label:codex', 'windows.list').answer, NONE, 'After unlock');

    // A broker that dies takes its question along.
    call('label:codex', 'settings.open', {panel: 'display'});
    await until(dialog, 'No question before the exit');
    broker.force_exit();
    await until(() => !dialog(), 'The dialog outlived the broker');
}
