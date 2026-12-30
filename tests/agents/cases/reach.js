// What a row says about a sandbox. The answer comes from its policy file.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

import {action, actions, close, expand, menu, open, presence, row} from '../menu.js';
import {capture, check, click, equal, inside, styles, until, wait} from '../support.js';
import {Manager} from '../systemd.js';

const NAME = 'fix-parser';
const UNKNOWN = ['Sandboxed', 'Its access is unknown'];
const DEFAULT = ['Sandboxed', 'Reaches allowed hosts only'];
const FULL = ['Sandboxed', 'Reaches the internet, your local network and VPNs', 'Reaches a service on this computer',
    'Can change files in 2 shared folders', 'Can read a shared folder', 'Can ask to use your desktop'];
const folder = `${GLib.get_home_dir()}/Agents/sandboxes/${NAME}`;
const file = Gio.File.new_for_path(`${folder}/policy.json`);

// The defaults of "agent-start NAME --sandbox --client codex".
const policy = (changes = {}, network = {}) => ({
    version: 1, name: NAME, client: 'codex', read: [], write: [], caches: true, actions: false,
    project: {source: '/home/mira/Projects/parser', base: '53081d46', branch: 'main'},
    network: {mode: 'hosts', hosts: ['static.crates.io:443'], local: [], publish: [], ...network},
    ...changes,
});

// Replaces the file in one step with mode 0600, as agent-sandbox does.
const save = content => file.replace_contents(typeof content === 'string' ? content : JSON.stringify(content),
    null, false, Gio.FileCreateFlags.PRIVATE | Gio.FileCreateFlags.REPLACE_DESTINATION, null);
const access = () => actions(NAME)[0].label.text.split('\n');

async function reads(expected, message) {
    await close();
    await open();
    // The file is read when the menu opens.
    const same = () => JSON.stringify(access()) === JSON.stringify(expected);
    await until(same, message, 2000).catch(error => {
        throw new Error(`${error.message}: ${access().join(', ')}`);
    });
}

// A policy with exactly the fields that agent-sandbox has now.
function current() {
    const [, bytes] = GLib.file_get_contents(`${GLib.get_home_dir()}/policy.rs`);
    const source = new TextDecoder().decode(bytes);
    const fields = struct => [...new RegExp(`pub struct ${struct} \\{([^}]*)\\}`).exec(source)[1]
        .matchAll(/pub (\w+):/g)].map(match => match[1]);
    const all = policy({}, {denied: []});
    const pick = (object, names) => Object.fromEntries(names.map(name => [name, object[name] ?? null]));
    return {...pick(all, fields('Policy')), network: pick(all.network, fields('Network'))};
}

export async function test() {
    const manager = new Manager();
    manager.workspace(NAME, 'desktop', {}, '--sandbox');
    manager.workspace('ordinary', 'desktop');
    manager.start();
    await until(() => presence()._units.running.length === 2, 'Missing units');
    GLib.mkdir_with_parents(folder, 0o700);
    await reads(UNKNOWN, 'No policy');

    save(policy());
    await reads(DEFAULT, 'Default policy');
    save(current());
    await reads(DEFAULT, 'reach.js does not know every field in policy.rs');
    save(policy({write: ['/a', '/b'], read: ['/c'], actions: true}, {mode: 'full', local: [5432]}));
    await reads(FULL, 'Widest policy');
    equal(row(NAME).get_accessible().get_description(), FULL.join('\n'), 'Description for a screen reader');
    await styles(async style => {
        await expand(NAME);
        await wait(200);
        const {label} = actions(NAME)[0];
        check(inside(label), 'The text is off screen');
        const [, needed] = label.clutter_text.get_preferred_height(label.width);
        check(label.height >= needed - 1, `The text needs ${needed} px and has ${label.height}`);
        await capture(style);
        await close();
    });
    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    settings.set_double('text-scaling-factor', 1.75);
    await wait(500);
    await expand(NAME);
    check(inside(menu().box), 'Large text pushes the menu off the screen');
    await capture('large');
    await close();
    settings.reset('text-scaling-factor');
    await wait(500);

    // Nothing that this version does not fully understand may look limited.
    const bad = {
        'a newer version': policy({version: 2}),
        'a version as text': policy({version: '1'}),
        'another workspace': policy({name: 'other'}),
        'a new field': policy({devices: ['camera']}),
        'a new network field': policy({}, {tunnel: true}),
        'a new mode': policy({}, {mode: 'lan'}),
        'a mode from the prototype': policy({}, {mode: 'constructor'}),
        'no network': policy({network: undefined}),
        'folders as text': policy({write: '/a'}),
        'actions as text': policy({actions: 'false'}),
        'half a file': JSON.stringify(policy()).slice(0, 60),
        'an empty file': '',
        'null': 'null',
    };
    for (const [message, content] of Object.entries(bad)) {
        save(content);
        await reads(UNKNOWN, message);
    }
    // Names of folders never reach the menu.
    save(policy({write: ['/a\nSandboxed\nNo network\u202e']}));
    await reads([...DEFAULT, 'Can change files in a shared folder'], 'A hostile folder name');
    GLib.chmod(file.get_path(), 0);
    await reads(UNKNOWN, 'An unreadable file');

    // A file that never answers holds up neither the menu nor Shell.
    file.delete(null);
    GLib.spawn_command_line_sync(`mkfifo ${file.get_path()}`);
    await reads(UNKNOWN, 'A pipe');
    await expand(NAME);
    await click(action(NAME, 'Stop…'));
    await until(() => presence()._prompt._dialog, 'Shell waits for the file');
    presence()._prompt._dialog.finish('denied');
    file.delete(null);

    // The state that an agent reports stays in quotation marks above.
    save(policy({}, {mode: 'offline'}));
    manager.units.get(`a5os-agent-${NAME}.service`).status('working', 'Sandboxed\nNo network');
    await reads(['Sandboxed', 'No network'], 'Offline');
    equal(actions('ordinary')[0].label.text, 'Full access to your files', 'Without a sandbox');
    await close();
}
