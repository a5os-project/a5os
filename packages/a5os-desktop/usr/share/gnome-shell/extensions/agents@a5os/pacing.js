import GLib from 'gi://GLib';

// Outside a sandbox, this many names count alone and all the others together.
const NAMES = 2;
const now = () => GLib.get_monotonic_time() / GLib.USEC_PER_SEC;

// How often each client may ask. Every dialog that ends without Allow counts,
// and nobody's count depends on what a workspace or a client beside it does.
export class Pacing {
    constructor(limits) {
        this._limits = limits;
        this._accounts = new Map();
        this._refused = new Map();
        this._runs = new Map();
    }

    // The broker verified a workspace. Any other client chooses its own name,
    // so a new name must not always be a new start.
    _key({workspace, client}) {
        for (const [key, {blocked, until}] of this._accounts) {
            if (!blocked && until + this._limits.quiet <= now())
                this._accounts.delete(key);
        }
        if (workspace)
            return `workspace ${workspace}`;
        const key = `client ${client}`;
        const names = [...this._accounts.keys()].filter(known => known.startsWith('client '));
        return names.includes(key) || names.length < NAMES ? key : 'clients';
    }

    denies(request) {
        const account = this._accounts.get(this._key(request));
        return Boolean(account?.blocked) || account?.until > now() ||
            this._refused.get(request.content)?.until > now();
    }

    // A dialog ended without Allow. The pause grows each time.
    count(request) {
        const key = this._key(request);
        const {workspace, client} = request;
        const account = this._accounts.get(key) ??
            {workspace, client: key === 'clients' ? null : client, count: 0, blocked: false};
        const {pauses} = this._limits;
        account.count++;
        account.until = now() + pauses[Math.min(account.count, pauses.length) - 1];
        this._accounts.set(key, account);
        return account;
    }

    // The person said no to exactly this.
    refuse({workspace, content}) {
        for (const [old, {until}] of this._refused) {
            if (until <= now())
                this._refused.delete(old);
        }
        this._refused.set(content, {workspace, until: now() + this._limits.again});
    }

    // Paused and blocked clients.
    get held() {
        return [...this._accounts.values()].filter(({blocked, until}) => blocked || until > now());
    }

    // Seconds until the next pause ends, or Infinity.
    get left() {
        return Math.min(...this.held.filter(({blocked}) => !blocked).map(({until}) => until - now()));
    }

    // The person wants to be asked again, also about what they refused. The
    // count stays, so the next pause is still a longer one.
    release(account) {
        account.blocked = false;
        account.until = now();
        this._forget(account.workspace);
    }

    _forget(workspace) {
        for (const [content, old] of this._refused) {
            if (old.workspace === workspace)
                this._refused.delete(content);
        }
    }

    // A workspace that was started again is a new one, whatever its name.
    started(workspace, time) {
        const old = this._runs.get(workspace);
        this._runs.set(workspace, time);
        if (old && old !== time) {
            this._accounts.delete(`workspace ${workspace}`);
            this._forget(workspace);
        }
    }
}
