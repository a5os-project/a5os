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
const login = {preparingForSleep: false};
const getLoginManager = () => login;
const logError = error => { throw error; };
// Let the awaited result of a helper reach the prompt.
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
let timeout = null, seconds = 0;
let launchFailure = false;
let stopped = 0;
const GLib = {
    get_user_name: () => 'mira',
    PRIORITY_DEFAULT: 0,
    SOURCE_REMOVE: false,
    timeout_add_seconds(_, limit, fn) {
        assert((limit === 90 || limit === 15) && !timeout);
        seconds = limit;
        timeout = fn;
        return 1;
    },
    Source: {remove() { timeout = null; }},
};
const MessageType = {ERROR: 3};
const _ = text => text;
const pending = [];
const inputs = [];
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
                    assert(input === 'fixture' || input === 'next');
                    inputs.push(input);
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
const answer = async result => {
    pending.shift()(result);
    await settle();
};
const verifier = new PamVerifier(prompt);
await verifier.begin('another');
assert(!verifier.reply);
await verifier.begin('mira');
launchFailure = true;
verifier.reply('fixture');
await settle();
launchFailure = false;
assert(!timeout && !pending.length && !unlocks);
verifier.reply('fixture');
verifier.reply('fixture');
assert(pending.length === 1 && seconds === 90);
const expired = timeout;
timeout = null;
expired();
assert(stopped === 1);
await answer('error');
assert(!unlocks);
for (const result of [false, 'error']) {
    verifier.reply('fixture');
    await answer(result);
    assert(unlocks === 0);
}
verifier.reply('fixture');
verifier.cancel();
await verifier.begin('mira');
await answer(true); // late reply from the cancelled conversation
assert(unlocks === 0);
Main.timeLimitsManager.shouldLockSession = true;
verifier.reply('fixture');
await answer(true);
assert(unlocks === 0);
Main.timeLimitsManager.shouldLockSession = false;
verifier.reply('fixture');
Main.screenShield._dialog = null;
await answer(true);
assert(unlocks === 0);
Main.screenShield._dialog = {_authPrompt: prompt};
await verifier.begin('mira');

// Escape does not cut PAM's delay short. The next answer waits for the helper,
// also when it comes from the prompt of a later lock.
for (let i = 0; i < 5; i++) {
    verifier.reply('fixture');
    verifier.cancel();
    await verifier.begin('mira'); // eslint-disable-line no-await-in-loop
}
assert(pending.length === 1 && stopped === 1 && seconds === 15);
const later = new PamVerifier(prompt);
verifier.reply('fixture');
verifier.destroy();
await later.begin('mira');
later.reply('next');
await settle();
assert(pending.length === 1 && inputs.at(-1) === 'fixture');
await answer(true); // the cancelled one was right, and still opens nothing
assert(unlocks === 0 && pending.length === 1 && inputs.at(-1) === 'next' && seconds === 90);
await answer(true);
assert(unlocks === 1 && !timeout);

// A lock request while an answer waits for its turn. It is never checked.
await later.begin('mira');
later.reply('fixture');
later.cancel();
await later.begin('mira');
later.reply('next');
later.cancel();
await answer(false);
assert(!pending.length && unlocks === 1);

// A stuck helper is ended, and the answer that waited is checked.
await later.begin('mira');
later.reply('fixture');
later.cancel();
await later.begin('mira');
later.reply('next');
const stuck = timeout;
timeout = null;
stuck();
assert(stopped === 2);
await answer('error');
assert(pending.length === 1 && inputs.at(-1) === 'next');

// The right password opens nothing while the computer goes to sleep.
login.preparingForSleep = true;
await answer(true);
assert(unlocks === 1);
login.preparingForSleep = false;
later.reply('fixture');
await answer(true);
assert(unlocks === 2);

assert(!timeout && pending.length === 0);
await later.begin('mira');
later.reply('fixture');
later.destroy();
await answer(true);
assert(unlocks === 2 && !timeout);
