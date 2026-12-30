import {beam, burst, caption, clamp, ease, game, logo, noise, TAU} from './pixels.js';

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

const returning = rover.map(row => [...row].reverse().join(''));

function harvester(p, x, y, direction, cargo) {
    diamond(p, x, y + 2, 10, 0x473d35);
    p.sprite(x - 7, y - 7, direction > 0 ? returning : rover, {k: ink, s: steel, w: white, o: amber, b: 0x197898});
    if (cargo)
        deposit(p, x - direction * 3, y - 5, 3, 0);
    p.rect(x - 6, y - 17, 12, 3, ink);
    p.rect(x - 5, y - 16, 10, 1, 0x7cff57);
}

const jet = [
    '.....kk.............', '.....kwwkk..........', '......kswwkk........',
    'kk....ksswwwkk......', 'kokkkkksswwwwkkkk...', '.koowwwwwwwbbcswwkk.',
    '.kssoooossssssbbbssk', 'kkkkkkksswwwkkkkkkk.', '......kswwkk........',
    '.....kwwkk..........', '.....kk.............',
];

const tank = [
    '....kkkkkkkkk.....', '..kksssssswwwkk...', '.kskkkwwwwwssskk..',
    'ksssoooowwwoooosk.', 'kskkoooooooookksk.', 'kwwkksssssskkwssk.',
    'ksswwwwwwwwoooskk.', '.kkkssssssskkkksk.', '..kskkkkkkkskskk..',
    '...kkkskskskkk....', '......kkkkk.......',
];

function armor(p, x, y, tx, ty, enemy, hp, selected) {
    const color = enemy ? 0xf03d45 : 0xffae34;
    diamond(p, x, y + 3, 12, 0x323836);
    if (selected) {
        diamond(p, x, y + 2, 15, 0x9fff87);
        diamond(p, x, y + 2, 13, 0x3c5637);
    }
    p.sprite(x - 9, y - 7, tank, {k: ink, w: enemy ? 0xff8664 : white, s: steel, o: color});
    const angle = Math.atan2(ty - y, tx - x);
    beam(p, x, y - 5, x + 13 * cos(angle), y - 5 + 13 * sin(angle), 4, ink);
    beam(p, x, y - 6, x + 13 * cos(angle), y - 6 + 13 * sin(angle), 2, color);
    p.rect(x - 8, y - 16, 16, 4, ink);
    p.rect(x - 7, y - 15, 14 * hp, 2, enemy ? 0xff5e53 : 0x7aff6e);
}

// A round travels between the actual unit positions and leaves a short trail.
function projectile(p, x, y, tx, ty, age, color) {
    if (age < -0.44 || age > 0.35)
        return;
    if (age >= 0) {
        burst(p, tx, ty, age, color, 12);
        return;
    }
    const f = 1 + age / 0.44;
    const dx = tx - x;
    const dy = ty - y;
    beam(p, x + dx * f, y + dy * f, x + dx * (f - 0.2), y + dy * (f - 0.2), 3, color);
    p.glint(x + dx * f, y + dy * f, 2, 0xffef99);
}

function wreck(p, x, y, age) {
    if (age < 0 || age > 3.6)
        return;
    diamond(p, x, y, 12 * clamp(3.6 - age), 0x352333);
    burst(p, x, y - 3, age, 0xff672c);
    for (let j = 0; j < 5; j++) {
        const f = (age + j / 5) % 1;
        const r = (2 + 3 * f) * clamp(3.6 - age);
        p.rect(x + 5 * sin(f * 3 + j) - r, y - 5 - 24 * f, r * 2, r * 2,
            f < 0.2 ? amber : f < 0.5 ? 0x42353f : 0x756467);
    }
}

function turret(p, x, y, t) {
    const build = ease((t - 2) / 2.2) * ease((17.8 - t) / 0.7);
    slab(p, x, y, 19, 3, steel);
    if (!build)
        return;
    const top = y - 4 - 15 * build;
    slab(p, x, y - 3, 14, build * 15, amber);
    slab(p, x, top, 10, 5, white);
    if (build < 1) {
        p.rect(x - 15, top - 13, 30, 5, ink);
        p.rect(x - 14, top - 12, 28 * build, 3, 0x67fcff);
        p.glint(x + 9 * sin(t * 15), top, 4, 0x78edff);
    } else {
        for (const offset of [-2, 2]) {
            beam(p, x, top + offset, x + 16, top + offset - 10, 3, ink);
            beam(p, x, top + offset, x + 16, top + offset - 10, 1, white);
        }
    }
}

function orders(p, x, y, t) {
    if (t > 2.8)
        return;
    const drag = ease(t / 1.1);
    const send = ease((t - 1.16) / 0.73);
    const w = 65 * drag;
    const h = 36 * drag;
    if (t < 1.15) {
        for (const k of [0, 1]) {
            p.rect(x + k * w, y, 1, h, 0x9fff83);
            p.rect(x, y + k * h, w, 1, 0x9fff83);
        }
    }
    const dx = x + w + send * 69;
    const dy = y + h - send * 19;
    if (t > 1.9) {
        const r = 21 * clamp((2.8 - t) / 0.9);
        for (const dir of [-1, 1])
            p.glint(dx + r * dir, dy, 3, 0xaaff84);
    }
    p.polygon(ink, [dx, dy, dx + 1, dy + 15, dx + 5, dy + 10, dx + 13, dy + 9]);
    p.polygon(white, [dx + 2, dy + 3, dx + 2, dy + 11, dx + 5, dy + 8, dx + 10, dy + 8]);
}

function skirmish(p, cx, cy, t, wave) {
    const deploy = ease((t - 1.91) / 2.2);
    const retreat = ease((t - 10) / 5);
    const front = deploy - retreat;
    const stand = cx + 105;
    for (let i = 0; i < 3; i++) {
        const x = cx - 27 + i * 22 + (64 - i * 3) * front;
        const y = cy - 64 - (i % 2) * 13 + 7 * front;
        const impact = 5.18 + i * 1.42;
        const move = ease((t - 1.3 - i * 0.63) / 3);
        const ex = stand + 16 * (i % 2) + (wave % 2 ? 0 : p.w / 2 + 32) * (1 - move);
        const ey = cy - 57 - 13 * i + 4 * sin(wave + i) - (1 - move) * (wave % 2 ? p.h / 2 : 35);
        const age = t - impact;
        if (age < 0)
            armor(p, ex, ey, x, y, true, age < -0.58 ? 1 : 0.38, false);
        else
            wreck(p, ex, ey, age);
        const health = t < impact - 0.85 ? 1 : 0.46 + 0.54 * retreat;
        armor(p, x, y, ex, ey, false, health, t > 1.15 && t < 9.5);
        projectile(p, ex, ey - 5, x, y - 4, age + 0.85, 0xff433f);
        projectile(p, x, y - 5, ex, ey - 4, age + 0.58, 0xffcd46);
        projectile(p, cx + 72, cy - 39, ex, ey - 4, age, 0x69ffff);
    }
    orders(p, cx - 38, cy - 94, t);
}

// The second column flanks the mines. The lead jet designates its targets
// as it crosses the southern edge, then the wingmen follow through.
function strike(p, cx, cy, t, wave) {
    const dir = wave % 2 ? -1 : 1;
    const lead = cx + dir * (t - 12) * 108;
    const altitude = cy + 40;
    for (let i = 0; i < 4; i++) {
        const at = 12.02 + i * 0.31;
        const d = ease((t - 7.3 - i * 0.24) / 4.1);
        const tx = cx + dir * (-50 + 33 * i + (1 - d) * (p.w / 2 + 80));
        const ty = cy + 78 + 12 * (i % 2);
        if (t < at)
            armor(p, tx, ty, cx, cy, true, 1, false);
        else
            wreck(p, tx, ty, t - at);
        projectile(p, lead, altitude, tx, ty, t - at, 0xffae2e);
    }
    for (const offset of [-1, 0, 1]) {
        const x = lead - dir * abs(offset) * 31;
        const y = altitude + offset * 16;
        diamond(p, x, y + 18, 8, 0x31433a);
        p.rect(x - dir * 16, y, dir * 12, 2, 0x65f6ff);
        p.sprite(x - 10, y - 5, dir > 0 ? jet : westbound,
            {k: ink, s: steel, w: white, o: amber, b: 0x197898, c: 0x2fffff});
    }
}
const westbound = jet.map(row => [...row].reverse().join(''));

export const outpost = game((p, time) => {
    const cx = round(p.w / 2);
    const cy = round(p.h / 2);
    const t = (time + 0.65) % 18;
    const wave = floor((time + 0.65) / 18);
    tower(p, cx - 88, cy - 44, time);
    turret(p, cx + 72, cy - 20, t);
    skirmish(p, cx, cy, t, wave);
    base(p, cx, cy, time);
    for (const dir of [-1, 1]) {
        const x = cx + 97 * dir;
        const y = cy + 48;
        diamond(p, x, y, 39, 0x344c47);
        for (let i = 0; i < 5; i++)
            deposit(p, x + dir * (i % 3 * 16 - 12), y + floor(i / 3) * 14 - 5, 9, time - i);
        p.glint(x + dir * 6, y - 23, 2 * sin(time * 3), white);
        for (let i = 0; i < 2; i++) {
            const f = ((t + 1) / 6 + i / 2) % 1;
            const d = min(1, (1 - cos(TAU * f)) * 0.53);
            harvester(p, cx + dir * (14 + d * 62 + sin(TAU * f) * 9),
                cy + 28 + d * 16 - sin(TAU * f) * 6, f > 0.5 ? -dir : dir, f > 0.5);
        }
    }
    // Six deliveries per assault fund one turret and one airstrike.
    const delivery = (t + 1) % 3;
    const bank = 100 + 50 * floor((t + 1) / 3) - (t >= 2 ? 100 : 0) - (t >= 11 ? 200 : 0);
    p.rect(8, 8, 51, 18, ink);
    deposit(p, 18, 23, 4, 0);
    caption(p, 40, 12, String(bank).padStart(3, '0'), 0x9bffff, 2);
    if (t >= 2 && t < 2.8)
        caption(p, cx + 72, cy - 48 - (t - 2) * 10, '-100', 0xffc15c);
    if (t >= 11 && t < 11.8)
        caption(p, 35, 29, '-200', 0xffc15c);
    if (delivery < 0.9)
        caption(p, cx, cy + 24 - delivery * 15, '+50', 0x90ffff, 2);
    strike(p, cx, cy, t, wave);
}, 284, terrain);
