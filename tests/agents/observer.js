import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {capture, until, wait} from './support.js';

async function run(name) {
    await until(() => !Main.layoutManager._startingUp &&
        Extension.lookupByUUID('agents@a5os')?._presence, 'The extension did not start');
    Main.overview.hide();
    await until(() => !Main.overview.visible, 'Overview still visible');
    await wait(300);
    const {test} = await import(`./cases/${name}.js`);
    await test();
    print(`AGENTS PASS ${name} ${global.stage.width}x${global.stage.height}`);
}

export default class Test extends Extension {
    enable() {
        const name = GLib.getenv('AGENTS_TEST');
        if (this._started || !global.backend.is_headless() || GLib.getenv('WAYLAND_DISPLAY') !== 'agents-test')
            return;
        this._started = true;
        const announce = step => Gio.bus_own_name_on_connection(Gio.DBus.session,
            `org.a5os.AgentsTest.${step}`, Gio.BusNameOwnerFlags.NONE, null, null);
        announce('Started');
        run(name).catch(async error => {
            print(`AGENTS FAIL ${name}: ${error}\n${error.stack}`);
            await capture('failure');
        }).finally(() => announce('Done'));
    }

    disable() {}
}
