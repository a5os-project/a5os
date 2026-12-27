// The harness appends this to the real verifier, with test doubles for
// GNOME Shell and the private PAM subprocess. No D-Bus or PAM access.
function assert(value) {
    if (!value)
        throw new Error('Unexpected lock state');
}

const prompt = {};
let unlocks = 0;
const Main = {
    screenShield: {
        locked: true,
        _dialog: {_authPrompt: prompt},
        deactivate() { unlocks++; },
    },
    timeLimitsManager: {shouldLockSession: false},
};
let timeout = null;
let launchFailure = false;
let stopped = 0;
const GLib = {
    get_user_name: () => 'mira',
    timeout_add_seconds(_, seconds, fn) {
        assert(seconds === 90 && !timeout);
        timeout = fn;
        return 1;
    },
    Source: {remove() { timeout = null; }},
};
const MessageType = {ERROR: 3};
const _ = text => text;
const pending = [];
const Gio = {
    SubprocessFlags: {STDIN_PIPE: 1, STDOUT_SILENCE: 2, STDERR_SILENCE: 4},
    Subprocess: {
        new(argv, flags) {
            assert(argv.length === 1 && argv[0] === '/usr/lib/a5os-greeter/a5os-unlock');
            assert(flags === 7);
            if (launchFailure)
                throw new Error();
            return {
                communicate_utf8_async(input, cancellable, callback) {
                    assert(input === 'fixture');
                    pending.push(result => callback({
                        communicate_utf8_finish() {
                            if (result === 'error')
                                throw new Error();
                        },
                        get_successful() { return result === true; },
                    }));
                },
                force_exit() { stopped++; },
            };
        },
    },
};
const verifier = new PamVerifier(prompt);
await verifier.begin('another');
assert(!verifier.reply);
await verifier.begin('mira');
launchFailure = true;
verifier.reply('fixture');
launchFailure = false;
assert(!timeout && !pending.length && !unlocks);
verifier.reply('fixture');
verifier.reply('fixture');
assert(pending.length === 1);
const expired = timeout;
timeout = null;
expired();
pending.shift()(true);
assert(!unlocks && stopped === 1);
for (const result of [false, 'error']) {
    verifier.reply('fixture');
    pending.shift()(result);
    assert(unlocks === 0);
}
verifier.reply('fixture');
verifier.cancel();
await verifier.begin('mira');
pending.shift()(true); // late reply from the cancelled conversation
assert(unlocks === 0);
Main.timeLimitsManager.shouldLockSession = true;
verifier.reply('fixture');
pending.shift()(true);
assert(unlocks === 0);
Main.timeLimitsManager.shouldLockSession = false;
verifier.reply('fixture');
Main.screenShield._dialog = null;
pending.shift()(true);
assert(unlocks === 0);
Main.screenShield._dialog = {_authPrompt: prompt};
await verifier.begin('mira');
verifier.reply('fixture');
pending.shift()(true);
assert(unlocks === 1);

assert(!timeout && pending.length === 0);
await verifier.begin('mira');
verifier.reply('fixture');
verifier.destroy();
pending.shift()(true);
assert(unlocks === 1 && !timeout);
