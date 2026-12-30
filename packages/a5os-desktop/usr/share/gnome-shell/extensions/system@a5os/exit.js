import Gio from 'gi://Gio';
import GObject from 'gi://GObject';

let kept = false;

// GNOME Shell 51 frees its global object and disconnects the remaining windows
// afterwards. Closing a window asks for that object again, so signing out with
// an open app ended in a crash. Keep the object until the process is gone. The
// list also holds itself, because JavaScript is torn down before the windows.
export function keepGlobal() {
    if (kept)
        return;
    kept = true;
    const list = Gio.ListStore.new(GObject.Object);
    list.append(global);
    list.append(list);
}
