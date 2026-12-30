import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {indicator} from '../menu.js';
import {check, until, wait} from '../support.js';
import {Manager} from '../systemd.js';

export async function test() {
    const seat = global.stage.context.get_backend().get_default_seat();
    const pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    pointer.notify_absolute_motion(GLib.get_monotonic_time(), 200, 300);
    const prefs = Main.extensionManager.lookup('panel@a5os').stateObj.getSettings('org.a5os.panel');
    const manager = new Manager();
    const workspace = manager.workspace('build');
    manager.start();
    await until(() => indicator().visible, 'Missing running agent');
    prefs.set_boolean('auto-hide', true);
    const hidden = () => Main.panel.translation_y === 1 - Main.panel.height;
    await until(hidden, 'Running workspace blocked auto-hide');
    workspace.status('waiting');
    await until(() => Main.panel.translation_y === 0, 'Request did not reveal the bar');
    workspace.status('working');
    await until(hidden, 'Answered request blocked auto-hide');
    await wait(600);
    check(hidden(), 'Bar did not stay hidden');
}
