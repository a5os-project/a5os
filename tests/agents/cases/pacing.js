// How often clients can interrupt a person. One minute lasts 0.4 seconds here.
import GLib from 'gi://GLib';

import {Broker, LIMITS, title} from '../dialog.js';
import {check, equal, tap, until, wait} from '../support.js';

const MINUTE = 0.4;
const time = () => GLib.get_monotonic_time() / GLib.USEC_PER_SEC;
let count = 0;

// Ask a new question as often as allowed. "react" is what happens to each dialog.
async function pester(broker, end, clients, react) {
    const result = {dialogs: 0, seconds: 0};
    while (time() < end) {
        const request = broker.confirm({...clients[count % clients.length], title: `Question ${++count}`});
        const name = `Question ${count}`;
        await until(() => request.result || title() === name, 'No answer and no dialog', 60000);
        if (!request.result) {
            const start = time();
            result.dialogs++;
            await react(request);
            await request.answer;
            result.seconds += time() - start;
        }
        // Refusals this far apart never caused a pause before.
        await wait(1050 * MINUTE);
    }
    return result;
}

async function hour(broker) {
    const minutes = values => values.map(value => value * MINUTE);
    const [idle, long, again, quiet] = minutes([1, 3, 10, 60]);
    // The last two are the names of an older version.
    Object.assign(LIMITS, {idle, shown: long, again, quiet, wait: quiet, pauses: minutes([0, 5, 15, 60]),
        burst: idle, pause: 5 * MINUTE});
    const end = time() + quiet;
    const refuse = () => tap('Escape');
    // The others go on asking all the time, so this one waits for its turn only.
    const patient = (async () => {
        await wait(30 * MINUTE * 1000);
        const request = broker.confirm({workspace: 'patient', title: 'Patient'});
        await until(() => request.result || title() === 'Patient', 'No turn', 60000);
        check(!request.result, `Others silenced a workspace: ${request.result}`);
        await broker.withdraw(request.id);
    })();
    const [refused, ignored, withdrawn, renamed] = await Promise.all([
        pester(broker, end, [{workspace: 'refused'}], refuse),
        pester(broker, end, [{workspace: 'ignored'}], () => {}),
        pester(broker, end, [{workspace: 'withdrawn'}], async request => {
            await wait(100);
            await broker.withdraw(request.id);
        }),
        // A client outside a sandbox can claim any name.
        pester(broker, end, ['a', 'b', 'c', 'd', 'e'].map(client => ({client})), refuse),
    ]);
    const numbers = Object.entries({refused, ignored, withdrawn, renamed})
        .map(([name, {dialogs, seconds}]) => `${name} ${dialogs} (${Math.round(100 * seconds / quiet)} % of the time)`);
    print(`AGENTS dialogs in one hour: ${numbers.join(', ')}`);
    await patient;
    equal([refused, ignored, withdrawn].map(({dialogs}) => dialogs), [4, 4, 4], 'Dialogs of one workspace in an hour');
    check(renamed.dialogs <= 12, `${renamed.dialogs} dialogs of a client that changes its name`);
}

export async function test() {
    await hour(new Broker());
}
