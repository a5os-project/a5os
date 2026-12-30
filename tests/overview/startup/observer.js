import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const delay = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));

// Report the desktop a user would see, some time after both startup and the
// last extension. Then check that the overview still opens on request.
export default class Observer extends Extension {
    enable() {
        this._run().then(() => print('START PASS')).catch(error => print(`START FAIL ${error.message}`))
            .finally(() => Gio.bus_own_name_on_connection(Gio.DBus.session, 'org.a5os.StartTest.Done',
                Gio.BusNameOwnerFlags.NONE, null, null));
    }

    async _run() {
        const {layoutManager, overview, sessionMode, uiGroup} = Main;
        const state = () => `overview ${overview.visible}, opacity ${uiGroup.opacity}, scale ${uiGroup.scale_x}, ` +
            `hasOverview ${sessionMode.hasOverview}, modal ${Main.modalCount}`;
        const check = (condition, reason) => {
            if (!condition)
                throw new Error(`${reason}: ${state()}`);
        };
        const {enable_animations: animations} = St.Settings.get();
        print(`START observer loaded, starting ${layoutManager._startingUp}, animations ${animations}, ${state()}`);
        for (let count = 0; count < 200 && layoutManager._startingUp; count++)
            await delay(50);
        await delay(900);
        check(!layoutManager._startingUp, 'Startup did not finish');
        check(!overview.visible, 'The session opened in the overview');
        check(uiGroup.opacity === 255 && uiGroup.scale_x === 1, 'The desktop stayed hidden');
        check(sessionMode.hasOverview && Main.modalCount === 0, 'Startup left a restriction');
        overview.show();
        await delay(900);
        check(overview.visible, 'The overview no longer opens');
        overview.hide();
        await delay(900);
        check(!overview.visible, 'The overview does not close');
    }

    disable() {}
}
