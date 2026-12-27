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
