import Gio from 'gi://Gio';
import GLib from 'gi://GLib';

Gio._promisify(Gio.File.prototype, 'load_contents_async');

const VERSION = 1;
// The same fields as in desktop/sandbox/src/policy.rs. Any other one could give
// access that this version cannot name.
const FIELDS = ['version', 'name', 'client', 'read', 'write', 'caches', 'actions', 'project', 'network'];
const NETWORK = ['mode', 'hosts', 'denied', 'local', 'publish'];
const MODES = new Map([
    ['offline', 'No network'],
    ['hosts', 'Reaches allowed hosts only'],
    ['full', 'Reaches the internet, your local network and VPNs'],
]);
export const UNKNOWN = 'Its access is unknown';

function only(object, fields) {
    if (!Object.keys(object).every(key => fields.includes(key)))
        throw new Error('Unknown field');
}

function count(list, one, many) {
    if (!Array.isArray(list))
        throw new Error('Not a list');
    return list.length > 1 ? many.replace('#', `${list.length}`) : list.length === 1 && one;
}

// Fixed words and numbers only. A folder's name could pretend to be more.
function describe(policy, workspace) {
    const {version, name, read, write, actions, network} = policy;
    if (version !== VERSION || name !== workspace || typeof actions !== 'boolean' || !MODES.has(network.mode))
        throw new Error('Not a policy of this version');
    only(policy, FIELDS);
    only(network, NETWORK);
    return [
        MODES.get(network.mode),
        count(network.local, 'Reaches a service on this computer', 'Reaches # services on this computer'),
        count(write, 'Can change files in a shared folder', 'Can change files in # shared folders'),
        count(read, 'Can read a shared folder', 'Can read # shared folders'),
        actions && 'Can ask to use your desktop',
    ].filter(Boolean);
}

// What a sandboxed workspace can reach, in lines. "name" comes from systemd's
// unit name, which has no dots or slashes. The file lies beside the folders that
// the workspace sees, so an agent inside can neither read nor change it.
export async function reach(name, cancel) {
    try {
        const file = Gio.File.new_for_path(`${GLib.get_home_dir()}/Agents/sandboxes/${name}/policy.json`);
        const [bytes] = await file.load_contents_async(cancel);
        return describe(JSON.parse(new TextDecoder().decode(bytes)), name);
    } catch {
        return [UNKNOWN];
    }
}
