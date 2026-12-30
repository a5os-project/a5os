// Test-only observer inserted after the private picker process starts.
const observer = global.display.connect('window-created', (_display, window) => {
    if (window.get_pid() !== session.pid)
        return;
    global.display.disconnect(observer);
    const actor = window.get_compositor_private();
    const frames = [];
    actor.connect('first-frame', () => {
        GLib.file_set_contents(GLib.get_home_dir() + '/first-frame', String(GLib.get_monotonic_time()));
        actor.connect('damaged', () => frames.push(GLib.get_monotonic_time()));
    });
    actor.connect('destroy', () => {
        GLib.file_set_contents(GLib.get_home_dir() + '/frames', JSON.stringify(frames));
    });
});
