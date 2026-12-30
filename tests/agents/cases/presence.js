// The menu, its states and its actions against a mock systemd manager.
import {action, actions, close, expand, indicator, menu, names, open, presence, row, rows} from '../menu.js';
import {capture, check, click, commands, equal, extension, inside, narrow, styles, tap, texts, until, wait}
    from '../support.js';
import {Manager, seconds} from '../systemd.js';

async function states(manager) {
    const start = seconds() - 1000;
    const tests = manager.workspace('ui-tests', 'desktop', {started: start});
    const index = manager.workspace('index-tests', 'start', {started: start});
    manager.workspace('mcp-0b8f7c0e-8d5e-4f5a-9b0a-0d6f5b1f2a3c', 'temporary');
    const codex = manager.client(4242, 'Codex in site', {started: start});
    manager.workspace('fix-parser', 'start', {}, '--sandbox');
    index.status('working', '', seconds() - 720);
    codex.status('done', '', seconds() - 200);
    await until(() => presence()._units.running.length === 5, 'Missing units');
    tests.status('waiting', 'Which database should I use?');
    await until(() => indicator().accessible_name === 'Agents, 1 waiting, 4 running', 'Waiting count');
    equal(presence()._count.visible, !narrow(), 'Count visibility');
    await open();
    equal(names(), ['ui-tests', 'index-tests', 'fix-parser', 'Temporary desktop', 'Codex in site'], 'Order');
    equal(rows().map(item => texts(item)[1]),
        ['Waiting for you', 'Working · 12 min', 'Running', 'Running', 'Done · 3 min'], 'States');
    equal(texts(row('ui-tests'))[2], '“Which database should I use?”', 'Message');
    equal(row('ui-tests').accessible_name, 'ui-tests, Waiting for you, “Which database should I use?”', 'Row name');
    check(rows().every(inside), 'A row is off screen');
    await styles(async style => {
        await open();
        await expand('ui-tests');
        await capture(`menu-${style}`);
        await close();
    });
    await expand('fix-parser');
    equal(actions('fix-parser')[0].label.text, 'Sandboxed\nIts access is unknown', 'Access without a policy');
    await expand('Codex in site');
    equal(actions('Codex in site')[0].label.text, 'Full access to your files', 'Client access');

    // Anything else is not a state. Text is never markup.
    for (const text of ['thinking 1 hello', 'waiting', 'waiting soon x', 'done -5 x']) {
        tests.set({StatusText: text});
        await until(() => texts(row('ui-tests'))[1] === 'Running', `Accepted “${text}”`);
        tests.status('waiting');
        await until(() => texts(row('ui-tests'))[1] === 'Waiting for you', 'State did not return');
    }
    tests.status('waiting', '<b>bold</b> &amp;\u202eabc\nnext \u200b');
    await until(() => texts(row('ui-tests'))[2] === '“<b>bold</b> &amp;abc next”', 'Message not plain');
    const label = [...presence()._rows.values()].find(r => r.item === row('ui-tests'))._message;
    const {height} = label;
    tests.status('waiting', 'word '.repeat(60));
    await until(() => texts(row('ui-tests'))[2]?.endsWith('…”'), 'Long message');
    await wait(100);
    check(Math.abs(label.height - 2 * height) <= 2, `Message height ${label.height} for lines of ${height}`);
    check(texts(row('ui-tests'))[2].length <= 122, 'Message not limited');
    await capture('menu-long');
    // A claimed time stays between the unit's start and now.
    tests.status('working', '', seconds() + 90000);
    await until(() => texts(row('ui-tests'))[1] === 'Working', 'Accepted a future time');
    tests.status('done', '', 5);
    await until(() => texts(row('ui-tests'))[1] === 'Done · 16 min', 'Accepted a time before the start');
    // A repeated report keeps the time of the first.
    index.status('working', 'again');
    await until(() => texts(row('index-tests'))[2] === '“again”', 'Second report');
    equal(texts(row('index-tests'))[1], 'Working · 12 min', 'Repeated report');
    // Rows keep their place while the menu is open.
    equal(names()[0], 'ui-tests', 'Row moved under the pointer');
    index.remove();
    await until(() => !row('index-tests'), 'Row stayed after its unit');
    await close();
}

async function launches() {
    await expand('ui-tests');
    await click(action('ui-tests', 'View'));
    await until(() => commands().length === 1, 'View did not start');
    equal(commands()[0], 'agent-view|ui-tests', 'View command');
    check(!menu().isOpen, 'The menu stayed open');
    await expand('ui-tests');
    await click(action('ui-tests', 'Take Control'));
    await until(() => commands().length === 2, 'Take Control did not start');
    equal(commands()[1], 'agent-view|ui-tests|--control', 'Take Control command');
    await wait(300);
    // The same with the keyboard only.
    await open();
    indicator().grab_key_focus();
    for (let i = 0; i < 12 && global.stage.key_focus !== row('ui-tests'); i++)
        await tap('Down');
    check(global.stage.key_focus === row('ui-tests'), 'Arrow keys did not reach a row');
    await tap('Right');
    await wait(400);
    for (let i = 0; i < 6 && global.stage.key_focus !== action('ui-tests', 'Open Terminal'); i++)
        await tap('Down');
    await tap('Return');
    await until(() => commands().length === 3, 'Open Terminal did not start');
    check(/^xdg-terminal-exec\|.*\/agent-attach\|ui-tests$/.test(commands()[2]), commands()[2]);
}

async function stopping(manager) {
    const {TIMES} = await import(`${extension().dir.get_uri()}/presence.js`);
    TIMES.force = 3;
    const dialog = () => extension()._prompt._dialog;
    const unit = manager.units.get('a5os-agent-ui-tests.service');
    const stops = () => manager.calls.filter(call => /^(Stop|Kill)/.test(call));
    const ask = async () => {
        await expand('ui-tests');
        await click(action('ui-tests', 'Stop…'));
        await until(dialog, 'Stop did not ask');
        await wait(800);
    };
    await ask();
    check(!menu().isOpen, 'The menu stayed open');
    equal(texts(dialog().dialogLayout), ['Stop “ui-tests”?', 'Its commands and apps end now. Unsaved changes in ' +
        'them are lost. Files already saved stay where they are.', 'Cancel', 'Stop'], 'Stop question');
    await capture('stop');
    await tap('Return');
    await until(() => !dialog(), 'Cancel did not close');
    equal(stops(), [], 'Cancelled stop');
    await ask();
    await click(dialog().buttonLayout.get_children()[1]);
    await until(() => stops().length, 'Nothing stopped');
    equal(stops(), ['Stop a5os-agent-ui-tests.service replace'], 'Stop call');
    await expand('ui-tests');
    equal(texts(row('ui-tests'))[1], 'Stopping…', 'Stopping state');
    equal(actions('ui-tests').length, 1, 'Actions while stopping');
    await until(() => action('ui-tests', 'Force Stop'), 'No Force Stop');
    await capture('force-stop');
    await click(action('ui-tests', 'Force Stop'));
    await until(() => stops().length === 2, 'Force Stop did nothing');
    equal(stops()[1], 'Kill a5os-agent-ui-tests.service all 9', 'Force Stop call');
    unit.remove();
    // The question closes with its unit, so it cannot stop a new one.
    manager.workspace('ui-tests', 'desktop');
    await wait(300);
    await ask();
    manager.units.get('a5os-agent-ui-tests.service').remove();
    await until(() => !dialog(), 'The question outlived its workspace');
    manager.workspace('ui-tests', 'desktop');
    await expand('Temporary desktop');
    equal(actions('Temporary desktop').map(item => item.label.text),
        ['Full access to your files', 'View', 'Take Control', 'Stop…'], 'Temporary desktop actions');
    await expand('Codex in site');
    check(!action('Codex in site', 'Stop…'), 'Offered to stop a client');
    await close();
    equal(stops().length, 2, 'Unexpected stop calls');
}

export async function test() {
    const manager = new Manager();
    manager.start();
    await states(manager);
    await launches();
    await stopping(manager);
}
