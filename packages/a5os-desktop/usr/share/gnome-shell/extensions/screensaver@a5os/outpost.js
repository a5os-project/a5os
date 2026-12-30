import {game, logo, noise, TAU} from './pixels.js';

const {sin, cos, abs, round, floor, min} = Math;
const steel = 0x566776;
const ink = 0x182833;
const white = 0xe9e6c6;
const amber = 0xffa343;

function diamond(p, x, y, r, color) {
    p.polygon(color, [x, y - r / 2, x + r, y, x, y + r / 2, x - r, y]);
}

function pine(p, x, y, size) {
    diamond(p, x + 3, y, size, 0x233d3a);
    p.rect(x - 1, y - 10, 3, 11, 0x372f2e);
    for (let j = 0; j < 3; j++) {
        const d = size - j * 2;
        const top = y - 4 - j * 5 - d * 1.5;
        p.polygon(0x143635, [x, top, x + d, top + d * 1.5, x, top + d * 1.8, x - d, top + d * 1.5]);
        p.polygon(j === 2 ? 0x7da945 : 0x458046, [x, top, x, top + d, x - d, top + d * 1.5]);
    }
}

function terrain(p) {
    const cx = round(p.w / 2);
    const cy = round(p.h / 2);
    p.rect(0, 0, p.w, p.h, 0x507845);
    for (let i = 0; i < p.w * p.h / 115; i++) {
        const x = noise(3 * i) * p.w;
        const y = noise(3 * i + 1) * p.h;
        if (i % 3)
            diamond(p, x, y, 4 + 8 * noise(3 * i + 2), i % 2 ? 0x557e45 : 0x497144);
        else
            p.rect(x, y, 3, 2, 0x86a346);
    }
    for (let i = 0; i < p.w * p.h / 490; i++) {
        const x = noise(i + 11) * p.w;
        const y = noise(i + 9) * p.h;
        if (abs(x - cx) + abs(y - cy) * 1.7 > 181)
            pine(p, x, y, 7 + noise(i) * 5);
    }
    for (const dir of [-1, 1]) {
        for (let i = -10; i <= 10; i++) {
            const x = cx + i * 10;
            const y = cy + i * 5 * dir;
            diamond(p, x, y, 24, 0x83784e);
            diamond(p, x, y, 20, 0xaf965f);
            p.rect(x - 4, y, 5, 1, 0xd0ab6d);
        }
    }
}

// Stacked isometric slabs give roofs, walls and their lit edges the same projection.
function slab(p, x, y, r, h, color) {
    p.polygon(ink, [x - r, y - h, x + r, y - h, x + r, y,
        x, y + r / 2, x - r, y]);
    p.polygon(steel, [x - r + 1, y - h, x, y - h, x, y + r / 2 - 2, x - r + 1, y - 2]);
    diamond(p, x, y - h, r, color);
}

function base(p, x, y, t) {
    slab(p, x, y, 56, 6, 0x728388);
    slab(p, x, y - 5, 48, 16, white);
    for (const dir of [-1, 1]) {
        for (let i = 0; i < 6; i++) {
            p.rect(x + dir * (15 + i * 5) - 2, y - i * 2.5, 4, 5, ink);
            p.rect(x + dir * (15 + i * 5) - 2, y - i * 2.5, 3, 2,
                floor(t * 4) % 6 === i ? white : 0x55e6ef);
        }
        slab(p, x + dir * 38, y + 1, 12, 16, amber);
        p.rect(x + dir * 38 - 1, y - 32, 2, 17, ink);
        p.rect(x + dir * 38 - 1, y - 33, 2, 3, sin(4 * t) > 0 ? 0xff4037 : white);
    }
    slab(p, x, y - 20, 37, 5, amber);
    slab(p, x, y - 25, 33, 3, 0x273440);
    p.sprite(x - 12, y - 35, logo, {A: 0xfffae0, 5: amber});
    slab(p, x, y + 19, 13, 13, white);
    p.rect(x - 7, y + 11, 14, 11, ink);
    p.rect(x - 6, y + 11, 12, 2, amber);
    for (const dx of [-1, 1]) {
        for (const dy of [-1, 1]) {
            p.rect(x + dx * 60, y - 11 + dy * 42, -dx * 10, 1, 0x92ff72);
            p.rect(x + dx * 60, y - 11 + dy * 42, 1, -dy * 9, 0x92ff72);
        }
    }
}

function tower(p, x, y, t) {
    slab(p, x, y, 26, 6, 0x9ca6a0);
    slab(p, x, y - 5, 18, 19, white);
    slab(p, x, y - 24, 11, 4, amber);
    p.rect(x - 2, y - 40, 4, 12, ink);
    for (let i = 0; i < 3; i++)
        p.rect(x - 14 + i * 4, y - 18 + i * 2, 3, 5, ink);
    const d = 13 * cos(t * 2);
    p.polygon(ink, [x - 17, y - 39 - d / 2, x + 17, y - 39 + d / 2, x, y - 31]);
    p.polygon(white, [x - 17, y - 42 - d / 2, x + 17, y - 42 + d / 2, x, y - 34]);
    p.rect(x + d - 1, y - 47, 3, 6, amber);
    p.glint(x + d, y - 48, 1, 0x65ffff);
}

function deposit(p, x, y, r, t) {
    const h = r * (1.7 + 0.34 * cos(t));
    p.polygon(0x123c61, [x - r, y, x - r, y - h, x, y - h - r, x + r, y - h,
        x + r, y, x, y + r * 0.5]);
    p.polygon(0x17a8e1, [x - r + 1, y - 1, x - r + 1, y - h, x, y - h - r, x, y + r * 0.3]);
    p.polygon(0x61ffed, [x - r, y - h, x, y - h - r, x + r, y - h, x, y - h + r * 0.5]);
    if (r > 4) {
        for (const dir of [-1, 1])
            deposit(p, x + dir * r, y + 3, r * 0.58, t + dir);
    }
}

const rover = [
    '....kkkkkkk....', '..kkssssswwkk..', '.kwwwwwwwssssk.',
    'kwwbbbbwwsssssk', 'kowsbbbwooooosk', 'koowwwwooooookk',
    'kkkoooooookkkkk', 'kskwwkkkkkskskk', '.kkkkkskskkkkk.',
    '......kkkk.....',
];

function unit(p, x, y, cargo) {
    diamond(p, x, y + 2, 10, 0x473d35);
    p.sprite(x - 7, y - 7, rover, {k: ink, s: steel, w: white, o: amber, b: 0x197898});
    if (cargo)
        deposit(p, x + 3, y - 5, 3, 0);
    p.rect(x - 6, y - 17, 12, 3, ink);
    p.rect(x - 5, y - 16, 10, 1, 0x7cff57);
}

const jet = [
    '.....kk.............', '.....kwwkk..........', '......kswwkk........',
    'kk....ksswwwkk......', 'kokkkkksswwwwkkkk...', '.koowwwwwwwbbcswwkk.',
    '.kssoooossssssbbbssk', 'kkkkkkksswwwkkkkkkk.', '......kswwkk........',
    '.....kwwkk..........', '.....kk.............',
];

function flyover(p, cx, cy, t) {
    const lead = (t / 13 % 1) * (p.w + 180) - 50;
    for (const dir of [-1, 0, 1]) {
        const x = lead - abs(dir) * 29;
        const y = cy + 56 + 0.1 * (cx - x) + dir * 16;
        diamond(p, x + 7, y + 18, 8, 0x31433a);
        p.rect(x - 9, y + 5, 12, 2, 0x65f6ff);
        p.rect(x - 4, y + 5, 8, 1, white);
        p.sprite(x, y, jet, {k: ink, s: steel, w: white, o: amber, b: 0x197898, c: 0x2fffff});
    }
}

export const outpost = game((p, t) => {
    const cx = round(p.w / 2);
    const cy = round(p.h / 2);

    tower(p, cx - 88, cy - 44, t);
    // The patrol passes behind the command center on its way north.
    for (let i = 0; i < 4; i++) {
        const angle = TAU * t / 12 - i * 0.55;
        unit(p, cx + 74 + 39 * cos(angle), cy - 33 + 18 * sin(angle) - 18 * cos(angle), false);
    }
    base(p, cx, cy, t);
    for (const dir of [-1, 1]) {
        const x = cx + 97 * dir;
        const y = cy + 48;
        diamond(p, x, y, 39, 0x344c47);
        for (let i = 0; i < 5; i++)
            deposit(p, x + dir * (i % 3 * 16 - 12), y + floor(i / 3) * 14 - 5, 9, t - i);
        p.glint(x + dir * 6, y - 23, 2 * sin(t * 3), white);
        for (let i = 0; i < 2; i++) {
            const f = (t / 7 + i / 2 + dir * 0.09 + 1) % 1;
            const d = min(1, (1 - cos(TAU * f)) * 0.53);
            unit(p, cx + dir * (14 + d * 62 + sin(TAU * f) * 9),
                cy + 28 + d * 16 - sin(TAU * f) * 6, f > 0.5);
        }
    }
    flyover(p, cx, cy, t);
}, 284, terrain);
