// gjs -m tests/greeter.js
import {createSelector} from '../packages/a5os-desktop/usr/share/gnome-shell/extensions/greeter@a5os/selector.js';

function assert(condition, message) {
    if (!condition)
        throw new Error(message);
}

function fixture() {
    const user = {
        is_loaded: true,
        locked: false,
        get_user_name: () => 'fixture',
        is_local_account: () => true,
        is_system_account: () => false,
    };
    const item = {
        user,
        reactive: true,
        visible: true,
        activations: 0,
        emit(signal) {
            assert(signal === 'activate', 'unexpected signal');
            this.activations++;
        },
    };
    const dialog = {
        _authPrompt: {visible: false},
        _disableUserList: false,
        _userListLoaded: true,
        _userSelectionBox: {visible: true},
        _userManager: {is_loaded: true, list_users: () => [user]},
        _userList: {
            numItems: () => 1,
            getItemFromUserName: name => name === 'fixture' ? item : null,
        },
    };
    return {user, item, dialog};
}

const first = fixture();
const poll = createSelector();
assert(poll(null), 'wait for GDM startup');
first.dialog._userListLoaded = false;
assert(poll(first.dialog), 'wait for the chooser');
first.dialog._userListLoaded = true;
first.dialog._userManager.is_loaded = false;
assert(poll(first.dialog), 'wait for AccountsService');
assert(!first.item.activations, 'selected too early');
first.dialog._userManager.is_loaded = true;
assert(!poll(first.dialog) && first.item.activations === 1, 'select the only local account');
assert(!poll(first.dialog) && first.item.activations === 1, 'Escape must restore the chooser');

const cases = {
    hidden: f => f.dialog._disableUserList = true,
    prompt: f => f.dialog._authPrompt.visible = true,
    manual: f => f.dialog._user = f.user,
    timed: f => f.dialog._timedLoginBatch = {},
    collapsed: f => f.dialog._userSelectionBox.visible = false,
    empty: f => f.dialog._userList.numItems = () => 0,
    multiple: f => f.dialog._userList.numItems = () => 2,
    inconsistent: f => f.dialog._userManager.list_users = () => [f.user, {...f.user}],
    system: f => f.user.is_system_account = () => true,
    remote: f => f.user.is_local_account = () => false,
    locked: f => f.user.locked = true,
    unloaded: f => f.user.is_loaded = false,
    missing: f => f.dialog._userList.getItemFromUserName = () => null,
    stale: f => f.item.user = {...f.user},
    insensitive: f => f.item.reactive = false,
    invisible: f => f.item.visible = false,
};
for (const [name, change] of Object.entries(cases)) {
    const f = fixture();
    change(f);
    const check = createSelector();
    assert(!check(f.dialog) && !f.item.activations, name);
    assert(!check(first.dialog) && first.item.activations === 1, name + ' retried');
}
print('Greeter selected the sole local account once and preserved the native chooser in all fallback cases.');
