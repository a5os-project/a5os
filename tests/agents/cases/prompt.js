// The confirmation dialog with real key, pointer and touch input.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {answered, ask, buttons, change, defaults, dialog, focused, LIMITS, opened, prompt} from '../dialog.js';
import {button, capture, check, click, equal, finger, inside, key, move, styles, tap, texts, until, wait}
    from '../support.js';

async function layout() {
    const question = await opened();
    equal(focused(), 'Cancel', 'Initial focus');
    equal(texts(dialog().dialogLayout), [change.title, change.asker, 'From', 'Dark', 'To', 'Light', change.note,
        'Cancel', 'Allow'], 'Dialog text');
    equal(dialog().label_actor.text, change.title, 'Dialog name');
    equal(dialog().get_accessible().get_description(),
        `${change.asker}\nFrom: Dark\nTo: Light\n${change.note}`, 'Dialog description');
    check(inside(dialog().dialogLayout.get_first_child()), 'The dialog is off screen');
    await tap('Escape');
    await answered(question, 'denied', 'Escape');

    const markup = await opened({...change, details: [['Name', '<b>a</b> &amp; “b”']]});
    equal(texts(dialog().dialogLayout)[3], '<b>a</b> &amp; “b”', 'Markup in a value');
    markup.withdraw();
    await answered(markup, 'closed', 'Withdraw');

    const long = {...change, details: Array.from({length: 8}, (_, i) =>
        [`Argument ${i + 1}`, `${i} `.padEnd(500, i % 2 ? 'long word ' : 'x')])};
    await styles(async style => {
        const plain = await opened();
        await capture(`dialog-${style}`);
        await tap('Escape');
        await answered(plain, 'denied', 'Escape');
        const scrolling = await opened(long);
        await wait(100);
        check(inside(dialog().dialogLayout.get_first_child()) && buttons().every(inside), 'Long dialog off screen');
        const {vadjustment} = dialog()._scroll;
        await tap('Down', 'Down');
        check(vadjustment.value > 0, 'Down did not scroll');
        for (let i = 0; i < 80 && vadjustment.value < vadjustment.upper - vadjustment.page_size; i++)
            await tap('Down');
        equal(Math.round(vadjustment.value), Math.round(vadjustment.upper - vadjustment.page_size), 'End of the text');
        await capture(`dialog-long-${style}`);
        scrolling.withdraw();
        await answered(scrolling, 'closed', 'Withdraw');
    });
    const settings = new Gio.Settings({schema_id: 'org.gnome.desktop.interface'});
    settings.set_double('text-scaling-factor', 1.75);
    await wait(500);
    const large = await opened();
    check(inside(dialog().dialogLayout.get_first_child()) && buttons().every(inside), 'Large text off screen');
    await capture('dialog-large');
    await tap('Escape');
    await answered(large, 'denied', 'Escape with large text');
    settings.reset('text-scaling-factor');
    await wait(500);
}

async function keyboard() {
    // Tab, a moment to see where the focus is, then Enter.
    let question = await opened();
    await tap('Tab');
    equal(focused(), 'Allow', 'Tab');
    await wait(750);
    await tap('Return');
    await answered(question, 'allowed', 'Tab and Enter');
    question = await opened();
    await tap('Right');
    await wait(750);
    await tap('space');
    await answered(question, 'allowed', 'Right and Space');
    question = await opened();
    await tap('Tab', 'Tab');
    equal(focused(), 'Cancel', 'Tab wraps around');
    await wait(750);
    await tap('Return');
    await answered(question, 'denied', 'Enter on Cancel');

    // Keys pressed as the dialog opens neither accept nor dismiss it.
    question = await opened();
    await tap('h', 'i', 'space', 'Return');
    check(dialog() && !question.result, 'Typing dismissed the dialog');
    await tap('Tab', 'Return', 'space');
    check(dialog() && !question.result, 'Early Enter answered');
    await wait(400);
    await tap('Return');
    check(!question.result, 'Enter within 700 ms of the last key answered');
    await wait(750);
    await tap('Return');
    await answered(question, 'allowed', 'Enter after a pause');

    // Shell stalls while the person types. The late events are still early ones.
    for (const painted of [false, true]) {
        question = painted ? await opened() : ask();
        for (const pressed of [true, false])
            key('Return', pressed);
        for (const end = GLib.get_monotonic_time() + 900000; GLib.get_monotonic_time() < end;);
        await wait(200);
        check(dialog() && !question.result, `A late event answered, ${painted}`);
        question.withdraw();
        await answered(question, 'closed', 'Withdraw');
    }

    // Enter held since before the dialog opened, with key repeat.
    key('Return', true);
    await wait(100);
    question = await opened();
    await tap('Tab');
    await wait(1800);
    check(!question.result, 'A held key answered');
    key('Return', false);
    await wait(100);
    check(!question.result, 'Releasing a held key answered');
    await wait(750);
    // A deliberate press counts even when it lasts long enough to repeat.
    key('Return', true);
    await wait(1100);
    check(!question.result, 'Answered before the release');
    key('Return', false);
    await answered(question, 'allowed', 'Long press');
    question = await opened();
    await tap('Escape');
    await answered(question, 'denied', 'Escape is never delayed');
}

async function pointer() {
    let question = await opened();
    await move(buttons()[1]);
    question.withdraw();
    await answered(question, 'closed', 'Withdraw');
    // The pointer already rests where Allow appears.
    question = await opened();
    await button(true);
    await button(false);
    await wait(500);
    await button(true);
    await wait(500);
    await button(false);
    check(dialog() && !question.result, 'An early click answered');
    await wait(750);
    await button(true);
    await button(false);
    await answered(question, 'allowed', 'Click without moving');
    question = await opened();
    await wait(750);
    // Pressing elsewhere and releasing over Allow is not a click.
    await move(dialog().label_actor);
    await button(true);
    await move(buttons()[1]);
    await button(false);
    check(!question.result, 'Release over Allow answered');
    await click(buttons()[0]);
    await answered(question, 'denied', 'Click on Cancel');

    question = await opened();
    await finger(buttons()[1]);
    check(!question.result, 'An early tap answered');
    await wait(750);
    await finger(buttons()[1]);
    await answered(question, 'allowed', 'Tap');
}

async function endings() {
    Object.assign(LIMITS, {idle: 1, shown: 2});
    let question = await opened();
    await answered(question, 'expired', 'No input');
    question = await opened();
    for (let i = 0; i < 40 && !question.result; i++)
        await tap('Tab');
    await answered(question, 'expired', 'Longest time');
    Object.assign(LIMITS, defaults);

    question = await opened();
    Main.sessionMode.pushMode('unlock-dialog');
    await until(() => question.result, 'No answer after a lock');
    equal(question.result, 'locked', 'Lock');
    check(!Main.layoutManager.modalDialogGroup.get_children().some(child => child.visible), 'Dialog over the lock');
    Main.sessionMode.popMode('unlock-dialog');
    await until(prompt, 'Unlock did not restore the extension');
    question = await opened();
    Main.extensionManager.disableExtension('agents@a5os');
    await until(() => question.result, 'No answer after disable');
    equal(question.result, 'closed', 'Disable');
    Main.extensionManager.enableExtension('agents@a5os');
    await until(prompt, 'Re-enable did not work');
    check(Main.actionMode === Shell.ActionMode.NORMAL, `A grab stayed: ${Main.actionMode}`);
}

export async function test() {
    await layout();
    await keyboard();
    await pointer();
    await endings();
}
