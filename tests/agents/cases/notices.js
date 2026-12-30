// Notifications for agents that wait, finish or run out of memory.
import Gio from 'gi://Gio';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {banners, capture, check, click, commands, equal, extension, move, styles, tap, until, wait}
    from '../support.js';
import {Manager, seconds} from '../systemd.js';

const {TIMES} = await import(`${extension().dir.get_uri()}/presence.js`);
const defaults = {...TIMES};
const tray = Main.messageTray;
const source = () => tray.getSources().find(entry => entry.title === 'Agents');
const notices = () => source()?.notifications.map(notice => [notice.title, notice.body]) ?? [];
const banner = () => tray._notification?.title;
const button = () => Main.panel.statusArea['a5os-agents'];

async function dismiss() {
    source()?.destroy();
    await until(() => !tray._notification && !tray._banner, 'The banner stayed');
}

export async function test() {
    // Notifications from the start of the session would hold up the queue.
    tray.getSources().forEach(entry => entry.destroy());
    await until(() => !tray._banner, 'An unrelated banner stayed');
    const manager = new Manager();
    manager.workspace('found', 'start', {status: `waiting ${seconds()} Old question`});
    manager.start();
    await until(() => button().accessible_name === 'Agents, 1 waiting', 'Missing state');
    equal(notices(), [], 'Notification for a state found at login');

    const tests = manager.workspace('ui-tests', 'desktop', {started: seconds() - 600});
    const codex = manager.client(4242, 'Codex in site');
    await wait(300);
    tests.status('working');
    await wait(200);
    equal(notices(), [], 'Notification while working');
    tests.status('waiting', 'Which <b>database</b> should I use?');
    await until(() => banner(), 'No banner');
    equal(notices(), [['ui-tests is waiting for you', '“Which <b>database</b> should I use?”']], 'Waiting');
    check(source().notifications[0].urgency === 1 && !source().notifications[0].sound, 'Urgency or sound');
    await wait(400);
    await capture('waiting');
    equal(source().notifications[0].actions.map(action => action.label), ['View'], 'Action');

    // A change within 30 seconds updates the same notification without a banner.
    const [first] = source().notifications;
    // Shell keeps a banner until it has seen some activity.
    await move(button());
    await until(() => !tray._banner, 'The banner stayed', 9000);
    tests.status('waiting', 'Which port?');
    await until(() => first.body === '“Which port?”', 'No update');
    tests.status('working');
    await until(() => !notices().length, 'Notification for a state that is over');
    tests.status('waiting', 'Which host?');
    await until(() => notices().length === 1, 'No list entry');
    await wait(400);
    check(!tray._banner, 'A second banner within 30 seconds');
    TIMES.banner = 0;
    tests.status('waiting', 'Which name?');
    await until(() => banner() === 'ui-tests is waiting for you', 'No banner after 30 seconds');
    source().notifications[0].activate();
    await until(() => commands().length, 'Activation did nothing');
    equal(commands()[0], 'agent-view|ui-tests', 'Activation');
    await until(() => !notices().length && !tray._banner, 'The notification stayed after its action');

    // Short work ends quietly. Opening the menu removes what is left.
    codex.status('working', '', seconds() - 30);
    await wait(100);
    codex.status('done');
    await wait(300);
    equal(notices(), [], 'Notification after 30 seconds of work');
    codex.status('working', '', seconds() - 90);
    await wait(100);
    codex.status('done', 'All tests pass');
    await until(() => notices().length, 'No notification after long work');
    equal(notices(), [['Codex in site is done', '“All tests pass”']], 'Done');
    await click(button());
    await until(() => button().menu.isOpen && !notices().length, 'Opening the menu kept the notification');
    await tap('Escape');
    await wait(300);

    // Do Not Disturb keeps the entry. Full screen delays the banner.
    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.notifications'});
    settings.set_boolean('show-banners', false);
    tests.status('working');
    await wait(100);
    tests.status('waiting', 'Quiet?');
    await until(() => notices().length, 'No entry during Do Not Disturb');
    await wait(500);
    equal(banners(), [], 'Banner during Do Not Disturb');
    settings.set_boolean('show-banners', true);
    await dismiss();
    const original = global.display.get_monitor_in_fullscreen;
    let full = true;
    global.display.get_monitor_in_fullscreen = () => full;
    global.display.emit('in-fullscreen-changed');
    tests.status('waiting', 'Full?');
    await until(() => notices().length, 'No entry during full screen');
    await wait(500);
    equal(banners(), [], 'Banner over full screen');
    full = false;
    global.display.emit('in-fullscreen-changed');
    await until(() => banner(), 'No banner after full screen');
    global.display.get_monitor_in_fullscreen = original;

    // The notification goes with its unit, unless the unit ran out of memory.
    tests.remove();
    await until(() => !notices().length, 'The notification outlived its workspace');
    const memory = manager.workspace('build', 'desktop');
    await wait(300);
    memory.set({Result: 'oom-kill', ActiveState: 'failed'});
    memory.remove();
    await until(() => notices().length, 'No notification about memory');
    equal(notices(), [['build ran out of memory and stopped', '']], 'Out of memory');
    await wait(500);
    equal(notices().length, 1, 'The notification about memory disappeared');
    await dismiss();
    await styles(async style => {
        codex.status('working');
        await wait(100);
        codex.status('waiting', 'May I replace the configuration in site/config and restart the server?');
        await until(() => banner(), 'No banner');
        await wait(300);
        await capture(`banner-${style}`);
        await dismiss();
    });
    Object.assign(TIMES, defaults);

    // Nothing reaches the lock screen, and unlocking brings no banners.
    codex.status('working');
    await wait(100);
    codex.status('waiting', 'Secret?');
    await until(() => notices().length, 'No notification before the lock');
    Main.sessionMode.pushMode('unlock-dialog');
    await until(() => !source(), 'A notification reached the lock screen');
    Main.sessionMode.popMode('unlock-dialog');
    await until(() => button()?.accessible_name === 'Agents, 2 waiting', 'States after unlock');
    await wait(400);
    equal(notices(), [], 'Notification after unlock');
}
