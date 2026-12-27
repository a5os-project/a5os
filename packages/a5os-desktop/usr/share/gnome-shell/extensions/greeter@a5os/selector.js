import GLib from 'gi://GLib';

// Only retry while the initial dialog is loading. Escape must always return
// to the account list, even if GDM resets its authentication prompt.
export function createSelector(onSelected) {
    let finished = false;
    return dialog => {
        if (finished)
            return false;
        if (!dialog)
            return true;
        if (dialog._user || dialog._timedLoginBatch || dialog._disableUserList ||
            dialog._authPrompt?.visible) {
            finished = true;
            return false;
        }
        if (!dialog._userListLoaded || !dialog._userManager?.is_loaded)
            return true;

        finished = true;
        const list = dialog._userList;
        if (dialog._disableUserList !== false || !dialog._userSelectionBox?.visible ||
            !list || list.numItems() !== 1)
            return false;

        const users = dialog._userManager.list_users().filter(user =>
            user.is_loaded && !user.is_system_account() && !user.locked);
        if (users.length !== 1 || !users[0].is_local_account())
            return false;

        const item = list.getItemFromUserName(users[0].get_user_name());
        // GNOME Shell 51 UserListItem.vfunc_clicked emits this same signal.
        // GDM retains all credential handling, cancellation and session choices.
        if (item?.user === users[0] && item.visible && item.reactive) {
            item.emit('activate');
            onSelected?.(dialog._authPrompt);
        }
        return false;
    };
}

// GNOME 51 builds the chooser at startup-complete. Its user list is filled
// at default priority or synchronously when AccountsService finishes loading.
// Check on the next idle turn so we never inspect a partially populated list.
export function watchChooser(layout, getDialog, onSelected) {
    const select = createSelector(onSelected);
    const limitMs = 5000;
    const deadline = GLib.get_monotonic_time() + limitMs * 1000;
    let idle = 0;
    const signals = [];
    let timeout = GLib.timeout_add_once(GLib.PRIORITY_DEFAULT, limitMs, () => {
        timeout = 0;
        cancel();
    });

    function watch(object, signal, callback) {
        signals.push([object, object.connect_after(signal, callback)]);
    }

    function disconnect() {
        for (const [object, id] of signals.splice(0))
            object.disconnect(id);
    }

    function cancel() {
        disconnect();
        if (idle)
            GLib.Source.remove(idle);
        idle = 0;
        if (timeout)
            GLib.Source.remove(timeout);
        timeout = 0;
    }

    function check() {
        idle = 0;
        disconnect();
        try {
            const dialog = getDialog();
            if (!dialog || GLib.get_monotonic_time() >= deadline || !select(dialog))
                return cancel();

            const manager = dialog._userManager;
            if (manager && !manager.is_loaded) {
                watch(manager, 'notify::is-loaded', queueCheck);
                // Even if Escape closes a manual prompt before loading ends,
                // leave the user at the chooser.
                watch(dialog._authPrompt, 'notify::visible', cancel);
                return;
            }
        } catch {
            console.warn('A5OS could not select an account. Using the standard chooser.');
        }
        cancel();
    }

    function queueCheck() {
        if (!idle)
            idle = GLib.idle_add_once(GLib.PRIORITY_DEFAULT, check);
    }

    if (layout._startingUp)
        watch(layout, 'startup-complete', queueCheck);
    else
        queueCheck();
    return cancel;
}
