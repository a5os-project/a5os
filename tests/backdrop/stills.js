import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const wait = ms => new Promise(resolve => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, ms, resolve));

// Record the first frame of every background for the cards of the picker.
async function run() {
    while (Main.layoutManager._startingUp || Main.overview.visible)
        await wait(50);
    const live = Extension.lookupByUUID('backdrop@a5os');
    const prefs = new Gio.Settings({schema_id: 'org.a5os.backdrop'});
    Main.layoutManager.panelBox.hide();
    prefs.set_double('speed', 0);
    prefs.set_boolean('enabled', true);
    while (!live.catalog)
        await wait(50);
    for (const scene of Object.keys(live.catalog.scenes)) {
        prefs.set_string('scene', scene);
        while (live.scene !== scene)
            await wait(20);
        await wait(150);
        const file = Gio.File.new_for_path(`${GLib.getenv('OUT')}/${scene}.png`);
        const stream = file.replace(null, false, Gio.FileCreateFlags.NONE, null);
        await new Shell.Screenshot().screenshot(false, stream);
        stream.close(null);
    }
    print('BACKDROP PASS');
}

export default class Stills extends Extension {
    enable() {
        run().catch(error => logError(error, 'BACKDROP FAIL')).finally(() =>
            Gio.bus_own_name(Gio.BusType.SESSION, 'org.a5os.BackdropTest.Done', Gio.BusNameOwnerFlags.NONE, null, null, null));
    }

    disable() {}
}
