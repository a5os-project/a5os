import Meta from 'gi://Meta';
import Mtk from 'gi://Mtk';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const EXCLUDED = new Set(['org.a5os.QuickTerminal', 'org.a5os.Dock', 'io.github.lumen.Launcher']);

export function normal(w) {
    return w && w.get_window_type() === Meta.WindowType.NORMAL && !w.skip_taskbar &&
        !w.get_transient_for() && !EXCLUDED.has(w.get_wm_class()) &&
        !EXCLUDED.has(w.get_gtk_application_id());
}

export function movable(w) {
    return normal(w) && !w.fullscreen && w.allows_move() && w.allows_resize();
}

export function tileHidden(w) {
    return w.minimized || w.fullscreen || w.is_maximized();
}

export function fits(w, rect) {
    if (rect.width < 1 || rect.height < 1)
        return false;
    // Mutter reports a success flag and two client dimensions, including
    // GTK's shadow margins. All placements use the visible frame instead.
    const [known, width, height] = w.get_min_size();
    if (!known)
        return true;
    const minimum = w.client_rect_to_frame_rect(new Mtk.Rectangle({width, height}));
    return rect.width >= minimum.width && rect.height >= minimum.height;
}

export function move(w, rect) {
    if (w.is_maximized())
        w.unmaximize();
    w.move_resize_frame(true, rect.x, rect.y, rect.width, rect.height);
}

export function pointer(sprite) {
    const coords = sprite?.get_coords();
    const [x, y] = coords ? [coords.x, coords.y] : global.get_pointer();
    const monitor = Main.layoutManager.monitors.find(m =>
        x >= m.x && x < m.x + m.width && y >= m.y && y < m.y + m.height);
    return {x, y, monitor: monitor?.index};
}

export function active() {
    return global.workspace_manager.get_active_workspace();
}

export function windows(workspace = active(), includeHidden = false) {
    return global.display.get_tab_list(Meta.TabList.NORMAL, workspace)
        .filter(w => (includeHidden || !w.minimized) && normal(w));
}


export function displays() {
    // Mutter numbers logical displays anew when a cable is unplugged.
    const result = new Map();
    for (const logical of global.backend.get_monitor_manager().get_logical_monitors()) {
        const connector = logical.get_monitors()[0]?.get_connector();
        if (connector)
            result.set(logical.get_number(), connector);
    }
    return result;
}
