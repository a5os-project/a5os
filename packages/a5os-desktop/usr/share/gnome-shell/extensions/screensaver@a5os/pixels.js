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

export function clamp(f) {
    return min(1, max(0, f));
}

export function ease(f) {
    const n = clamp(f);
    return n * n * (3 - 2 * n);
}

export function beam(p, x, y, tx, ty, width, color) {
    const length = Math.hypot(tx - x, ty - y) || 1;
    const dx = (ty - y) * width / (2 * length);
    const dy = (x - tx) * width / (2 * length);
    p.polygon(color, [x + dx, y + dy, tx + dx, ty + dy, tx - dx, ty - dy, x - dx, y - dy]);
}

export function burst(p, x, y, age, color, radius = 22) {
    if (age < 0 || age > 0.48)
        return;
    const f = age / 0.48;
    for (let i = 0; i < 13; i++) {
        const d = (0.45 + noise(i) * 0.75) * radius * (1 - (1 - f) ** 2);
        const dx = x + d * Math.cos(i * 2.4);
        const dy = y + d * sin(i * 2.4) + radius * f * f * 0.45;
        const r = round((1 - f) * (2 + i % 4));
        p.rect(dx - r, dy - r, 2 * r, 2 * r, i % 3 ? color : 0xfff8bb);
    }
    if (f < 0.4)
        p.glint(x, y, 13 - f * 30, 0xfff6bb);
}

// Three-bit rows keep combat text on the same pixel grid as the sprites.
const font = {
    0: '75557', 1: '26227', 2: '71747', 3: '71717', 4: '55711',
    5: '74717', 6: '74757', 7: '71122', 8: '75757', 9: '75717',
    '+': '02720', '-': '00700', A: '25755',
    D: '65556', E: '74647', L: '44447', O: '75557', P: '75744',
    R: '75655', V: '55552', W: '55775', X: '55255',
};

export function caption(p, x, y, text, color, size = 1) {
    const cr = p.cr;
    const left = round(x - (text.length * 4 - 1) * size / 2);
    for (const shadow of [true, false]) {
        cr.setSourceRGB(...rgb(shadow ? 0x190f29 : color));
        const pad = shadow ? 1 : 0;
        for (let i = 0; i < text.length; i++) {
            const glyph = font[text[i]];
            if (!glyph)
                continue;
            for (let j = 0; j < 5; j++) {
                for (let k = 0; k < 3; k++) {
                    if (glyph[j] & (4 >> k))
                        cr.rectangle(left + (4 * i + k) * size - pad, round(y) + j * size - pad,
                            size + 2 * pad, size + 2 * pad);
                }
            }
        }
        cr.fill();
    }
    p.color = color;
}
