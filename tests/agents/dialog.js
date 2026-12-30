// Access to the dialog on screen, and a stand-in for the action broker.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {check, connect, equal, extension, tap, until, wait} from './support.js';

export const {LIMITS} = await import(`${extension().dir.get_uri()}/prompt.js`);
export const defaults = {...LIMITS};
export const prompt = () => extension()._prompt;
export const dialog = () => prompt()._dialog;
export const buttons = () => dialog().buttonLayout.get_children();
export const focused = () => global.stage.key_focus?.label;

// Allow with the keyboard, at a normal speed.
export async function allow() {
    await tap('Tab');
    await wait(750);
    await tap('Return');
}

// A question without the broker, and its answer.
export const change = {
    title: 'Change the desktop style?', asker: 'Asked by a client calling itself “codex”',
    details: [['From', 'Dark'], ['To', 'Light']], note: 'This allows the change once.', accept: 'Allow',
};

export function ask(request = change) {
    const question = prompt().ask(request);
    question.result = null;
    question.answer.then(answer => { question.result = answer; });
    return question;
}

export async function opened(request) {
    const question = ask(request);
    // The buttons have no position before the first layout.
    await until(() => dialog() && buttons()[1].get_transformed_position()[0] > 0, 'No dialog');
    return question;
}

export async function answered(question, expected, message) {
    await until(() => question.result, `${message}: no answer`);
    equal(question.result, expected, message);
    check(!dialog(), `${message}: the dialog stayed`);
    await wait(80);
}

// No client is ever paused.
export const calm = () => Object.assign(LIMITS, {quiet: 0, pauses: [0]});

// A stand-in for the action broker, on its own connection.
export class Broker {
    constructor(name = 'org.a5os.Actions') {
        this.bus = connect();
        this.count = 0;
        if (name)
            this.name = Gio.bus_own_name_on_connection(this.bus, name, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    call(method, variant) {
        const {promise, resolve} = Promise.withResolvers();
        this.bus.call('org.gnome.Shell', '/org/a5os/Agents/Prompt', 'org.a5os.Agents.Prompt', method, variant,
            null, Gio.DBusCallFlags.NONE, 60000, null).then(reply => resolve(reply.deepUnpack()[0]),
            error => resolve(Gio.DBusError.get_remote_error(error)?.split('.').at(-1) ?? `${error}`));
        return promise;
    }

    confirm({id, kind = 'once', client = `client ${this.count}`, workspace = '', title, details} = {}) {
        this.count++;
        const request = {result: null, id: id ?? `r${this.count}`};
        request.answer = this.call('Confirm', new GLib.Variant('(sssssa(ss))', [request.id, kind, client, workspace,
            title ?? `Request ${this.count}`, details ?? [['From', 'Dark'], ['To', 'Light']]]));
        request.answer.then(answer => { request.result = answer; });
        return request;
    }

    withdraw(id) {
        return this.call('Withdraw', new GLib.Variant('(s)', [id]));
    }
}

export const title = () => dialog()?.label_actor.text;
export const shown = expected => until(() => title() === expected && buttons()[1].get_transformed_position()[0] > 0,
    `“${expected}” did not appear`);
