import {game, logo, noise, TAU} from './pixels.js';

const {sin, cos, abs, round, floor, sqrt, min} = Math;

function sunset(p, x, y, t) {
    p.sky(0, y, [[0, 0x120e40], [0.35, 0x532398], [0.64, 0xde418c],
        [0.88, 0xff8362], [1, 0xffde81]]);
    for (let i = 0; i < p.w / 3; i++)
        p.glint(noise(i) * p.w, noise(i + 75) * y * 0.55, sin(t * 2 + i) ** 14, 0xffacda);
    const r = min(35, y * 0.37);
    for (let i = -floor(r); i <= r; i++) {
        const d = round(sqrt(r * r - i * i));
        if (i > -8 && (i + 8) % 7 <= (i + 8) / 12)
            continue;
        p.rect(x - d, y - 42 + i, 2 * d, 1, i < -20 ? 0xfffaac : i < -6 ? 0xffdf82 :
            i < 10 ? 0xffae68 : i < 22 ? 0xff8468 : 0xff536c);
    }
    for (let i = 0; i < 22; i++) {
        const dx = (noise(i) * p.w + t * 1.7) % (p.w + 45) - 45;
        const dy = y - 46 + noise(i + 24) * 32;
        p.rect(dx, dy, 10 + noise(i + 6) * 36, 1, 0xff8189);
        p.rect(dx + 6, dy - 1, 8, 1, 0xff8189);
    }

    // Two layers of high-rises, leaving a gap for the last sunlight.
    for (let layer = 0; layer < 2; layer++) {
        const color = layer ? 0x24144b : 0x733779;
        for (let i = -1; i < p.w / 9; i++) {
            const left = 9 * i + layer * 4;
            const n = i + layer * 129;
            const height = round(3 + min(1, abs(left - p.w / 2) / 110) * (12 + noise(n) * 44));
            const top = y - height;
            p.rect(left, top, 10, height, color);
            p.rect(left + 3, top - 3, 5, 3, color);
            if (height > 30) {
                p.rect(left + 5, top - 11, 1, 9, color);
                p.rect(left + 5, top - 11, 1, 1, 0xff678b);
            }
            if (!layer)
                continue;
            p.rect(left, top, 1, height, 0x623170);
            for (let j = 2; j < height; j += 3) {
                if (noise(i * 19 + j) > 0.44)
                    p.rect(left + 2, top + j, j % 2 ? 2 : 5, 1, i % 3 ? 0xbf4f96 : 0x6786ec);
            }
        }
    }
}


// Re-project the same gantry at successive depths. Each pass reveals a
// smaller copy on the horizon, with the deck seams locked to the pillars.
function gantry(p, x, y, depth) {
    if (depth > 9)
        return;
    gantry(p, x, y, depth + 1);
    const r = 147 / depth;
    if (r * 0.43 > p.w + 24 && r * 0.53 > p.h)
        return;
    const floorY = y + r * 0.53;
    const top = y - r * 0.76;
    p.rect(x - r, floorY, 2 * r, 1, 0x170e31);
    for (const dir of [-1, 1]) {
        const at = v => x + dir * r * v;
        p.rect(at(0.94), floorY, r * 0.06 * dir, -r * 0.81, 0x180f32);
        p.rect(at(0.94), floorY, r * 0.025 * dir, -r * 0.76, 0x4f3369);
        p.polygon(0x17122d, [at(0.83), floorY, at(0.83), y - r * 0.45, at(0.58), top,
            at(0.43), top, at(0.43), top - r * 0.09, at(0.64), top - r * 0.09,
            at(1.04), y - r * 0.48, at(1.04), floorY]);
        p.polygon(0x593668, [at(0.83), floorY, at(0.83), y - r * 0.45, at(0.58), top,
            at(0.63), top, at(0.9), y - r * 0.47, at(0.9), floorY]);
        p.polygon(0xff537e, [at(0.83), y - r * 0.45, at(0.58), top, at(0.61), top,
            at(0.86), y - r * 0.45]);
        p.rect(at(0.43), top, dir * r * 0.15, -r * 0.023, 0xffc793);
        p.rect(at(0.83), y - r * 0.39, dir * r * 0.024, r * 0.46, 0x46ffff);
        p.rect(at(0.78), y + r * 0.14, dir * r * 0.29, r * 0.39, 0x241d43);
        for (let j = 0; j < 3; j++)
            p.rect(at(0.8), y + (0.19 + j * 0.06) * r, dir * r * 0.14, r * 0.023, 0xff8148);
        p.rect(at(0.27), floorY, dir * r * 0.14, r * 0.016, 0xba76c4);
    }
}

const drone = [
    'kk.....................kk',
    'kpk......kkkkkkk......kpk',
    'kskk...kkwwwwwwwkk...kksk',
    'kwppkkkwwpppppppwwkkkppwk',
    'kpppkswppkkkkkkkppwskpppk',
    '.ksskppkkrrrrrrrkkppkssk.',
    '.kppksskrrryyyrrrksskppk.',
    '..kkksskrrywwwyrrksskkk..',
    '...kkpsskrryyyrrksspkk...',
    '...kpkpsskrrrrrksspkpk...',
    '...kskkppskkkkksppkksk...',
    '..kpk..kkpppppppkk..kpk..',
    '..kk.....kkkkkkk.....kk..',
    '........c...c...c........',
];
const shell = {k: 0x170c29, w: 0xffe6cd, p: 0xff4a65, s: 0x782951, r: 0xe22322,
    y: 0xffc837, c: 0x53ffff};

const scout = {...shell, p: 0x3cdeee, s: 0x394496, r: 0xce2876};

function blaster(p, x, y, flash) {
    const dark = 0x110e21;
    const metal = 0x394765;
    const light = 0x98b5c5;
    const orange = 0xff712d;
    if (flash) {
        p.glint(x, y, 17, orange);
        p.glint(x, y, 10, 0xffee62);
    }
    // Rail, front sight, barrel shroud and the inset rear display.
    p.polygon(dark, [x - 11, y + 6, x - 5, y, x + 7, y, x + 89, y + 62,
        x + 104, p.h, x - 8, p.h, x - 18, y + 41]);
    p.rect(x - 5, y - 6, 8, 8, dark);
    p.rect(x - 3, y - 4, 4, 5, 0x67ffeb);
    p.polygon(light, [x - 8, y + 6, x + 6, y + 2, x + 52, y + 37, x + 6, y + 38]);
    p.polygon(metal, [x - 10, y + 8, x + 5, y + 6, x + 32, y + 41, x, y + 42]);
    for (let i = 0; i < 5; i++)
        p.rect(x - 8 + i * 3, y + 8 + i * 4, 14 + i * 3, 2, dark);
    p.polygon(orange, [x - 16, y + 43, x - 10, y + 22, x + 32, y + 21,
        x + 71, y + 51, x + 85, p.h, x + 1, p.h]);
    p.polygon(0x943552, [x - 16, y + 43, x - 10, y + 22, x + 6, y + 40, x + 9, p.h, x, p.h]);
    p.polygon(metal, [x + 5, y + 37, x + 40, y + 35, x + 75, p.h, x + 11, p.h]);
    for (let i = 0; i < 4; i++) {
        const dx = x + 46 + i * 5;
        const dy = y + 37 + i * 4;
        p.polygon(dark, [dx, dy, dx + 3, dy + 2, dx + 8, dy + 13, dx + 5, dy + 11]);
    }
    p.rect(x + 3, y + 28, 38, 29, dark);
    p.rect(x + 5, y + 30, 34, 24, 0x25566b);
    p.rect(x + 6, y + 31, 32, 22, 0x12263a);
    p.sprite(x + 10, y + 35, logo, {A: 0xb5ffff, 5: 0xff914a});
    for (let i = 0; i < 6; i++)
        p.rect(x + 7 + 5 * i, y + 59, 4, 4, flash ? orange : 0x65efef);
}

export const arena = game((p, t) => {
    const mid = round(p.w / 2);
    const x = mid + round(21 * sin(t * TAU / 6));
    const y = round(p.h * 0.48 + 2 * sin(7 * t));
    sunset(p, x, y, t);
    p.sky(y, p.h - y, [[0, 0x914672], [0.25, 0x452354], [1, 0x16172e]]);
    for (const side of [-1, 1]) {
        for (const n of [0.21, 0.83, 1.28, 1.37, 1.43]) {
            const edge = x + (p.h - y) * side * n;
            p.polygon(n === 1.37 ? 0x29b9cf : 0x150f2a, [x, y, edge, p.h, edge + side * 4, p.h]);
        }
    }
    gantry(p, x, y, 1 - t * 1.2 % 1 + 0.001);
    const f = t % 2 / 2;
    const wave = floor(t / 2);
    const aim = y - round(4 * sin(t * 3));
    const barrel = mid + 20 + round(3 * cos(t * 4));
    const muzzle = p.h - 74 + round(2 * sin(t * 7));
    if (f < 0.78) {
        const size = 0.6 + f * 3.1;
        const dx = (1 - f / 0.78) * 54 * sin(f * 8 + 1) * (wave % 2 ? -1 : 1);
        p.sprite(mid + dx - 12 * size, aim + 14 * sin(f * 8) - 7 * size,
            drone, wave % 2 ? scout : shell, size);
    } else {
        for (let i = 0; i < 18; i++) {
            const d = (f - 0.78) * (120 + 130 * noise(i));
            p.glint(mid + d * cos(i * 2.4), aim + d * sin(i * 2.4), (1 - f) * 24,
                i % 2 ? 0xffd849 : 0xff513f);
        }
    }
    for (const dir of [-1, 1]) {
        p.rect(mid + dir * 6, aim, dir * 5, 1, 0xbdfffa);
        p.rect(mid, aim + dir * 6, 1, dir * 5, 0xbdfffa);
    }
    const fire = f >= 0.76 && f < 0.83;
    if (fire)
        p.polygon(0xfff6ab, [mid, aim, barrel + 4, muzzle, barrel - 5, muzzle]);
    blaster(p, barrel, muzzle + (fire ? 6 : 0), fire);
}, 210);
