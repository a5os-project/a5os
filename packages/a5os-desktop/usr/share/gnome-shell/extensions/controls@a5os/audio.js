import Clutter from 'gi://Clutter';
import St from 'gi://St';
import {Slider} from 'resource:///org/gnome/shell/ui/slider.js';
import {getMixerControl} from 'resource:///org/gnome/shell/ui/status/volume.js';

const CENTER = Clutter.ActorAlign.CENTER;

// A replacement menu can disconnect all open-state handlers before menu-set.
// Avoid disconnecting a second time when the old controls are destroyed.
export function onOpen(menu, owner, callback) {
    const id = menu.connect('open-state-changed', (_menu, open) => {
        if (open)
            callback();
    });
    owner.connect('destroy', () => {
        if (menu.signalHandlerIsConnected(id))
            menu.disconnect(id);
    });
}

// Shell emits open-state-changed before it lays out the popup or moves focus.
// Collapse any number of hidden changes into one refresh of the current state.
export function syncWhenOpen(menu, owner, refresh) {
    let pending = false;
    function sync() {
        pending = !menu.isOpen;
        if (!pending)
            refresh();
    }
    onOpen(menu, owner, () => {
        if (pending)
            sync();
    });
    return sync;
}

function iconButton(icon, name, clicked) {
    const button = new St.Button({
        style_class: 'icon-button flat', icon_name: icon,
        accessible_name: name, can_focus: true, y_align: CENTER,
    });
    button.connect('clicked', clicked);
    return button;
}

function track(player, menu) {
    const row = new St.BoxLayout({style_class: 'cc-player'});
    row.add_child(new St.Widget({style_class: 'cc-cover', y_align: CENTER}));
    const details = new St.BoxLayout({
        orientation: Clutter.Orientation.VERTICAL, x_expand: true, y_align: CENTER,
    });
    const title = new St.Label({style_class: 'cc-track'});
    const artist = new St.Label({style_class: 'cc-artist'});
    details.add_child(title);
    details.add_child(artist);
    row.add_child(details);

    const previous = iconButton('media-skip-backward-symbolic', 'Previous', () => player.previous());
    const play = iconButton('media-playback-start-symbolic', 'Play', () => player.playPause());
    const next = iconButton('media-skip-forward-symbolic', 'Next', () => player.next());
    play.add_style_class_name('cc-play');
    row.add_child(previous);
    row.add_child(play);
    row.add_child(next);
    const sync = syncWhenOpen(menu, row, () => {
        const playing = player.status === 'Playing';
        title.text = player.trackTitle;
        artist.text = player.trackArtists.join(', ') || player.source.title;
        play.icon_name = playing ? 'media-playback-pause-symbolic' : 'media-playback-start-symbolic';
        play.accessible_name = playing ? 'Pause' : 'Play';
        previous.reactive = previous.can_focus = player.canGoPrevious;
        next.reactive = next.can_focus = player.canGoNext;
    });
    player.connectObject('changed', sync, row);
    sync();
    return row;
}

// Reuse Shell's MPRIS players. No extra bus watches or artwork downloads.
export function addPlayers(box, source, menu) {
    box.visible = false;
    const players = new Map();
    function add(player) {
        const row = track(player, menu);
        players.set(player, row);
        box.insert_child_at_index(row, 0);
        box.visible = true;
    }
    source.connectObject('player-added', (_, player) => add(player),
        'player-removed', (_, player) => {
            players.get(player)?.destroy();
            players.delete(player);
            box.visible = players.size > 0;
        }, box);
    source.players.forEach(add);
}

function appVolume(name, normal, menu) {
    let streams = [];
    const row = new St.BoxLayout({style_class: 'cc-stream'});
    const app = new St.BoxLayout({style_class: 'cc-app'});
    const icon = new St.Icon({icon_size: 16});
    app.add_child(icon);
    app.add_child(new St.Label({text: name, y_align: CENTER}));
    const mute = new St.Button({
        style_class: 'button flat cc-mute', child: app, can_focus: true,
    });
    mute.connect('clicked', () => {
        const silence = streams.some(s => !s.is_muted);
        for (const stream of streams) {
            if (!silence && stream.volume === 0 && stream.set_volume(normal / 4))
                stream.push_volume();
            stream.change_is_muted(silence);
        }
    });
    const slider = new Slider(0);
    slider.accessible_name = `${name} volume`;
    // The slider paints its own surface. Highlight the app being adjusted.
    slider.connect('key-focus-in', () => row.add_style_pseudo_class('focus'));
    slider.connect('key-focus-out', () => row.remove_style_pseudo_class('focus'));
    const level = new St.Label({style_class: 'cc-level', y_align: CENTER});
    row.add_child(mute);
    row.add_child(slider);
    row.add_child(level);

    const changed = slider.connect('notify::value', () => {
        const volume = Math.round(slider.value * normal);
        for (const stream of streams) {
            if (stream.set_volume(volume))
                stream.push_volume();
            if (stream.is_muted !== (volume === 0))
                stream.change_is_muted(volume === 0);
        }
    });
    const sync = syncWhenOpen(menu, row, () => {
        const muted = streams.every(s => s.is_muted);
        const value = Math.max(...streams.map(s => s.is_muted ? 0 : s.volume)) / normal;
        slider.block_signal_handler(changed);
        slider.value = value;
        // Shell 51 keeps the last drag position as the base for arrows and scroll.
        // Rebase after external changes, including a louder stream joining the group.
        slider._unsnappedValue = null;
        slider.unblock_signal_handler(changed);
        const strength = value > 2 / 3 ? 'high' : value > 1 / 3 ? 'medium' : 'low';
        icon.icon_name = muted ? 'audio-volume-muted-symbolic' : `audio-volume-${strength}-symbolic`;
        mute.accessible_name = muted ? `Unmute ${name}` : `Mute ${name}`;
        level.text = muted ? 'Muted' : `${Math.round(value * 100)}%`;
    });

    // A second tab from the same app must not replace a focused or dragged slider.
    function setStreams(current) {
        if (streams.length === current.length && current.every(s => streams.includes(s)))
            return;
        for (const stream of streams) {
            if (!current.includes(stream))
                stream.disconnectObject(row);
        }
        for (const stream of current) {
            if (!streams.includes(stream))
                stream.connectObject('notify::volume', sync, 'notify::is-muted', sync, row);
        }
        streams = current;
        sync();
    }
    return {row, setStreams};
}

export function addMixer(box, menu) {
    const control = getMixerControl();
    const rows = new Map();
    box.visible = false;
    const sync = syncWhenOpen(menu, box, () => {
        const apps = new Map();
        for (const stream of control.get_sink_inputs()) {
            if (stream.is_event_stream)
                continue;
            const key = stream.get_application_id() || stream.name || stream.id;
            if (!apps.has(key))
                apps.set(key, []);
            apps.get(key).push(stream);
        }
        for (const [key, {row}] of rows) {
            if (!apps.has(key)) {
                row.destroy();
                rows.delete(key);
            }
        }
        for (const [key, streams] of apps) {
            if (!rows.has(key)) {
                const name = streams[0].name || streams[0].description || 'Audio';
                const app = appVolume(name, control.get_vol_max_norm(), menu);
                rows.set(key, app);
                box.add_child(app.row);
            }
            rows.get(key).setStreams(streams);
        }
        box.visible = rows.size > 0;
    });
    control.connectObject('stream-added', sync, 'stream-removed', sync, box);
    sync();
}
