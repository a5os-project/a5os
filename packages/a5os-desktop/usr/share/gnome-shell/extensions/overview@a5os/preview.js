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
    const captionHeight = 42 * scale;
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
    frame.add_style_pseudo_class('empty');
    const count = label('count', 'Empty');
    count.visible = width >= 276 * scale;
    count.x_expand = true;
    count.x_align = Clutter.ActorAlign.END;
    caption.add_child(count);
    return {workspace, frame, name, count, bounds,
        area: {x, y, width, height: h}, windows: []};
}

export function windowPreview(parent, window, source) {
    const frame = new St.Widget({style_class: 'a5os-overview-window'});
    const clone = new Clutter.Clone({source});
    parent.add_child(frame);
    parent.add_child(clone);
    return {window, frame, clone};
}

export function populate(card, items, scale) {
    // A resize on one workspace should leave the other live previews alone.
    if (card.windows.length === items.length &&
        items.every((item, i) => item === card.windows[i] &&
            item.sourceWidth === item.clone.source.width && item.sourceHeight === item.clone.source.height))
        return;
    card.windows = items;
    card.count.text = items.length === 0 ? 'Empty' :
        items.length === 1 ? '1 window' : items.length + ' windows';
    if (!items.length) {
        card.frame.add_style_pseudo_class('empty');
        return;
    }
    card.frame.remove_style_pseudo_class('empty');
    const {x, y, width, height} = card.area;
    const columns = Math.ceil(Math.sqrt(items.length));
    const gap = Math.min(16 * scale, Math.floor(height / (columns + 2)));
    const cells = grid(items.length, columns, width - gap * 2, height - gap * 2, gap);
    const inset = Math.min(4 * scale, Math.floor(gap / 2));
    items.forEach((item, i) => {
        const cell = cells[i];
        cell.x += x + gap;
        cell.y += y + gap;
        item.cell = cell;
        item.inset = inset;
        fitPreview(item, item.clone.source);
    });
}

// A client's aspect ratio affects only its own fit within the grid.
export function resizePreviews(items) {
    for (const item of items) {
        const source = item.clone.source;
        // A replaced or unmapped surface requires a full membership update.
        if (!source || source !== item.window.get_compositor_private() ||
            source.width <= 0 || source.height <= 0)
            return false;
        if (item.sourceWidth !== source.width || item.sourceHeight !== source.height)
            fitPreview(item, source);
    }
    return true;
}

function fitPreview(item, {width, height}) {
    const {cell, inset, clone, frame} = item;
    item.sourceWidth = width;
    item.sourceHeight = height;
    const factor = Math.min(cell.width / width, cell.height / height, 1);
    const w = Math.max(1, Math.round(width * factor));
    const h = Math.max(1, Math.round(height * factor));
    const left = cell.x + Math.floor((cell.width - w) / 2);
    const top = cell.y + Math.floor((cell.height - h) / 2);
    item.bounds = {x: left, y: top, width: w, height: h};
    clone.set_position(left, top);
    clone.set_size(w, h);
    // Keep the focus outline outside opaque client surfaces.
    frame.set_position(left - inset, top - inset);
    frame.set_size(w + 2 * inset, h + 2 * inset);
}
