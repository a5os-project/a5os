// Access to the indicator and its menu.
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

import {click, extension, tap, texts, until, wait} from './support.js';

export const presence = () => extension()._presence;
export const indicator = () => Main.panel.statusArea['a5os-agents'];
export const menu = () => indicator().menu;
export const rows = () => [...presence()._rows.values()].map(row => row.item);
export const names = () => rows().map(item => texts(item)[0]);
export const row = name => rows().find(item => texts(item)[0] === name);
export const actions = name => row(name).menu._getMenuItems();
export const action = (name, label) => actions(name).find(item => item.label.text === label);

export async function open() {
    if (!menu().isOpen)
        await click(indicator());
    await until(() => menu().isOpen && rows().length, 'The menu did not open');
    await wait(400);
}

export async function close() {
    if (menu().isOpen)
        await tap('Escape');
    await until(() => !menu().isOpen, 'Escape did not close the menu');
    await wait(300);
}

export async function expand(name) {
    await open();
    if (!row(name).menu.isOpen)
        await click(row(name));
    await until(() => row(name).menu.isOpen, `Could not open ${name}`);
    await wait(400);
}
