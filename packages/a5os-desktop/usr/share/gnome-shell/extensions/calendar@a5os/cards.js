import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import GObject from 'gi://GObject';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {NotificationMessage} from 'resource:///org/gnome/shell/ui/messageList.js';

// Shell animates @layout.expansion when a card opens. Give the preview up
// to three lines without expanding its action area or changing the message.
const PreviewLayout = GObject.registerClass({
    Properties: {
        expansion: GObject.ParamSpec.double('expansion', null, null,
            GObject.ParamFlags.READWRITE, 0, 1, 0),
    },
}, class A5OSPreviewLayout extends Clutter.BinLayout {
    get expansion() {
        return this._expansion ?? 0;
    }

    set expansion(value) {
        this._expansion = value;
        this.layout_changed();
    }

    vfunc_get_preferred_height(container, width) {
        const label = container.get_first_child();
        if (!label)
            return [0, 0];
        const line = label.get_preferred_height(-1)[1];
        const full = label.get_preferred_height(width)[1];
        const preview = Math.min(full, line * 3);
        const height = Math.round(preview + (Math.min(full, line * 6) - preview) * this.expansion);
        return [height, height];
    }
});

function move(actor, parent, index) {
    actor.get_parent().remove_child(actor);
    parent.insert_child_at_index(actor, index);
}

// Reuse the live source icon, timestamp, title, links and action actors.
// A notification may still be on screen when the extension is turned off.
function arrange(card) {
    const {child: column, _header: header, titleLabel: title, _bodyBin: body} = card;
    const icon = header.get_first_child();
    const time = header.timeLabel;
    const heading = time.get_parent();
    const source = heading.get_children().find(actor => actor.has_style_class_name('message-source-title'));
    const content = title.get_parent();
    const box = content.get_parent();
    const row = new St.BoxLayout({style_class: 'a5os-notification-row'});
    const text = new St.BoxLayout({
        orientation: Clutter.Orientation.VERTICAL, x_expand: true, y_align: Clutter.ActorAlign.CENTER,
    });
    const nativeLayout = body.layout_manager;
    const oldAlign = time.x_align;
    const timeExpand = time.x_expand;
    const oldExpand = title.x_expand;
    const oldName = icon.accessible_name;
    const {closeButton, expandButton} = header;
    const tools = new St.BoxLayout({y_align: Clutter.ActorAlign.CENTER});
    header.add_child(tools);
    move(expandButton, tools, 0);
    move(closeButton, tools, 1);
    const hover = () => {
        const show = card.hover || card.has_key_focus() || St.Settings.get().high_contrast ||
            global.stage.context.get_backend().get_default_seat().touch_mode;
        tools.opacity = show ? 255 : 0;
        const rtl = card.get_text_direction() === Clutter.TextDirection.RTL;
        time.translation_x = show ? 0 : (rtl ? -tools.width : tools.width);
    };
    const stack = () => {
        const second = card.has_style_pseudo_class('second-in-stack');
        const behind = second || card.has_style_pseudo_class('lower-in-stack');
        column.opacity = behind ? 0 : 255;
        // Shell offsets successive backs by 10 and 7 pixels. Limit paint
        // to that lip so a short card never shines through a taller one.
        if (behind && card.has_allocation()) {
            const lip = (second ? 10 : 7) * St.ThemeContext.get_for_stage(global.stage).scale_factor;
            card.set_clip(0, card.height - lip, card.width, lip);
        } else {
            card.remove_clip();
        }
    };
    tools.connect('notify::width', hover);
    card.connectObject('notify::hover', hover, 'key-focus-in', hover, 'key-focus-out', hover,
        'style-changed', stack, 'notify::allocation', stack, row);
    hover();
    stack();
    column.insert_child_at_index(row, 0);
    row.add_child(text);
    move(icon, row, 0);
    move(header, text, 0);
    move(box, text, 1);
    move(title, heading, 0);
    title.x_expand = true;
    time.x_expand = false;
    time.x_align = Clutter.ActorAlign.END;
    body.layout_manager = new PreviewLayout({expansion: card.expanded ? 1 : 0});
    const sync = () => {
        source.visible = !card.title;
        title.visible = !source.visible;
        icon.accessible_name = source.text;
        body.visible = !!card.body;
    };
    source.connectObject('notify::text', sync, row);
    card.connectObject('notify::title', sync, 'notify::body', sync, row);
    sync();
    card.add_style_class_name('a5os-notice');
    return () => {
        card.remove_style_class_name('a5os-notice');
        card.disconnectObject(row);
        card.remove_clip();
        move(expandButton, header, 1);
        move(closeButton, header, 2);
        tools.destroy();
        time.translation_x = 0;
        column.opacity = 255;
        source.show();
        title.show();
        body.show();
        time.x_align = oldAlign;
        time.x_expand = timeExpand;
        title.x_expand = oldExpand;
        icon.accessible_name = oldName;
        body.remove_transition('@layout.expansion');
        nativeLayout.expansion = card.expanded ? 1 : 0;
        body.layout_manager = nativeLayout;
        move(title, content, 0);
        move(icon, header, 0);
        move(header, column, 0);
        move(box, column, 1);
        row.destroy();
    };
}

export class Notifications {
    constructor(dateMenu) {
        this._cards = new Map();
        this._list = dateMenu._messageList;
        this._menu = dateMenu.menu.actor;
        this._bin = Main.messageTray._bannerBin;
        this._theme = St.ThemeContext.get_for_stage(global.stage);
        this._view = this._list._messageView;
        this._scroll = this._list._scrollView;
        this._sizeStyle = this._list.style;
        this._glass = [];
        this._bannerBlur = new Shell.BlurEffect({mode: Shell.BlurMode.BACKGROUND, brightness: 1});
        const resize = () => {
            const scale = this._theme.scale_factor;
            const monitor = Main.layoutManager.primaryMonitor;
            if (monitor) {
                const width = Math.min(370, Math.floor(monitor.width / scale) - 24);
                this._list.style = `width: ${width}px;`;
            }
            this._bannerBlur.radius = 26 * scale;
            this._queue();
        };
        this._theme.connectObject('notify::scale-factor', resize, this);
        Main.layoutManager.connectObject('monitors-changed', resize, this);
        resize();
        const sync = () => this._queue();
        this._menu.connectObject('notify::allocation', sync, 'notify::translation-y', sync,
            'notify::mapped', sync, this);
        this._scroll.connectObject('notify::allocation', sync, 'destroy', () => {
            this._enabled = false;
        }, this);
        this._view.vadjustment.connectObject('notify::value', sync, this);
        this._view.connectObject('notify::expanded-group', sync, this);
        this._bannerGlass = new St.Widget({reactive: false, x_expand: true, y_expand: true});
        this._bannerGlass.add_effect_with_name('a5os-banner-glass', this._bannerBlur);
        this._bin.connectObject('child-added', (_, card) => this._add(card), this);
        this._footer = this._list._clearButton.get_parent();
        this._track = this._footer.track_hover;
        this._reactive = this._footer.reactive;
        this._footer.reactive = true;
        this._footer.track_hover = true;
        this._update = () => {
            const focus = global.stage.key_focus;
            this._footer.opacity = !this._enabled || this._footer.hover ||
                global.stage.context.get_backend().get_default_seat().touch_mode ||
                (focus && this._footer.contains(focus)) ? 255 : 0;
        };
        this._footer.connectObject('notify::hover', this._update, 'notify::mapped', this._update, this);
        global.stage.connectObject('notify::key-focus', () => {
            if (this._list.mapped)
                this._update();
        }, this);
    }

    _queue() {
        if (!this._enabled || !this._menu.mapped) {
            for (const layer of this._glass)
                layer.hide();
        } else if (!this._pending) {
            // Coalesce allocation changes before touching siblings of the menu.
            this._pending = GLib.idle_add_once(GLib.PRIORITY_HIGH_IDLE, () => {
                this._pending = 0;
                if (this._enabled && this._scroll.mapped)
                    this._position();
            });
        }
    }

    _position() {
        // Shell paints the scroll view offscreen. Sample the desktop behind
        // each visible card separately, leaving the gaps completely clear.
        const scale = this._theme.scale_factor;
        const inset = 5 * scale;
        const [, top] = this._scroll.get_transformed_position();
        const bottom = top + this._scroll.height;
        let count = 0;
        for (const card of this._cards.keys()) {
            if (!card.mapped || !card.has_allocation() || !card.child.opacity || !this._view.contains(card))
                continue;
            const [x, y] = card.get_transformed_position();
            const [width, height] = card.get_transformed_size();
            const start = Math.max(top, y + inset);
            const end = Math.min(bottom, y + height - inset);
            // New groups start at zero scale and can lack a usable
            // stage transform until their first real allocation.
            if (![x, start, end, width].every(Number.isFinite) ||
                end - start < 2 || width - 2 * inset < 2)
                continue;
            let layer = this._glass[count++];
            if (!layer) {
                layer = new St.Widget({reactive: false});
                layer.add_effect_with_name('a5os-history-glass', new Shell.BlurEffect({
                    mode: Shell.BlurMode.BACKGROUND, brightness: 1,
                }));
                Main.uiGroup.insert_child_below(layer, this._menu);
                this._glass.push(layer);
            }
            layer.get_effect('a5os-history-glass').radius = 28 * scale;
            layer.set_position(x + inset, start);
            layer.set_size(width - 2 * inset, end - start);
            layer.show();
        }
        for (let i = count; i < this._glass.length; i++)
            this._glass[i].hide();
    }

    watch(group) {
        const sync = () => this._queue();
        group.connectObject('child-added', (_, item) => this._add(item.child),
            'notify::expanded', sync, 'notify::allocation', sync, this);
        group.get_parent().connectObject('notify::allocation', sync, 'notify::scale-y', sync, this);
        for (const card of group._notificationToMessage.values())
            this._add(card);
    }

    _add(card) {
        if (!this._enabled || !(card instanceof NotificationMessage) || this._cards.has(card))
            return;
        this._cards.set(card, arrange(card));
        const sync = () => this._queue();
        card.connectObject('notify::allocation', sync, 'notify::mapped', sync, 'destroy', () => {
            this._cards.delete(card);
            this._queue();
        }, this);
        this._queue();
    }

    style(enabled) {
        if (this._enabled === enabled)
            return;
        this._enabled = enabled;
        this._queue();
        this._update();
        if (enabled) {
            this._bannerGlass.set_style('margin: 17px;');
            this._bin.insert_child_at_index(this._bannerGlass, 0);
            this._add(Main.messageTray._banner);
            for (const group of this._list._messageView._notificationSourceToGroup.values()) {
                for (const card of group._notificationToMessage.values())
                    this._add(card);
            }
        } else {
            if (this._bannerGlass.get_parent())
                this._bin.remove_child(this._bannerGlass);
            for (const [card, restore] of this._cards) {
                card.disconnectObject(this);
                restore();
            }
            this._cards.clear();
        }
    }

    destroy() {
        this.style(false);
        if (this._pending)
            GLib.Source.remove(this._pending);
        for (const group of this._view._notificationSourceToGroup.values()) {
            group.get_parent().disconnectObject(this);
            group.disconnectObject(this);
        }
        Main.layoutManager.disconnectObject(this);
        this._list.style = this._sizeStyle;
        this._scroll.disconnectObject(this);
        this._view.disconnectObject(this);
        this._view.vadjustment.disconnectObject(this);
        this._bin.disconnectObject(this);
        this._theme.disconnectObject(this);
        this._menu.disconnectObject(this);
        for (const layer of this._glass)
            layer.destroy();
        this._glass = [];
        this._bannerGlass.destroy();
        this._footer.disconnectObject(this);
        global.stage.disconnectObject(this);
        this._footer.track_hover = this._track;
        this._footer.reactive = this._reactive;
        this._footer.opacity = 255;
    }
}
