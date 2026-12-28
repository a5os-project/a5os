import Gio from 'gi://Gio';

globalThis._ = s => s;
globalThis.logError = e => { throw e; };
globalThis.global = {create_app_launch_context: () => ({})};

export function assert(value, message) {
    if (!value)
        throw new Error(message);
}

class Signals {
    handlers = new Map();

    connectObject(...args) {
        const owner = args.pop();
        this.handlers.set(owner, new Map());
        while (args.length)
            this.handlers.get(owner).set(args.shift(), args.shift());
    }

    disconnectObject(owner) {
        this.handlers.delete(owner);
    }

    emit(signal, arg) {
        for (const group of this.handlers.values())
            group.get(signal)?.(this, arg);
    }
}

export const monitor = new Signals();
monitor.get_volumes = () => [];
export const sessionMode = new Signals();
export const screenShield = new Signals();
export const session = {SessionIsActive: true, connectSignal() {}};
export function SessionManager() {
    return session;
}

export const dialogs = new Set();
export class ShellMountOperation {
    constructor() {
        this.mountOp = {};
        dialogs.add(this);
    }

    close() {
        assert(dialogs.delete(this), 'duplicate dialog close');
    }
}

export const PrivacyScope = {USER: 0};
export const cards = new Set();
export function getSystemSource() {
    return {addNotification: card => cards.add(card)};
}

export class Notification {
    actions = new Map();
    signals = new Map();

    constructor(props) {
        assert(props.privacyScope === PrivacyScope.USER, 'card is not private');
        Object.assign(this, props);
    }

    connect(signal, callback) {
        this.signals.set(signal, callback);
    }

    addAction(label, action) {
        this.actions.set(label, action);
    }

    click(label) {
        const callback = label ? this.actions.get(label) : this.signals.get('activated');
        callback();
        if (!this.resident)
            this.destroy();
    }

    destroy() {
        assert(cards.delete(this), 'duplicate notification destruction');
        this.signals.get('destroy')();
    }
}

export const calls = [];
function record(method) {
    return function (flags, op, cancellable, callback) {
        calls.push({method, flags, op, cancellable, finish: error => callback(this, error)});
    };
}

function finish(error) {
    if (error)
        throw error;
}

const eject = {
    can_eject: () => false,
    eject_with_operation: record('eject'),
    eject_with_operation_finish: finish,
};

export function device() {
    const drive = {
        ...eject,
        get_volumes: () => [volume],
        is_removable: () => true,
        is_media_removable: () => false,
        can_stop: () => false,
        get_start_stop_type: () => Gio.DriveStartStopType.SHUTDOWN,
        stop: record('stop'),
        stop_finish: finish,
    };
    const volume = {
        ...eject,
        get_drive: () => drive,
        get_identifier: () => 'device',
        get_name: () => 'Travel',
        get_mount: () => volume.current ?? null,
        can_mount: () => !volume.current,
        should_automount: () => true,
        mount: record('mount'),
        mount_finish: finish,
    };
    const mount = {
        ...eject,
        get_volume: () => volume,
        get_root: () => Gio.File.new_for_path('/media/test/Travel 1'),
        is_shadowed: () => false,
        can_eject: () => true,
        can_unmount: () => true,
        unmount_with_operation: record('unmount'),
        unmount_with_operation_finish: finish,
        guess_content_type() {
            calls.push({method: 'sniff'});
            return new Promise(() => {});
        },
    };
    return {drive, volume, mount};
}

const launcher = {
    launch_uris_async: record('launch'),
    launch_uris_finish: finish,
};
export const apps = {
    lookup_app(id) {
        assert(id === 'io.github.andershfranzen.Harbor.desktop', 'wrong launcher');
        return {get_app_info: () => launcher};
    },
};

// Only expose safe Gio classes. GNOME's autorun module also constructs a
// proxy wrapper at import time. Do not let it contact a service.
export const loadInterfaceXML = () => '';
export default {
    AppSystem: {get_default: () => apps},
    VolumeMonitor: {get: () => monitor},
    Settings: Gio.Settings,
    Cancellable: Gio.Cancellable,
    IOErrorEnum: Gio.IOErrorEnum,
    DriveStartStopType: Gio.DriveStartStopType,
    Mount: class {},
    _promisify() {},
    DBusProxy: {makeProxyWrapper: () => null},
};
