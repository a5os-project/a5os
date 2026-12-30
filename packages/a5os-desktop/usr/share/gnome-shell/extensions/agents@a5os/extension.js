import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

import {Desktop} from './desktop.js';
import {Presence} from './presence.js';
import {Prompt} from './prompt.js';

// Shell disables this extension while the screen is locked, which removes the
// prompt and the desktop bridge together. Neither can be on without the other.
export default class Agents extends Extension {
    enable() {
        this._prompt = new Prompt();
        this._desktop = new Desktop();
        this._presence = new Presence(this._prompt);
    }

    disable() {
        this._presence?.destroy();
        this._desktop?.destroy();
        this._prompt?.destroy();
        this._presence = this._desktop = this._prompt = null;
    }
}
