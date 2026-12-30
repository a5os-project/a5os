import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import {Crash} from './crash.js';
import {Desktop} from './desktop.js';
import {Drives} from './drives.js';
import {Errors} from './errors.js';
import {keepGlobal} from './exit.js';
import {Monitor} from './monitor.js';
import {Prompts} from './prompts.js';
import {Restore} from './restore.js';

export default class System extends Extension {
    enable() {
        keepGlobal();
        this._parts = [];
        for (const Component of [Desktop, Drives, Errors, Crash, Prompts, Monitor, Restore]) {
            const part = new Component();
            this._parts.push(part);
            try {
                part.enable();
            } catch (error) {
                this.disable();
                throw error;
            }
        }
    }

    disable() {
        for (const part of this._parts.reverse()) {
            try {
                part.disable();
            } catch (error) {
                logError(error, 'Could not restore a desktop component');
            }
        }
        this._parts = [];
    }
}
