import Cairo from 'cairo';

const {sin, cos, PI, floor, min, max, abs} = Math;
const TAU = 2 * PI;
const cream = 0xfff5ec;
const sunset = [0xff9566, 0xff5874, 0xffc45c];
const twilight = [0xff9566, 0xf24898, 0x9476ff];

function cycle(palette, i) {
    return palette[(i % palette.length + palette.length) % palette.length];
}

function smooth(t) {
    const v = max(0, min(1, t));
    return v * v * (3 - 2 * v);
}

function rgb(color) {
    return [(color >> 16) / 255, (color >> 8 & 255) / 255, (color & 255) / 255];
}

function gradient(pattern, stops) {
    for (const [stop, color, alpha = 1] of stops)
        pattern.addColorStopRGBA(stop, ...rgb(color), alpha);
    return pattern;
}

// Keep the two paths in backgrounds/a5os/wordmark.svg separate for the accent.
function wordmark(cr, paint) {
    cr.moveTo(0, 19);
    for (const [x, y] of [[6, 5], [9, 5], [15, 19], [11.4, 19], [7.5, 9.3], [3.6, 19]])
        cr.lineTo(x, y);
    cr.closePath();
    paint(false);
    cr.moveTo(10.6, 5);
    for (const [x, y] of [[24, 5], [22.8, 8], [15, 8], [16, 10]])
        cr.lineTo(x, y);
    cr.arc(19.5, 14.5, 4.5, -PI / 2, PI / 2);
    cr.lineTo(16.8, 19);
    cr.lineTo(15.5, 16);
    cr.arcNegative(19.5, 14.5, 1.5, PI / 2, -PI / 2);
    cr.lineTo(14, 13);
    cr.closePath();
    paint(true);
}

function mark(cr, accent, alpha, reverse = false) {
    wordmark(cr, five => {
        cr.setSourceRGBA(...rgb(five !== reverse ? accent : cream), alpha);
        cr.fill();
    });
}

function rabbitHole(cr, w, h, seconds) {
    // The bowl's child is 1/7 scale, centred at (18, 14.5). Zoom around
    // its fixed point so that each child replaces its parent exactly.
    const px = 19;
    const py = 14 + 11 / 12;
    const unit = min(w * (w < h ? 0.8 : 0.55) / 24, h * 0.5 / 14);
    const x = w / 2 + (px - 12) * unit;
    const y = h / 2 + (py - 12) * unit;
    const time = seconds % 18 / 6;
    const z = time - 0.8 * sin(TAU * time) / TAU;
    const zoom = 7 ** (z - floor(z));
    const radius = Math.hypot(w, h);
    cr.setSource(gradient(new Cairo.RadialGradient(x, y, 0, x, y, radius * 0.74),
        [[0, 0x451736], [0.36, 0x1e0e29], [1, 0x080713]]));
    cr.paint();
    cr.translate(x, y);
    cr.rotate(0.09 * sin(TAU * time));

    function branch(cx, cy, size, depth) {
        if (size < 0.2 || Math.hypot(cx, cy) - 14 * size > radius)
            return;
        const alpha = smooth((size - 0.2) / 0.6);
        const accent = cycle(sunset, floor(z) + depth);
        cr.save();
        cr.translate(cx, cy);
        cr.scale(size, size);
        cr.translate(-12, -12);
        // Parallel edges follow both outlines into the next generation.
        wordmark(cr, five => {
            const color = rgb(five ? accent : cream);
            for (const [width, opacity] of [[1.12, 0.12], [0.64, 0.28], [0.25, 0.45]]) {
                cr.setSourceRGBA(...color, alpha * opacity);
                cr.setLineWidth(width);
                cr.strokePreserve();
            }
            cr.setSourceRGBA(...color, alpha);
            cr.fill();
        });
        cr.restore();
        branch(cx - 4.5 * size, cy + 5.2 * size, size / 5, depth + 1);
        branch(cx + 6 * size, cy + 2.5 * size, size / 7, depth + 1);
    }
    const size = unit * zoom * 7;
    branch((12 - px) * size, (12 - py) * size, size, -1);
}

function clockwork(cr, w, h, seconds) {
    // After each beat the next outer slot has the same sixfold orientation.
    // The persistent ring number determines its colour and direction.
    const time = seconds % 18 / 3;
    const beat = floor(time);
    const diagonal = Math.hypot(w, h);
    const short = min(w, h);
    cr.translate(w * 0.5 + 0.018 * short * sin(TAU * seconds / 18),
        h * 0.5 + 0.018 * short * sin(TAU * seconds / 9));
    cr.setSource(gradient(new Cairo.RadialGradient(0, 0, 0, 0, 0, diagonal * 0.64),
        [[0, 0x431949], [0.45, 0x180d27], [1, 0x080616]]));
    cr.paint();
    const base = short * 0.42;
    for (let j = 3; j >= -12; j--) {
        const id = j - beat;
        const t = min(1, max(0, (time - beat - 0.017 * (3 - j)) * 1.8));
        const radius = base * 1.75 ** (j + smooth(t));
        if (radius > diagonal * 0.75 || radius < 5)
            continue;
        const back = 1 + 2.7 * (t - 1) ** 3 + 1.7 * (t - 1) ** 2;
        const angle = j * PI / 6 + (id % 2 ? -PI / 6 : PI / 2) * back;
        const accent = cycle(twilight, id);
        const alpha = smooth((radius - 5) / 20);
        cr.save();
        cr.rotate(angle);
        cr.scale(radius, radius);
        cr.setLineWidth(1 / radius);
        cr.setSourceRGBA(...rgb(accent), 0.32 * alpha);
        cr.arc(0, 0, 0.738, 0, TAU);
        cr.stroke();
        for (let i = 0; i < 6; i++) {
            cr.save();
            cr.translate(0, -1);
            cr.scale(1 / 29, 1 / 29);
            cr.translate(-12, -12);
            mark(cr, accent, alpha);
            cr.restore();
            cr.rotate(PI / 6);
            cr.setSourceRGBA(...rgb(accent), alpha);
            cr.moveTo(0, -0.91);
            cr.lineTo(0.025, -1);
            cr.lineTo(0, -1.09);
            cr.lineTo(-0.025, -1);
            cr.fill();
            cr.rotate(PI / 6);
        }
        cr.restore();
    }
}

function horizon(cr, w, h, seconds) {
    const time = seconds % 30 / 5;
    const y = h * 0.5 + 0.018 * h * sin(TAU * seconds / 30);
    cr.setSource(gradient(new Cairo.LinearGradient(0, y - h / 2, 0, y + h / 2), [
        [0, 0x100b2e], [0.32, 0x422258], [0.465, 0xad3963], [0.496, 0xff894c],
        [0.5, 0xffe399], [0.507, 0xdf5946], [0.59, 0x602554], [0.79, 0x211742], [1, 0x090b23],
    ]));
    cr.paint();
    // Each row has two children per cell. A flip travels from the vanishing
    // point outwards, mirrored below the horizon with a lateral ripple.
    const pulse = 8 - 11 * (time % 2) / 2;
    for (let n = floor(time) - 1; n < time + 10; n++) {
        const depth = n - time;
        const cell = h * 0.45 * 2 ** -depth;
        if (cell > h || cell < 12)
            continue;
        const alpha = smooth((cell - 12) / 36);
        const count = Math.ceil(w / 2 / cell);
        const accent = cycle(sunset, n);
        for (let i = -count; i < count; i++) {
            const x = w / 2 + (i + 0.5) * cell;
            const turn = TAU * smooth((depth - pulse + 0.6 - 0.15 * sin(x / w * TAU)) / 1.2);
            const flip = cos(turn);
            if (abs(flip) < 0.002)
                continue;
            const offset = cell * (0.9 + 0.12 * sin(turn / 2) ** 2);
            for (const side of [-1, 1]) {
                const ripple = side > 0 ? cell * 0.06 * sin(depth * 4 + seconds * TAU / 3) : 0;
                cr.save();
                cr.translate(x + ripple, y + side * offset);
                cr.scale(cell * abs(flip) / 30, -side * cell / 30);
                cr.translate(-12, -12);
                mark(cr, accent, alpha * (side < 0 ? 1 : 0.35), flip < 0);
                cr.restore();
            }
        }
    }
}

export const scenes = {'rabbit-hole': rabbitHole, clockwork, horizon};
