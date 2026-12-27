import Clutter from 'gi://Clutter';
import St from 'gi://St';
import {Slider} from 'resource:///org/gnome/shell/ui/slider.js';
import {getMixerControl} from 'resource:///org/gnome/shell/ui/status/volume.js';

const CENTER = Clutter.ActorAlign.CENTER;

function iconButton(icon, name, clicked) {
    const button = new St.Button({
        style_class: 'icon-button flat', icon_name: icon,
        accessible_name: name, can_focus: true, y_align: CENTER,
    });
    button.connect('clicked', clicked);
    return button;
}

function track(player) {
    const row = new St.BoxLayout({style_class: 'cc-player'});
    row.add_child(new St.Icon({icon_name: 'audio-x-generic-symbolic', style_class: 'cc-note'}));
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
    function sync() {
        const playing = player.status === 'Playing';
        title.text = player.trackTitle;
        artist.text = player.trackArtists.join(', ') || player.source.title;
        play.icon_name = playing ? 'media-playback-pause-symbolic' : 'media-playback-start-symbolic';
        play.accessible_name = playing ? 'Pause' : 'Play';
        previous.reactive = previous.can_focus = player.canGoPrevious;
        next.reactive = next.can_focus = player.canGoNext;
    }
    player.connectObject('changed', sync, row);
    sync();
    return row;
}

// Reuse Shell's MPRIS players. No extra bus watches or artwork downloads.
export function addPlayers(box, source) {
    const players = new Map();
    function add(player) {
        const row = track(player);
        players.set(player, row);
        box.insert_child_at_index(row, 0);
    }
    source.connectObject('player-added', (_, player) => add(player),
        'player-removed', (_, player) => {
            players.get(player)?.destroy();
            players.delete(player);
        }, box);
    source.players.forEach(add);
}

function appVolume(name, streams, normal) {
    const row = new St.BoxLayout({style_class: 'cc-stream'});
    const mute = iconButton('audio-volume-high-symbolic', '', () => {
        const silence = streams.some(s => !s.is_muted);
        for (const stream of streams) {
            if (!silence && stream.volume === 0 && stream.set_volume(normal / 4))
                stream.push_volume();
            stream.change_is_muted(silence);
        }
    });
    const slider = new Slider(0);
    slider.accessible_name = `${name} volume`;
    const level = new St.Label({style_class: 'cc-level', y_align: CENTER});
    row.add_child(mute);
    row.add_child(new St.Label({text: name, style_class: 'cc-app', y_align: CENTER}));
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
    function sync() {
        const muted = streams.every(s => s.is_muted);
        const value = Math.max(...streams.map(s => s.is_muted ? 0 : s.volume)) / normal;
        slider.block_signal_handler(changed);
        slider.value = muted ? 0 : value;
        slider.unblock_signal_handler(changed);
        mute.icon_name = muted ? 'audio-volume-muted-symbolic' : 'audio-volume-high-symbolic';
        mute.accessible_name = muted ? `Unmute ${name}` : `Mute ${name}`;
        level.text = muted ? '0%' : `${Math.round(value * 100)}%`;
    }
    for (const stream of streams)
        stream.connectObject('notify::volume', sync, 'notify::is-muted', sync, row);
    sync();
    return row;
}

export function addMixer(box) {
    const control = getMixerControl();
    const rows = new Map();
    function sync() {
        const apps = new Map();
        for (const stream of control.get_sink_inputs()) {
            if (stream.is_event_stream)
                continue;
            const key = stream.get_application_id() || stream.name || stream.id;
            if (!apps.has(key))
                apps.set(key, []);
            apps.get(key).push(stream);
        }
        // Keep keyboard focus and active drags when a different app starts.
        for (const [key, {row, streams}] of rows) {
            const current = apps.get(key);
            if (current?.length === streams.length && current.every(s => streams.includes(s)))
                continue;
            row.destroy();
            rows.delete(key);
        }
        for (const [key, streams] of apps) {
            if (rows.has(key))
                continue;
            const name = streams[0].name || streams[0].description || 'Audio';
            const row = appVolume(name, streams, control.get_vol_max_norm());
            rows.set(key, {row, streams});
            box.add_child(row);
        }
        box.visible = rows.size > 0;
    }
    control.connectObject('stream-added', sync, 'stream-removed', sync, box);
    sync();
}
