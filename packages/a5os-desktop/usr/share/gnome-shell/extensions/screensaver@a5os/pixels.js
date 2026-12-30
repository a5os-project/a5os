import Cairo from 'cairo';

const {round, min, max, sin, floor} = Math;
export const TAU = 2 * Math.PI;

// Stable scenery, including when a tile moves out of view and comes back.
export function noise(i) {
    const n = sin(i * 83.71 + 12.32) * 43758.5453;
    return n - floor(n);
}

// Pixel centres sampled from the two paths in backgrounds/a5os/wordmark.svg.
export const logo = [
    '......AAA..5555555555555',
    '.....AAAAA.555555555555.',
    '.....AAAAA..55555555555.',
    '....AAAAAAA.555.........',
    '....AAA.AAA..555........',
    '....AAA.AAA..555555555..',
    '...AAAA.AAAA.5555555555.',
    '...AAA...AAA..5555555555',
    '..AAAA...AAAA........555',
    '..AAA.....AAA........555',
    '.AAAA.....AAAA.......555',
    '.AAAA.....AAAA..55555555',
    '.AAA.......AAA..5555555.',
    'AAAA.......AAAA..55555..',
];

function rgb(c) {
    return [(c >> 16) / 255, (c >> 8 & 255) / 255, (c & 255) / 255];
}

// Draw on a fixed pixel grid. Keep the centre of play visible in portrait.
export function game(draw, minWidth, background = null) {
    return (cr, width, height, time, cache = {}) => {
        const unit = min(height / 216, width / minWidth);
        cr.setAntialias(Cairo.Antialias.NONE);
        cr.scale(unit, unit);
        const p = new Pixels(cr, Math.ceil(width / unit), Math.ceil(height / unit));
        // Each live canvas keeps at most one static tile map at game resolution.
        if (background) {
            if (cache.w !== p.w || cache.h !== p.h) {
                const surface = new Cairo.ImageSurface(Cairo.Format.RGB24, p.w, p.h);
                const layer = new Cairo.Context(surface);
                try {
                    layer.setAntialias(Cairo.Antialias.NONE);
                    background(new Pixels(layer, p.w, p.h));
                } finally {
                    layer.$dispose();
                }
                cache.map = new Cairo.SurfacePattern(surface);
                cache.map.setFilter(Cairo.Filter.NEAREST);
                cache.w = p.w;
                cache.h = p.h;
            }
            cr.setSource(cache.map);
            cr.paint();
        }
        draw(p, time);
    };
}

class Pixels {
    constructor(cr, w, h) {
        this.cr = cr;
        this.w = w;
        this.h = h;
    }

    rect(x, y, w, h, color) {
        const cr = this.cr;
        if (this.color !== color) {
            cr.setSourceRGB(...rgb(color));
            this.color = color;
        }
        cr.rectangle(round(x), round(y), round(w), round(h));
        cr.fill();
    }

    polygon(color, points) {
        const cr = this.cr;
        cr.moveTo(round(points[0]), round(points[1]));
        for (let i = 2; i < points.length; i += 2)
            cr.lineTo(round(points[i]), round(points[i + 1]));
        cr.closePath();
        cr.setSourceRGB(...rgb(color));
        cr.fill();
        this.color = color;
    }

    sky(y, h, stops) {
        const gradient = new Cairo.LinearGradient(0, y, 0, y + h);
        for (const [at, color] of stops)
            gradient.addColorStopRGB(at, ...rgb(color));
        this.cr.setSource(gradient);
        this.cr.rectangle(0, y, this.w, h);
        this.cr.fill();
        this.color = null;
    }

    // One fill per ink, even for detailed sprites.
    sprite(x, y, rows, inks, size = 1) {
        const cr = this.cr;
        for (const [ink, color] of Object.entries(inks)) {
            cr.setSourceRGB(...rgb(color));
            for (let j = 0; j < rows.length; j++) {
                const row = rows[j];
                for (let i = row.indexOf(ink); i >= 0; i = row.indexOf(ink, i)) {
                    const start = i;
                    while (row[i] === ink)
                        i++;
                    cr.rectangle(round(x) + start * size, round(y) + j * size, (i - start) * size, size);
                }
            }
            cr.fill();
            this.color = color;
        }
    }

    glint(x, y, r, color) {
        const n = max(0, round(r));
        this.rect(x - n, y, 2 * n + 1, 1, color);
        this.rect(x, y - n, 1, 2 * n + 1, color);
        this.rect(x, y, 1, 1, 0xfffce4);
    }
}
