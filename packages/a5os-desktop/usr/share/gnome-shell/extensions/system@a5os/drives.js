import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import {InjectionManager} from 'resource:///org/gnome/shell/extensions/extension.js';
import {Component as Automount} from 'resource:///org/gnome/shell/ui/components/automountManager.js';
import {Component as Autorun} from 'resource:///org/gnome/shell/ui/components/autorunManager.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as MessageTray from 'resource:///org/gnome/shell/ui/messageTray.js';
import {ShellMountOperation} from 'resource:///org/gnome/shell/ui/shellMountOperation.js';

const HARBOR = 'io.github.andershfranzen.Harbor.desktop';

function removable(volume) {
    if (!volume || volume.get_identifier('class') === 'network')
        return false;
    const drive = volume.get_drive();
    return drive?.is_removable() || drive?.is_media_removable() || volume.can_eject();
}

function unlocked() {
    return !Main.sessionMode.isLocked && !Main.sessionMode.isGreeter && !Main.screenShield?.locked;
}

function removal(volume, mount) {
    const drive = volume.get_drive();
    // A one-click action must not eject a sibling partition.
    if (!drive?.get_volumes().some(v => v !== volume && v.get_mount())) {
        const target = [mount, volume, drive].find(device => device?.can_eject());
        if (target)
            return {target, method: 'eject_with_operation', label: _('Eject')};
        if (drive?.can_stop() && drive.get_start_stop_type() === Gio.DriveStartStopType.SHUTDOWN)
            return {target: drive, method: 'stop', label: _('Eject')};
    }
    if (mount.can_unmount())
        return {target: mount, method: 'unmount_with_operation', label: _('Unmount')};
    return null;
}

// Promisifying a GIO prototype would modify other Shell components and
// outlive the extension. Always finish even a cancelled request.
function request(target, method, ...args) {
    return new Promise((resolve, reject) => {
        if (!target)
            throw new Error('Files is unavailable');
        const finish = method.replace(/_async$/, '') + '_finish';
        target[method](...args, (source, result) => {
            try {
                resolve(source[finish](result));
            } catch (e) {
                reject(e);
            }
        });
    });
}

export class Drives {
    enable() {
        this._cards = new Map();
        this._pending = new Map();
        this._startup = new WeakSet();
        this._injections = new InjectionManager();
        const drives = this;

        // GNOME 51 calls both methods dynamically, including after unlock.
        // Leave startup, policy, inhibitors and automatic unlock retries in Shell.
        this._injections.overrideMethod(Automount.prototype, '_checkAndMountVolume', original =>
            function (volume, params) {
                if (!removable(volume))
                    return original.call(this, volume, params);
                if (params) {
                    original.call(this, volume, params);
                    if (!params.allowAutorun && this._activeOperations.has(volume))
                        drives._startup.add(volume);
                    return;
                }
                if (!unlocked() || !this._session.SessionIsActive || this._inhibited ||
                    this._activeOperations.has(volume) || drives._pending.has(volume) ||
                    drives._cards.has(volume))
                    return;
                original.call(this, volume, params);
                if (!volume.get_mount() && volume.can_mount() && !this._activeOperations.has(volume))
                    drives._offerMount(volume, this);
            });

        // Intercept before the native content sniffer or application dispatcher
        // runs, even if a user previously enabled autorun for this content type.
        this._injections.overrideMethod(Autorun.prototype, '_onMountAdded', original =>
            async function (monitor, mount) {
                const volume = mount.get_volume();
                if (!removable(volume))
                    return original.call(this, monitor, mount);
                if (!drives._startup.delete(volume) && unlocked() &&
                    this._session.SessionIsActive && !mount.is_shadowed() &&
                    mount.get_root().is_native() && !mount.get_root().get_path().includes('/.'))
                    drives._mounted(volume, mount, this._session);
            });

        this._monitor = Gio.VolumeMonitor.get();
        this._monitor.connectObject(
            'mount-removed', (_monitor, mount) => {
                // GMount can already have lost its GVolume at this point.
                for (const card of this._cards.values()) {
                    if (card.mount === mount)
                        card.notification.destroy();
                }
            },
            'volume-removed', (_monitor, volume) => {
                // An eject can remove the volume before its callback reports
                // success. Let it finish and keep its transient confirmation.
                const card = this._cards.get(volume);
                if (!card?.confirmation)
                    card?.notification.destroy();
                if (!this._pending.get(volume)?.removing)
                    this._cancel(volume);
            }, this);
        const checkLock = () => {
            if (!unlocked())
                this._clear();
        };
        Main.sessionMode.connectObject('updated', checkLock, this);
        Main.screenShield?.connectObject('locked-changed', checkLock, this);
    }

    _notify(volume, mount, body, actions = [], confirmation = false) {
        this._cards.get(volume)?.notification.destroy();
        const source = MessageTray.getSystemSource();
        const notification = new MessageTray.Notification({
            source,
            title: volume.get_name(),
            body,
            iconName: 'media-removable-symbolic',
            privacyScope: MessageTray.PrivacyScope.USER,
            isTransient: actions.length === 0,
        });
        this._cards.set(volume, {mount, notification, confirmation});
        notification.connect('destroy', () => this._cards.delete(volume));
        for (const [index, [label, action]] of actions.entries()) {
            const invoke = () => {
                if (unlocked() && this._cards.get(volume)?.notification === notification &&
                    volume.get_mount() === mount && !this._pending.has(volume))
                    action();
            };
            notification.addAction(label, invoke);
            if (index === 0)
                notification.connect('activated', invoke);
        }
        source.addNotification(notification);
    }

    _offerMount(volume, manager) {
        this._notify(volume, null, _('Removable drive connected'), [[_('Mount'), () => {
            if (manager._session.SessionIsActive && !manager._inhibited &&
                !manager._activeOperations.has(volume) && volume.can_mount())
                this._run(volume, manager._session, volume, 'mount');
        }]]);
    }

    _mounted(volume, mount, session) {
        if (this._cards.get(volume)?.mount === mount)
            return;
        const actions = [[_('Open in Files'), () => {
            if (!session.SessionIsActive)
                return;
            const app = Shell.AppSystem.get_default().lookup_app(HARBOR);
            this._run(volume, session, app?.get_app_info(), 'launch_uris_async');
        }]];
        const remove = removal(volume, mount);
        if (remove) {
            actions.push([remove.label, () => {
                const current = removal(volume, mount);
                if (session.SessionIsActive && current?.target === remove.target &&
                    current.method === remove.method)
                    this._run(volume, session, remove.target, remove.method);
            }]);
        }
        this._notify(volume, mount, _('Ready to use'), actions);
    }

    async _run(volume, session, target, method) {
        const cancellable = new Gio.Cancellable();
        const operation = method === 'mount' ? new ShellMountOperation(volume) : null;
        const opening = method === 'launch_uris_async';
        const removing = !opening && !operation;
        this._pending.set(volume, {cancellable, operation, removing});
        let message;
        let confirmation = false;
        try {
            if (opening) {
                const uri = volume.get_mount().get_root().get_uri();
                await request(target, method, [uri], global.create_app_launch_context(0, -1), cancellable);
            } else {
                // No force flag or automatic response to a busy filesystem.
                await request(target, method, 0, operation?.mountOp ?? null, cancellable);
            }
            if (removing) {
                confirmation = true;
                message = method === 'unmount_with_operation' ? _('Volume unmounted') : _('Drive ejected');
            }
        } catch (e) {
            if (!e.matches?.(Gio.IOErrorEnum, Gio.IOErrorEnum.CANCELLED) &&
                !e.matches?.(Gio.IOErrorEnum, Gio.IOErrorEnum.FAILED_HANDLED)) {
                if (opening)
                    message = _('Could not open Files');
                else if (operation)
                    message = _('Could not mount the drive');
                else
                    message = _('Could not remove the drive. Close any open files and try again.');
            }
        }
        if (cancellable.is_cancelled())
            return;
        this._pending.delete(volume);
        operation?.close();
        if (message && unlocked() && session.SessionIsActive)
            this._notify(volume, confirmation ? null : volume.get_mount(), message, [], confirmation);
    }

    _cancel(volume) {
        const pending = this._pending.get(volume);
        this._pending.delete(volume);
        pending?.cancellable.cancel();
        pending?.operation?.close();
    }

    _clear() {
        for (const {notification} of this._cards.values())
            notification.destroy();
        for (const volume of this._pending.keys())
            this._cancel(volume);
    }

    disable() {
        this._injections.clear();
        this._monitor.disconnectObject(this);
        Main.sessionMode.disconnectObject(this);
        Main.screenShield?.disconnectObject(this);
        this._clear();
    }
}
