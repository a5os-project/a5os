// Clients in ordinary terminals, with real windows.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {action, actions, close, expand, indicator, row} from '../menu.js';
import {check, click, equal, extension, texts, until, wait} from '../support.js';
import {Manager, seconds} from '../systemd.js';

const window = title => global.get_window_actors().map(actor => actor.meta_window)
    .find(candidate => candidate.title === title);
const sources = () => Main.messageTray.getSources();
const notices = () => sources().flatMap(source => source.notifications).map(notice => notice.title);

async function launch(name) {
    const child = Gio.Subprocess.new(['/usr/bin/python3', '-I',
        extension().dir.get_parent().resolve_relative_path('agents-test@local/terminal.py').get_path(), name],
    Gio.SubprocessFlags.NONE);
    const file = `${GLib.get_home_dir()}/${name}.pid`;
    await until(() => window(name) && GLib.file_test(file, GLib.FileTest.EXISTS), `${name} did not open`, 15000);
    await until(() => global.display.focus_window === window(name), `${name} has no focus`);
    const [, pid] = GLib.file_get_contents(file);
    return [child, Number(new TextDecoder().decode(pid))];
}

export async function test() {
    const manager = new Manager();
    manager.start();
    const [terminal, pid] = await launch('Terminal');
    const [other] = await launch('Other');
    sources().forEach(source => source.destroy());
    const codex = manager.client(pid, 'Codex in site');
    const gone = manager.client(4194305, 'Claude in docs');
    await until(() => indicator().visible, 'No indicator');
    codex.status('waiting', 'Which one?');
    await until(() => notices().length, 'No notification behind another window');
    equal(notices(), ['Codex in site is waiting for you'], 'Notification');
    await expand('Codex in site');
    equal(actions('Codex in site').map(item => item.label.text),
        ['Full access to your files', 'Show Terminal'], 'Client actions');
    await click(action('Codex in site', 'Show Terminal'));
    await until(() => global.display.focus_window === window('Terminal'), 'The terminal did not get focus');

    // The person already looks at this terminal.
    codex.status('working', '', seconds() - 100);
    await wait(100);
    codex.status('waiting', 'And now?');
    await wait(100);
    codex.status('working', '', seconds() - 100);
    await wait(100);
    codex.status('done');
    await wait(300);
    equal(notices(), [], 'Notification for the focused terminal');
    await expand('Codex in site');
    check(texts(row('Codex in site'))[1].startsWith('Done'), 'The row missed a state');
    await expand('Claude in docs');
    await click(action('Claude in docs', 'Show Terminal'));
    await until(() => notices().includes('Could not find the terminal of Claude in docs'), 'No error');
    await close();
    gone.remove();
    terminal.force_exit();
    other.force_exit();
    await until(() => !window('Terminal'), 'The window stayed');
}
