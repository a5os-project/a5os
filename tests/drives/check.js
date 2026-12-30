import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Component as Automount} from './automountManager.js';
import {Component as Autorun} from './autorunManager.js';
import {Drives} from './drives.js';
import {
    apps, assert, calls, cards, device, dialogs, monitor, screenShield, session, sessionMode,
} from './fixture.js';

function card(...labels) {
    const [item] = cards;
    assert(cards.size === 1 && [...item.actions.keys()].join() === labels.join(),
        `Expected one notification with [${labels}]`);
    return item;
}

function request(method) {
    assert(calls.length === 1 && calls[0].method === method, `Expected one ${method}`);
    const call = calls.shift();
    if (method !== 'launch')
        assert(call.flags === 0, 'force flag');
    return call;
}

function idle() {
    assert(!calls.length && !cards.size && !dialogs.size, 'unexpected outstanding work');
}

function attached(d = device()) {
    d.volume.current = d.mount;
    monitor.emit('mount-added', d.mount);
    return d;
}

const automount = new Automount();
const autorun = new Autorun();
const checkVolume = automount._checkAndMountVolume;
const mountAdded = autorun._onMountAdded;
const drives = new Drives();
automount.enable();
autorun.enable();
drives.enable();
const settings = automount._settings;
settings.set_boolean('automount', true);
settings.set_boolean('autorun-never', false);

// GNOME mounts an existing volume silently during login and after unlock.
const startup = device();
monitor.get_volumes = () => [startup.volume];
const context = GLib.MainContext.default();
while (context.pending())
    context.iteration(false);
const startupMount = request('mount');
assert(!startupMount.op, 'unexpected startup password dialog');
attached(startup);
startupMount.finish();
idle();

// Actual GNOME handlers were bound before our overrides. A second signal
// while the password prompt is up must not start another mount.
const first = device();
monitor.emit('volume-added', first.volume);
monitor.emit('volume-added', first.volume);
assert(!cards.size && dialogs.size === 1, 'duplicate automatic prompt');
const automatic = request('mount');
attached(first);
attached(first);
automatic.finish();
await Promise.resolve();
assert(!dialogs.size && !calls.length, 'automatic unlock, sniff or launch');
const ready = card('Open in Files', 'Eject');
ready.click();
const launch = request('launch');
assert(launch.flags.length === 1 && launch.flags[0] === 'file:///media/test/Travel%201',
    'wrong Harbor URI');
launch.finish();
await Promise.resolve();
monitor.emit('volume-removed', first.volume);
idle();

settings.set_boolean('automount', false);
const manual = device();
monitor.emit('volume-added', manual.volume);
assert(!calls.length, 'automount preference ignored');
card('Mount').click('Mount');
const mount = request('mount');
assert(mount.op && dialogs.size === 1, 'missing Shell mount operation');
mount.finish();
await Promise.resolve();
attached(manual);
card('Open in Files', 'Eject').click('Eject');
const eject = request('eject');
manual.volume.current = null;
monitor.emit('mount-removed', manual.mount);
eject.finish();
await Promise.resolve();
monitor.emit('volume-removed', manual.volume);
assert(card().body === 'Drive ejected', 'missing eject result');
card().destroy();
idle();

const usb = device();
usb.mount.can_eject = () => false;
usb.drive.can_stop = () => true;
attached(usb);
card('Open in Files', 'Eject').click('Eject');
const stop = request('stop');
monitor.emit('volume-removed', usb.volume);
assert(!stop.cancellable.is_cancelled(), 'cancelled in-flight USB eject');
stop.finish();
await Promise.resolve();
assert(card().body === 'Drive ejected', 'missing USB eject result');
card().destroy();
idle();

settings.set_boolean('automount', true);
const optOut = device();
optOut.volume.should_automount = () => false;
monitor.emit('volume-added', optOut.volume);
card('Mount').click('Mount');
request('mount').finish(new GLib.Error(Gio.IOErrorEnum, Gio.IOErrorEnum.CANCELLED, 'Cancelled'));
await Promise.resolve();
monitor.emit('volume-removed', optOut.volume);
idle();

const multi = device();
multi.drive.get_volumes = () => [multi.volume, {get_mount: () => ({})}];
attached(multi);
card('Open in Files', 'Unmount').click('Unmount');
request('unmount').finish(new GLib.Error(Gio.IOErrorEnum, Gio.IOErrorEnum.BUSY, 'Busy'));
await Promise.resolve();
assert(card().body.includes('Close'), 'missing busy feedback');
monitor.emit('mount-removed', multi.mount);
idle();

const removed = attached();
const stale = card('Open in Files', 'Eject').actions.get('Open in Files');
removed.mount.get_volume = () => null;
monitor.emit('mount-removed', removed.mount);
stale();
idle();

const noHarbor = attached();
const lookup = apps.lookup_app;
apps.lookup_app = () => null;
card('Open in Files', 'Eject').click('Open in Files');
await Promise.resolve();
assert(card().body.includes('Files'), 'missing launcher feedback');
apps.lookup_app = lookup;
monitor.emit('mount-removed', noHarbor.mount);
idle();

const shadow = device();
shadow.mount.is_shadowed = () => true;
attached(shadow);
const hidden = device();
hidden.mount.get_root = () => Gio.File.new_for_path('/media/.hidden');
attached(hidden);
const external = device();
external.mount.get_root = () => Gio.File.new_for_uri('mtp://test');
attached(external);
idle();

const inactive = device();
session.SessionIsActive = false;
monitor.emit('volume-added', inactive.volume);
attached(inactive);
session.SessionIsActive = true;
automount._inhibited = true;
monitor.emit('volume-added', device().volume);
automount._inhibited = false;
idle();

settings.set_boolean('automount', false);
monitor.emit('volume-added', device().volume);
card('Mount').click('Mount');
const cancelled = request('mount');
screenShield.locked = true;
screenShield.emit('locked-changed');
assert(cancelled.cancellable.is_cancelled(), 'mount still running while locked');
cancelled.finish(new Error('late result'));
await Promise.resolve();
monitor.emit('volume-added', device().volume);
attached();
screenShield.locked = false;
idle();

attached();
const oldAction = card('Open in Files', 'Eject').actions.get('Eject');
sessionMode.isLocked = true;
sessionMode.emit('updated');
sessionMode.isLocked = false;
oldAction();
idle();

const unplug = device();
monitor.emit('volume-added', unplug.volume);
card('Mount').click('Mount');
const interrupted = request('mount');
monitor.emit('volume-removed', unplug.volume);
assert(interrupted.cancellable.is_cancelled(), 'unplug did not cancel');
interrupted.finish();
await Promise.resolve();
idle();

attached();
card('Open in Files', 'Eject').click('Eject');
const pending = request('eject');
attached();
drives.disable();
assert(pending.cancellable.is_cancelled(), 'disable did not cancel');
assert(automount._checkAndMountVolume === checkVolume && autorun._onMountAdded === mountAdded,
    'native methods not restored');
drives.enable();
pending.finish();
await Promise.resolve();
idle();
drives.disable();
autorun.disable();
automount.disable();
assert(!monitor.handlers.size && !sessionMode.handlers.size && !screenShield.handlers.size,
    'signal handlers leaked');
print('PASS GNOME Shell removable drive integration (simulated devices)');
