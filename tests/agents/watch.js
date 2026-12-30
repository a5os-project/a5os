// Print every change that the extension's unit model sees in the real user manager.
// Usage: gjs -m watch.js UNITS.JS NAME...
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import System from 'system';

// Shell does this at startup.
Gio._promisify(Gio.DBusConnection.prototype, 'call');
const [file, ...names] = System.programArgs;
const {Units} = await import(GLib.filename_to_uri(file, null));
new Units(unit => {
    if (names.includes(unit.name)) {
        const {name, gone = false, running, desktop, temporary, sandboxed, state, label, quiet} = unit;
        print(JSON.stringify({name, gone, running, desktop, temporary, sandboxed, label, quiet,
            word: state?.word, message: state?.message}));
    }
});
// run() would block promises after the import above.
await new GLib.MainLoop(null, false).runAsync();
