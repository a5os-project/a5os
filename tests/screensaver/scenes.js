import Cairo from 'cairo';
import Gdk from 'gi://Gdk?version=4.0';
import {scenes} from '../../packages/a5os-desktop/usr/share/gnome-shell/extensions/screensaver@a5os/scenes.js';

// The Shell fixture checks live input during the opening seconds. Seek
// straight to later encounters here, including on a resized canvas.
const moments = {
    raid: [0, 1.53, 4.12, 6.55, 12.59, 16, 33], // slash, rain, storm, loot and the next dragons
    outpost: [0, 2.85, 5.07, 9.94, 11.6, 16, 22], // build, combat, airstrike and return
    arena: [0, 0.46, 5.12, 8, 15.52, 17.81, 20], // fire, reload, armor, carrier and next wave
};

function render(draw, time, cache, w = 384, h = 216) {
    const surface = new Cairo.ImageSurface(Cairo.Format.RGB24, w, h);
    const cr = new Cairo.Context(surface);
    try {
        draw(cr, w, h, time, cache);
    } finally {
        cr.$dispose();
    }
    return Gdk.pixbuf_get_from_surface(surface, 0, 0, w, h).read_pixel_bytes();
}

for (const [id, draw] of Object.entries(scenes)) {
    const cache = {};
    const frames = moments[id].map(time => render(draw, time, cache));
    render(draw, 1.2, cache, 360, 640);
    for (const [i, time] of moments[id].entries()) {
        if (!frames[i].equal(render(draw, time, cache)))
            throw new Error(id + ' depends on earlier frames at ' + time);
        if (frames.slice(0, i).some(frame => frame.equal(frames[i])))
            throw new Error(id + ' repeated an earlier encounter at ' + time);
    }
    print('SCENES PASS', id);
}
