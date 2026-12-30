// Allow does nothing for a moment after it gets the focus.
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {answered, buttons, dialog, focused, opened} from '../dialog.js';
import {check, equal, finger, key, move, tap, until, wait} from '../support.js';

// Someone completes a file name with Tab and Enter in a terminal while the
// dialog opens. The focus on Allow starts the time again, however it got there.
async function typing() {
    const ways = {
        Tab: () => tap('Tab'),
        Right: () => tap('Right'),
        'Shift+Tab': async () => {
            key('Shift_L', true);
            await tap('Tab');
            key('Shift_L', false);
        },
        // What a screen reader does.
        'grab_key_focus()': () => buttons()[1].grab_key_focus(),
    };
    for (const [name, focus] of Object.entries(ways)) {
        const question = await opened();
        await tap('l', 's');
        await wait(720);
        await focus();
        equal(focused(), 'Allow', name);
        await tap('Return');
        await wait(100);
        check(dialog() && !question.result, `Typing answered with ${name}`);
        // The ignored press starts the time again too.
        await wait(300);
        await tap('Return');
        check(dialog() && !question.result, `A second Enter answered after ${name}`);
        await wait(750);
        await tap('Return');
        await answered(question, 'allowed', `Enter after ${name} and a pause`);
    }
    // A screen reader presses the button without any key.
    const question = await opened();
    await wait(750);
    buttons()[1].grab_key_focus();
    buttons()[1].emit('clicked', 0);
    check(dialog() && !question.result, 'Pressed as soon as it had the focus');
    await wait(750);
    buttons()[1].emit('clicked', 0);
    await answered(question, 'allowed', 'Pressed by a screen reader');

    // A tap needs no focus, but follows the same delay.
    const touched = await opened();
    await tap('Tab');
    await finger(buttons()[1]);
    check(dialog() && !touched.result, 'A tap answered right after Tab');
    await wait(750);
    await finger(buttons()[1]);
    await answered(touched, 'allowed', 'Tap');
}

// Shell gives the keyboard to a notification under the pointer whenever another
// one arrives, also while a dialog is open. An agent can cause both with its state.
async function notification() {
    const tray = Main.messageTray;
    Main.notify('First', 'Under the pointer');
    await until(() => tray._banner, 'No notification');
    await move(tray._banner);
    await until(() => tray._banner.expanded, 'The pointer is not over the notification');
    const question = await opened();
    await tap('Tab');
    equal(focused(), 'Allow', 'Focus before the notification');
    let taken = false;
    global.stage.connectObject('notify::key-focus', () => {
        taken ||= !dialog()?.contains(global.stage.key_focus);
    }, tray);
    Main.notify('Second', 'While the dialog is open');
    await until(() => taken, 'The notification did not take the focus');
    global.stage.disconnectObject(tray);
    await wait(100);
    equal(focused(), 'Cancel', 'Focus after a notification');
    // Shell would now return it to Allow.
    tray._banner?.notification.destroy();
    await wait(600);
    equal(focused(), 'Cancel', 'Focus after the notification closed');
    await tap('Escape');
    await answered(question, 'denied', 'Escape after a notification');
}

export async function test() {
    await typing();
    await notification();
}
