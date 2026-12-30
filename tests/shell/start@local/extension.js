import Gio from 'gi://Gio';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {startOnDesktop} from './start.js';

// Tests that load single components start on the desktop, as overview@a5os
// arranges in the full session. The checks copy its start.js next to this file.
// Shell drops every shortcut until its start is complete, so a check that sends
// input waits for org.a5os.TestDesktop and not only for org.gnome.Shell.
export default class Start extends Extension {
    enable() {
        startOnDesktop();
        const {layoutManager} = Main;
        const ready = () => {
            this._name ??= Gio.bus_own_name(Gio.BusType.SESSION, 'org.a5os.TestDesktop',
                Gio.BusNameOwnerFlags.NONE, null, null, null);
        };
        if (layoutManager._startingUp)
            layoutManager.connectObject('startup-complete', ready, this);
        else
            ready();
    }

    disable() {
        Main.layoutManager.disconnectObject(this);
        if (this._name)
            Gio.bus_unown_name(this._name);
        this._name = null;
    }
}
