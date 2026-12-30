import Clutter from 'gi://Clutter';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

function followContrast(actor) {
    const settings = St.Settings.get();
    const sync = () => {
        if (settings.high_contrast)
            actor.add_style_pseudo_class('high-contrast');
        else
            actor.remove_style_pseudo_class('high-contrast');
    };
    settings.connectObject('notify::high-contrast', sync, actor);
    sync();
}

export function focusBorder(w) {
    const actor = w.get_compositor_private();
    if (!actor)
        return null;

    // Stay in the window's stacking order and inherit its movement and animations.
    const border = new St.Widget({style_class: 'a5os-focus-border', reactive: false});
    actor.add_child(border);
    followContrast(border);
    const sync = () => {
        border.visible = !w.fullscreen && !w.minimized;
        if (!border.visible)
            return;
        // Client-side shadows occupy the space between the buffer and frame.
        const frame = w.get_frame_rect();
        const buffer = w.get_buffer_rect();
        border.set_position(frame.x - buffer.x, frame.y - buffer.y);
        border.set_size(frame.width, frame.height);
        if (w.is_maximized() || buffer.width === frame.width)
            border.add_style_pseudo_class('square');
        else
            border.remove_style_pseudo_class('square');
    };
    w.connectObject('size-changed', sync, 'notify::fullscreen', sync,
        'notify::minimized', sync, 'unmanaged', () => border.destroy(), border);
    sync();
    return border;
}

export function snapPreview() {
    const label = new St.BoxLayout({
        style_class: 'a5os-snap-label',
        orientation: Clutter.Orientation.VERTICAL,
        x_align: Clutter.ActorAlign.CENTER, y_align: Clutter.ActorAlign.CENTER,
    });
    label.add_child(new St.Label({style_class: 'a5os-snap-title'}));
    label.add_child(new St.Label({style_class: 'a5os-snap-detail'}));
    const overlay = new St.Bin({style_class: 'a5os-snap', child: label});
    followContrast(overlay);
    Main.uiGroup.add_child(overlay);
    return overlay;
}

export function showPreview(overlay, {rect, title}) {
    const size = `${rect.width} × ${rect.height}`;
    const label = overlay.child;
    const heading = label.get_first_child();
    const detail = label.get_last_child();
    heading.text = title;
    detail.text = `${size}   ·   Esc to cancel`;
    // Keep dimensions readable in thin splits and at large text sizes.
    // Measure only when changing targets, never for motion in the same slot.
    const node = overlay.get_theme_node();
    const fitsLabel = () => label.get_preferred_width(-1)[1] <= node.adjust_for_width(rect.width) &&
        label.get_preferred_height(-1)[1] <= node.adjust_for_height(rect.height);
    label.show();
    heading.show();
    label.remove_style_pseudo_class('compact');
    if (!fitsLabel()) {
        detail.text = size;
        label.add_style_pseudo_class('compact');
        if (!fitsLabel()) {
            heading.hide();
            label.visible = fitsLabel();
        }
    }
    overlay.accessible_name = `${title}   ·   ${size}`;
    overlay.set_position(rect.x, rect.y);
    overlay.set_size(rect.width, rect.height);
    overlay.show();
}
