import Clutter from 'gi://Clutter';
import Graphene from 'gi://Graphene';
import Meta from 'gi://Meta';
import St from 'gi://St';
import {BackgroundManager} from 'resource:///org/gnome/shell/ui/background.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

// Center the last row, including when a customized account has fewer than five.
export function grid(count, columns, width, height, gap) {
    const rows = Math.ceil(count / columns);
    const w = Math.floor((width - gap * (columns - 1)) / columns);
    const h = Math.floor((height - gap * (rows - 1)) / rows);
    return Array.from({length: count}, (_, i) => {
        const row = Math.floor(i / columns);
        const length = Math.min(columns, count - row * columns);
        const left = (width - length * w - (length - 1) * gap) / 2;
        return {x: Math.round(left) + (i % columns) * (w + gap),
            y: row * (h + gap), width: w, height: h};
    });
}

export function wallpaper(parent, bounds, radius = 0) {
    // BackgroundContent uses monitor coordinates. Crop centrally to fill
    // each card without stretching the wallpaper on portrait displays.
    const {width, height} = Main.layoutManager.primaryMonitor;
    const zoom = Math.max(bounds.width / width, bounds.height / height);
    const dx = (width * zoom - bounds.width) / 2;
    const dy = (height * zoom - bounds.height) / 2;
    const container = new Clutter.Actor({
        x: bounds.x - dx, y: bounds.y - dy, width: width * zoom, height: height * zoom,
        layout_manager: new Clutter.BinLayout(),
    });
    container.set_clip(dx, dy, bounds.width, bounds.height);
    parent.add_child(container);
    // Shell shares the loaded background across all five actors.
    const manager = new BackgroundManager({
        container, monitorIndex: Main.layoutManager.primaryIndex,
        controlPosition: false, useContentSize: false,
    });
    if (radius) {
        const clip = new Graphene.Rect().init(dx / zoom, dy / zoom,
            bounds.width / zoom, bounds.height / zoom);
        const round = () => {
            const {content} = manager.backgroundActor;
            content.set_rounded_clip_bounds(clip);
            content.set_rounded_clip_radius(radius / zoom);
        };
        round();
        manager.connect('changed', round);
    }
    container.connect('destroy', () => manager.destroy());
}

export function preview(parent, workspace, bounds, active, scale) {
    const {x, y, width, height} = bounds;
    const captionHeight = 38 * scale;
    const h = height - captionHeight;
    const border = 5 * scale;
    wallpaper(parent, {x: x + border, y: y + border, width: width - 2 * border,
        height: h - 2 * border}, 12 * scale);
    const frame = new St.Widget({style_class: 'a5os-overview-frame', x, y, width, height: h});
    parent.add_child(frame);
    const caption = new St.BoxLayout({
        style_class: 'a5os-overview-caption', x: x + border, y: y + h,
        width: width - 2 * border, height: captionHeight,
    });
    parent.add_child(caption);
    const label = (style, text) => new St.Label({
        style_class: 'a5os-overview-' + style, text, y_align: Clutter.ActorAlign.CENTER,
    });
    const name = Meta.prefs_get_workspace_name(workspace.index());
    caption.add_child(label('name', name));
    if (active)
        caption.add_child(label('active', 'Current'));
    const count = label('count', '');
    count.visible = width >= 276 * scale;
    count.x_expand = true;
    count.x_align = Clutter.ActorAlign.END;
    caption.add_child(count);
    const layer = new Clutter.Actor();
    parent.add_child(layer);
    return {workspace, frame, name, count, layer, bounds,
        area: {x, y, width, height: h}, windows: []};
}

export function populate(card, windows, scale) {
    card.layer.destroy_all_children();
    card.count.text = windows.length === 0 ? 'Empty' :
        windows.length === 1 ? '1 window' : windows.length + ' windows';
    if (!windows.length) {
        card.windows = [];
        return;
    }
    const {x, y, width, height} = card.area;
    const columns = Math.ceil(Math.sqrt(windows.length));
    const gap = Math.min(12 * scale, Math.floor(height / (columns + 2)));
    const cells = grid(windows.length, columns, width - gap * 2, height - gap * 2, gap);
    card.windows = windows.map((window, i) => {
        const source = window.get_compositor_private();
        const cell = cells[i];
        const factor = Math.min(cell.width / source.width, cell.height / source.height, 1);
        const w = Math.round(source.width * factor);
        const h = Math.round(source.height * factor);
        const bounds = {x: x + gap + cell.x + Math.floor((cell.width - w) / 2),
            y: y + gap + cell.y + Math.floor((cell.height - h) / 2), width: w, height: h};
        const frame = new St.Widget({...bounds, style_class: 'a5os-overview-window'});
        card.layer.add_child(frame);
        const clone = new Clutter.Clone({source, ...bounds});
        card.layer.add_child(clone);
        return {window, bounds, frame, clone};
    });
}
