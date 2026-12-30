// Each pause is longer than the last, and nobody pays for another client.
import {Broker, defaults, dialog, LIMITS, prompt, shown, title} from '../dialog.js';
import {check, equal, tap, until, wait} from '../support.js';

let count = 0;

async function growth(broker) {
    Object.assign(LIMITS, defaults, {pauses: [0, 0.6, 1.5, 3], quiet: 2});
    const asks = async (options, message) => {
        const request = broker.confirm({title: `Question ${++count}`, ...options});
        await until(() => request.result || title() === `Question ${count}`, message);
        check(!request.result, `${message}: ${request.result}`);
        await shown(`Question ${count}`);
        return request;
    };
    const refuse = async (options, message) => {
        const request = await asks(options, message);
        await tap('Escape');
        equal(await request.answer, 'denied', message);
    };
    const silent = async (options, message) => {
        const request = broker.confirm({title: `Question ${++count}`, ...options});
        await until(() => request.result || dialog(), message);
        equal([request.result, dialog()], ['denied', null], message);
    };
    const one = {client: 'one'};
    await refuse(one, 'First question');
    await refuse(one, 'Second question');
    await silent(one, 'During the first pause');
    // Nobody pays for another client, not even for one with the same name.
    for (const options of [{client: 'two'}, {client: 'three'}, {workspace: 'one'}])
        await broker.withdraw((await asks(options, JSON.stringify(options))).id);
    await until(() => !prompt().held.length, 'The first pause did not end');
    await refuse(one, 'After the first pause');
    await wait(700);
    await silent(one, 'The second pause is longer');
    // Resume ends the pause and keeps the count.
    prompt().release(prompt().held[0]);
    await refuse(one, 'After Resume');
    await wait(1600);
    await silent(one, 'The pause after Resume is longer still');
    await until(() => !prompt().held.length, 'The last pause did not end');
    await wait(1000);
    await refuse(one, 'Before the quiet time ended');
    await silent(one, 'The count did not fade early');
    await until(() => !prompt().held.length, 'The last pause did not end');
    await wait(2100);
    await refuse(one, 'After a quiet time');
    await refuse(one, 'The count starts again');
    await silent(one, 'And so do the pauses');
}

// Clients outside a sandbox fill all of their places. A workspace still gets
// one, and its turn comes next.
async function places(broker) {
    Object.assign(LIMITS, defaults, {quiet: 0, pauses: [0]});
    const clients = ['a', 'b', 'c', 'd'].map(client => broker.confirm({client, title: `From ${client}`}));
    await shown('From a');
    const late = broker.confirm({workspace: 'late', title: 'Late'});
    await wait(100);
    equal(late.result, null, 'Other clients took the place of a workspace');
    await tap('Escape');
    await shown('Late');
    await broker.withdraw(late.id);
    for (const request of clients)
        await broker.withdraw(request.id);
}

export async function test() {
    const broker = new Broker();
    await growth(broker);
    await places(broker);
}
