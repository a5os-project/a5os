import {beam, burst, caption, clamp, ease, game, logo, noise, TAU} from './pixels.js';

const {sin, cos, abs, round, floor, sqrt, min} = Math;

function sunset(p, x, y, t, night) {
    // The carrier arrives after dusk, then the sky clears for the next run.
    function tint(a, b) {
        const channel = shift => round((a >> shift & 255) * (1 - night) + (b >> shift & 255) * night);
        return (channel(16) << 16) | (channel(8) << 8) | channel(0);
    }
    p.sky(0, y, [[0, tint(0x120e40, 0x06091e)], [0.35, tint(0x532398, 0x192059)],
        [0.64, tint(0xde418c, 0x28417e)], [0.88, tint(0xff8362, 0x1689b6)], [1, tint(0xffde81, 0x6ee9e6)]]);
    for (let i = 0; i < p.w / 3; i++)
        p.glint(noise(i) * p.w, noise(i + 75) * y * 0.55, sin(t * 2 + i) ** 14, 0xffacda);
    const r = min(35, y * 0.37);
    for (let i = -floor(r); i <= r; i++) {
        const d = round(sqrt(r * r - i * i));
        if (i > -8 && (i + 8) % 7 <= (i + 8) / 12)
            continue;
        const color = i < -20 ? 0xfffaac : i < -6 ? 0xffdf82 :
            i < 10 ? 0xffae68 : i < 22 ? 0xff8468 : 0xff536c;
        p.rect(x - d, y - 42 + i, 2 * d, 1, tint(color, i < 0 ? 0xafffff : 0x52ddef));
    }
    const clouds = tint(0xff8189, 0x5298d4);
    for (let i = 0; i < 22; i++) {
        const dx = (noise(i) * p.w + t * 1.7) % (p.w + 45) - 45;
        const dy = y - 46 + noise(i + 24) * 32;
        p.rect(dx, dy, 10 + noise(i + 6) * 36, 1, clouds);
        p.rect(dx + 6, dy - 1, 8, 1, clouds);
    }

    // Two layers of high-rises, leaving a gap for the last sunlight.
    for (let layer = 0; layer < 2; layer++) {
        const color = layer ? 0x24144b : tint(0x733779, 0x443480);
        for (let i = -1; i < p.w / 9; i++) {
            const left = 9 * i + layer * 4 + round((x - p.w / 2) * (0.32 + layer * 0.1));
            const n = i + layer * 129;
            const height = round(3 + min(1, abs(9 * i - p.w / 2) / 110) * (12 + noise(n) * 44));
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

function blaster(p, x, y, flash, ammo) {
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
        p.rect(x + 7 + 5 * i, y + 59, 4, 4, i < ammo ? 0x65efef : dark);
}

const interceptor = [
    'w...................w', 'sk.................ks', 'spk.......w.......kps',
    'kspkk....kpk....kkpsk', '.ksppk..kwwwk..kppsk.', '..kwppkkpppppkkppwk..',
    '...kwpskkrrrkkspwk...', '....kkpskryrkspkk....', '.....ckppwwwppkc.....',
    '......ckkpppkkc......', '.........kwk.........', '..........c..........',
];
const carrier = [
    '..........kkkkkkkkk..........', '........kkppwwwwwppkk........',
    '...kk..kpppssssssspppk..kk...', '..kwwkkpsskkkkkkkkksspkkwwk..',
    '.kppppkskkppwwwwwppkkskppppk.', 'kwpsspkksppsssssssppskkpsspwk',
    'kpskkspkskkkrrrrrkkkskpskkspk', 'kpkrrkpskrrryyyyyrrrkspkrrkpk',
    'kpkrrkpskryywwwwwyyrkspkrrkpk', 'kpskkspkskkkrrrrrkkkskpskkspk',
    'kwppppkksppsssssssppskkppppwk', '.kkkkkkskkppwwwwwppkkskkkkkk.',
    '..ccc..kpskkkkkkkkkspk..ccc..', '...c....kkpppssspppkk....c...',
    '..........kkkwwwkkk..........', '............krrrk............',
];
const heavy = {...shell, p: 0xffaa34, s: 0x653a69, r: 0xe62958};
const gunship = {...shell, p: 0x8950d6, s: 0x403558, r: 0xee186c};

// Each group takes a full six-cell magazine. Multiple hit times on one
// target give the armored ships a burst of damage before they break up.
const waves = [
    [[-1, drone, [1.1]], [1, interceptor, [1.85]], [0, drone, [2.67]],
        [-1, interceptor, [3.38]], [1, drone, [4.23]], [0, interceptor, [5.15]]],
    [[1, interceptor, [1.16]], [-1, drone, [1.94, 2.35]],
        [1, drone, [3.66, 4.07]], [0, interceptor, [5.04]]],
    [[-1, interceptor, [1.23]], [1, interceptor, [2.02]], [0, carrier, [3.05, 3.76, 4.31, 5.22]]],
];

function points(sprite) {
    return sprite === carrier ? 1000 : 100;
}

const waveScores = [0];
for (const group of waves)
    waveScores.push(waveScores.at(-1) + group.reduce((sum, [, sprite]) => sum + points(sprite), 0));

function position([lane, sprite, hits], time, dir) {
    const boss = sprite === carrier;
    const age = time - hits.at(-1);
    const f = clamp(1 + age / (boss ? 5 : 2.5));
    const dx = lane * (28 + 29 * f) + 22 * sin(age * 3 + lane);
    const dy = -14 + 23 * sin(age * 4 + lane * 2);
    return {
        x: dir * f * (boss ? 29 * sin(age * 2.3) : dx),
        y: f * (boss ? -18 + 10 * cos(age * 5) : dy),
        size: f * (boss ? 3.25 : sprite === drone ? 2.12 : 1.65),
    };
}

function squad(p, x, y, t, group, dir) {
    // Draw distant ships before the ones already in range.
    for (let i = group.length - 1; i >= 0; i--) {
        const enemy = group[i];
        const [, sprite, hits] = enemy;
        const age = t - hits.at(-1);
        const pos = position(enemy, min(t, hits.at(-1)), dir);
        if (pos.size < 0.1 || age > 0.67)
            continue;
        const dx = x + pos.x;
        const dy = y + pos.y;
        const boss = sprite === carrier;
        if (age >= 0) {
            burst(p, dx, dy, age, boss ? 0xf355bd : 0xff6539, boss ? 58 : 29);
            caption(p, dx, dy - 14 - 38 * age, '+' + points(sprite), 0xffef89, boss ? 2 : 1);
            continue;
        }
        const ink = boss ? gunship : hits.length > 1 ? heavy : sprite === drone ? shell : scout;
        const w = sprite[0].length * pos.size;
        const h = sprite.length * pos.size;
        p.sprite(dx - w / 2, dy - h / 2, sprite, ink, pos.size);
        if (hits.length > 1) {
            const remaining = hits.filter(at => t < at).length;
            p.rect(dx - 17, dy - h / 2 - 7, 34, 5, 0x180f32);
            p.rect(dx - 16, dy - h / 2 - 6, 32 * remaining / hits.length, 3, 0xff5476);
            for (const at of hits)
                burst(p, dx, dy, t - at, 0x75edff, 14);
        }
        // Incoming plasma passes on the side the player strafes away from.
        const travel = (t - hits[0] + 1.05) / 0.85;
        if (travel > 0 && travel < 1) {
            for (const side of boss ? [-1, 0, 1] : [i % 2 ? 1 : -1]) {
                const f = travel ** 2;
                const px = dx + side * f * p.w * 0.68;
                const py = dy + f * (p.h - dy + 20) * (side ? 0.54 : 1);
                const r = 2 + 8 * f;
                p.rect(px - r, py - r, r * 2, r * 2, 0xff2460);
                p.glint(px, py, r * 1.6, 0xffc33e);
            }
        }
    }
}

export const arena = game((p, time) => {
    const mid = round(p.w / 2);
    const wave = floor((time + 0.68) / 6.6);
    const t = (time + 0.68) % 6.6;
    const group = waves[wave % waves.length];
    const dir = wave % 2 ? -1 : 1;
    let ammo = 6;
    let shot = -1;
    let aimX = 0;
    let aimY = 0;
    for (const enemy of group) {
        const hits = enemy[2];
        const end = hits.at(-1);
        const lock = ease((t - hits[0] + 0.57) / 0.47) * ease((end + 0.37 - t) / 0.26);
        const pos = position(enemy, min(end, t), dir);
        aimX += pos.x * lock;
        aimY += pos.y * lock;
        for (const at of hits) {
            if (t >= at) {
                ammo--;
                shot = at;
            }
        }
    }
    const age = t - shot;
    const fire = age < 0.105;
    const recoil = clamp(1 - age * 5);
    const reload = ease((t - 5.34) / 0.45) * ease((6.45 - t) / 0.57);
    const x = mid - round(aimX * 0.32);
    const y = round(p.h * 0.47 - aimY * 0.25 + 2 * recoil);
    const reticle = x + round(aimX);
    const aim = y + round(aimY);
    const cycle = (time + 0.68) % 19.8;
    const night = ease((cycle - 8) / 5) * ease((19.8 - cycle) / 2);
    sunset(p, x, y, time, night);
    p.sky(y, p.h - y, [[0, 0x914672], [0.25, 0x452354], [1, 0x16172e]]);
    for (const side of [-1, 1]) {
        for (const n of [0.21, 0.83, 1.28, 1.37, 1.43]) {
            const edge = x + (p.h - y) * side * n;
            p.polygon(n === 1.37 ? 0x29b9cf : 0x150f2a, [x, y, edge, p.h, edge + side * 4, p.h]);
        }
    }
    gantry(p, x, y, 1 - time * 1.2 % 1 + 0.001);
    squad(p, x, y, t, group, dir);
    squad(p, x, y, t - 6.6, waves[(wave + 1) % waves.length], -dir);
    const barrel = mid + 19 + round(3 * cos(time * 6) + aimX * 0.27 + 14 * reload);
    const muzzle = p.h - 75 + round(2 * sin(time * 9) + 7 * recoil + 12 * reload);
    if (fire)
        beam(p, reticle, aim, barrel, muzzle, 4, 0xfffbab);
    blaster(p, barrel, muzzle, fire, t > 5.91 ? 6 : ammo);
    for (const side of [-1, 1]) {
        const r = 5 + 6 * recoil;
        p.rect(reticle + side * (r - 1), aim - 1, side * 8, 4, 0x12162a);
        p.rect(reticle - 1, aim + side * (r - 1), 4, side * 8, 0x12162a);
        p.rect(reticle + side * r, aim, side * 6, 2, 0xcaffff);
        p.rect(reticle, aim + side * r, 2, side * 6, 0xcaffff);
        if (age < 0.19) {
            for (const sign of [-1, 1])
                beam(p, reticle + side * 4, aim + sign * 4, reticle + side * 9, aim + sign * 9, 2, 0xffe784);
        }
    }
    // Each downed scout earns 100, a carrier earns 1000.
    let score = floor(wave / waves.length) * waveScores.at(-1) + waveScores[wave % waves.length];
    for (const [, sprite, hits] of group) {
        if (t >= hits.at(-1))
            score += points(sprite);
    }
    caption(p, 40, p.h - 23, String(score % 1000000).padStart(6, '0'), 0xffef89, 2);
    if (reload > 0.15)
        caption(p, mid, aim + 23, 'RELOAD', 0x79ffff, 2);
    if (t < 1.08)
        caption(p, mid, 12, 'WAVE ' + (wave + 1), 0xffeeaf, 2);
}, 240);
