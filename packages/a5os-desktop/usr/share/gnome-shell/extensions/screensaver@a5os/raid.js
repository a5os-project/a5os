import {beam, burst, caption, clamp, ease, game, logo, noise, TAU} from './pixels.js';

const {sin, cos, floor, round, max, sqrt} = Math;

function clouds(p, t, y) {
    p.sky(0, p.h, [[0, 0x2969c5], [0.36, 0x4ed2ee], [0.68, 0xfff5c2], [1, 0xa2e9ed]]);
    for (let i = 0; i < p.w / 71 + 3; i++) {
        const x = i * 71 - (t * 6 % 71) - 48;
        const id = i + floor(t * 6 / 71);
        const base = round(y * (0.25 + 0.41 * noise(id)));
        for (let j = 0; j < 5; j++) {
            const cx = x + j * 13;
            const r = round(6 + noise(id * 7 + j) * 21);
            for (let k = -r; k < 4; k += 2) {
                const d = round(sqrt(r * r - k * k));
                p.rect(cx - d, base + k, 2 * d, 2, k < -r * 0.45 ? 0xfffee6 : 0xe7faf2);
            }
        }
        p.rect(x - 24, base + 2, 94, 3, 0xd2f6f7);
        p.rect(x + 9, base + 8, 41, 1, 0xf0ffff);
    }
    for (let layer = 0; layer < 2; layer++) {
        const shade = layer ? 0x429caf : 0x83cdd6;
        const light = layer ? 0x6ecbbd : 0xaae4de;
        for (let i = -1; i < p.w / 47 + 1; i++) {
            const id = i + layer * 50;
            const x = i * 47 - 12 * layer;
            const top = round(y * (0.44 + 0.36 * layer + noise(id) * 0.59));
            for (let j = 0; j < 6; j++) {
                const dx = x + j * 8;
                const dy = top + noise(id * 31 + j) * 26;
                p.rect(dx, dy, 9, p.h, shade);
                p.rect(dx, dy, 3, p.h, light);
                p.rect(dx - 1, dy - 4, 11, 6, light);
            }
            if (id % 2 === 0) {
                p.rect(x + 28, top + 23, 7, p.h, 0x83e7e2);
                for (let j = 0; j < 7; j++)
                    p.rect(x + 29 + j % 4, top + 23 + (j * 33 + t * 57) % p.h, 2, 11, 0xd3ffef);
            }
        }
    }
}

function flag(p, x, y, t) {
    p.rect(x - 1, y - 78, 4, 79, 0x45264b);
    p.rect(x, y - 78, 1, 78, 0xffb65d);
    p.rect(x - 2, y - 81, 6, 6, 0x78324b);
    p.rect(x - 2, y - 81, 5, 4, 0xffe06a);
    for (let i = 0; i < 40; i++) {
        const top = y - 73 + round(i * 0.068 * sin(5 * t - i / 6));
        p.rect(x - i, top, 1, 26, 0x212449);
        p.rect(x - i, top + 1, 1, 23, i % 23 < 10 ? 0x383468 : 0x2d305f);
        p.rect(x - i, top + 23, 1, 2, 0xff6945);
        if (i >= 8 && i < 32) {
            for (let j = 0; j < logo.length; j++) {
                const ink = logo[j][31 - i];
                if (ink !== '.')
                    p.rect(x - i, top + 5 + j, 1, 1, ink === 'A' ? 0xfffbda : 0xff9545);
            }
        }
    }
}

function island(p, x, y, id) {
    const shadow = 0x342443;
    for (let i = 0; i < 12; i++) {
        const dx = x - 48 + i * 8;
        const n = id * 17 + i;
        const rock = round(18 + sin(i / 11 * Math.PI) * 23 + noise(n) * 13);
        p.rect(dx, y, 8, rock, shadow);
        p.rect(dx + 1, y + 6, 7, rock - 12, 0x65415a);
        p.rect(dx + 1, y + 12, 4, rock - 20, 0xa66154);
        const tuft = noise(n + 51) * 6;
        p.rect(dx - 1, y + 1, 10, 10 + tuft, 0x146565);
        p.rect(dx - 1, y, 10, 7 + tuft, 0x38b957);
        p.rect(dx, y, 8, 4, 0xb5e449);
        p.rect(dx + 3, y + 5, 3, 2, 0x81d63e);
        if (i % 3 === 0) {
            p.rect(dx, y + 7, 2, rock, 0x177660);
            for (let j = 9; j < rock; j += 6)
                p.rect(dx + (j % 4 === 1 ? -2 : 1), y + j, 4, 4, 0x40b556);
        }
        if (noise(n) > 0.65) {
            p.rect(dx, y - 6, 2, 6, 0x17865e);
            p.rect(dx - 2, y - 8, 6, 4, 0xff527b);
            p.rect(dx, y - 7, 2, 2, 0xffed91);
        }
    }
    p.rect(x - 48, y, 96, 2, 0xebf87e);
}

const dragon = [
    '......................ww...........',
    '.....................wwk.......wy..',
    '....................wyk......wwyk..',
    '............kkk....wyyk....wwyyk...',
    '............kookkkkyyk...wwyyyk....',
    '...........koooorrrrkkkkyyyook.....',
    '..........kooooooorrrrrrrrrrrkkk...',
    '.......kkkoooorrrroooooorrkkkrrk...',
    '.......krroorkkkkkorrrroooooork....',
    '.......koorrrkwwkkkrroorrrrkkk.....',
    '...kkkkkoorrrryywkkrroorrkkrrrrk...',
    '..koooooorrrrrrrrkkroorrrrrrrkk....',
    '.kokoorrrrroooorrrroorrrrkkk.......',
    '.krrrrrkkkkkkkkrroorrrrrrrrk.......',
    '..kkkkkwkwwkbkkroorrroorrrrrkk.....',
    '....w..w..kbbkroorrrooooorrorrk....',
    '.........wkbkroooryyyyrrrroorrk....',
    '...kkkkkkkkkrrrryyyyyyrrroorrork...',
    '..krrrrrrrrrkkkyywwyyrrroorrrork...',
    '...kkkkkkkkkyyyyyyyyyrrroorrrork...',
    '...........kywwwwyyykrrroorrorrk...',
    '..........kyyyyyyyykrrorrroorrrk...',
    '.........kywwwwwyykrrorrrroorrk....',
    '.........kyyyyyyykrrorkkrrorrrk....',
    '........kkywwwwykrrrkbyykrorrrrk...',
    '.......krkkyyyyykrrrkyykkrrrorrrk..',
    '......krrrkywwykwkwkkkrrrkkkrrork..',
    '......kwkwkkyyywkwkrrrkkk..krorrk..',
    '......w.w...kkkkkkkkkk....krrork...',
    '.........................krrork....',
    '..................kkkkkkkrrorrk....',
    '...............kkkrooooooorrkk.....',
    '............kkkrrrrrrrrrrrkk.......',
    '..........kkrrrrrkkkkkkkkk.........',
    '........kkrrkkkkk..................',
    '......kkkkkk.......................',
];
const scales = {k: 0x401638, b: 0x861d41, o: 0xff7947, r: 0xd4284b, y: 0xffb948, w: 0xffffce};

function wyrm(p, x, y, t, skin) {
    for (const dir of [-1, 1]) {
        const base = x + 47;
        const lift = sin(t * 5 + dir * 0.3) * 19;
        const tip = y - 16 + lift;
        const span = dir > 0 ? 1 : -0.75;
        const edge = n => base + n * span;
        const membrane = dir > 0 ? skin.r : 0x641d48;
        p.polygon(0x401638, [base, y + 31, edge(23), tip, edge(22), tip - 7,
            edge(54), tip + 6, edge(65), tip + 20, edge(51), tip + 15,
            edge(55), tip + 36, edge(45), tip + 29, edge(42), tip + 47, edge(23), tip + 36, base, y + 49]);
        p.polygon(membrane, [base, y + 35, edge(25), tip, edge(52), tip + 9,
            edge(46), tip + 12, edge(52), tip + 30, edge(42), tip + 25,
            edge(40), tip + 42, edge(22), tip + 32, base, y + 45]);
        p.polygon(skin.o, [base, y + 32, edge(24), tip - 3, edge(54), tip + 8,
            edge(26), tip + 4, edge(41), tip + 39, edge(23), tip + 8, base, y + 41]);
        p.rect(edge(24), tip - 6, 3, 5, 0xffdf71);
    }
    p.sprite(x, y, dragon, skin, 2);
}

const heroes = [
    [
        '.....kkk........', '....kpppkk......', '...kpppppkk.....', '..kpkkppppk.....',
        '.kk..kpwpppk....', '.....kpppppk....', '..kkkkkyyyykkkk.', '.kpppppppppppppk',
        '..kkkkkkkkkkkkk.', '....kppkbbwbwk..', '....kppkbbwbwk..', '....kppkbbbbbk..',
        '....kpppyyyyk...', '...kpppwwwpppk..', '...kpppwwwpppk..', '..kppppwwwppppk.',
        '..kpppppppppppk.', '.kyyyyyyyyyyyyyk', '..kkkkkkkkkkkkk.',
    ], [
        '.......kkk......', '......kwwwk.....', '.....kwwwwwk....', '....kwwwwwwwk...',
        '...kwwwwywwwwk..', '..kwwwyyyyywwwk.', '..kwwwwwywwwwsk.', '..kwwwkkkkkkksk.',
        '..kwwkbbbwbbwsk.', '..kwwkbbbwbbwsk.', '..kwwkbbbbbbksk.', '...kwwkkkkkkwk..',
        '...kwwwgygwwwk..', '..kwwgwwgwwgwwk.', '..kwwgwwgwwgwwk.', '.kwwgwwwgwwwgwwk',
        '.kgggggggggggggk', '..kkkkkkkkkkkkk.',
    ], [
        '.kkkkkkk........', 'krrrrrrrkk......', 'krkkkrrrkkk.....', 'kk..kkkkssskk...',
        '...ksswwwwwwwk..', '..ksswwwwwwwwsk.', '..kswwsssssssssk', '..kswskkkkkkkkkk',
        '..kswskbbwbwbbk.', '..kssskbbbbbbbk.', '...ksswwswswsk..', '...ksssssssssk..',
        '..krrrrrrrrrrrk.', '.krrksssyyssskk.', '.krkwwwwsswwwsk.', 'krksssssyyssssk.',
        'kk.kssskkksssk..', '...kkkk...kkkk..',
    ],
];
const party = {k: 0x241733, p: 0x7d45c3, w: 0xfffce5, b: 0x3c284b, y: 0xffbd30,
    s: 0x80a1c6, g: 0x149981, r: 0xd62d45};

function bar(p, x, y, width, value, color) {
    p.rect(x, y, width, 5, 0x281735);
    p.rect(x + 1, y + 1, (width - 2) * value, 3, color);
}

function spell(p, x, y, r, angle, color) {
    p.glint(x, y, r, color);
    if (r > 2) {
        for (const dir of [-1, 1]) {
            const a = angle + dir;
            spell(p, x + r * cos(a), y + r * sin(a), r / 2, a, color);
        }
    }
}

// End times are impact times. Poses, effects, and health all use the same
// clock, including when a frame is skipped or the second monitor starts late.
const sequence = [
    [0.95, 'bolt', 84], [1.32, ['fire', 'rain', 'fire'], 41], [2.05, 'slash', 126],
    [2.8, 'heal', 41], [3.3, 'bolt', 73], [3.58, 'bolt', 72], [3.86, 'bolt', 87],
    [4.85, ['rain', 'fire', 'fire'], 53], [5.65, 'slash', 155], [6.13, 'heal', 53],
    [7.28, 'storm', 240], [8.05, ['fire', 'fire', 'rain'], 34], [8.43, 'fire', 31],
    [8.95, 'bolt', 82], [9.47, 'heal', 65], [10.22, ['rain', 'rain', 'fire'], 49],
    [10.96, 'slash', 138], [11.4, 'bolt', 95], [12.26, 'storm', 328],
];
const bossHP = sequence.reduce((hp, [, kind, n]) => hp + (hitsBoss(kind) ? n : 0), 0);
const finish = sequence.at(-1)[0];
const elements = [
    {skin: scales, fire: 0xff5124, core: 0xffd839},
    {skin: {...scales, r: 0x246acd, o: 0x50cfea, y: 0x9defff}, fire: 0x2380ff, core: 0x9bffff},
    {skin: {...scales, r: 0x6734b8, o: 0xd683ff, y: 0x8befb2}, fire: 0x9331dd, core: 0xc1ff62},
];

// Only the dragon's attacks vary by element. Each rain forces the casters to dodge.
const patterns = elements.map((_, i) => sequence.map(([at, kind, n]) =>
    [at, Array.isArray(kind) ? kind[i] : kind, n]));

function hitsBoss(kind) {
    return kind === 'slash' || kind === 'bolt' || kind === 'storm';
}

function loot(p, x, y, age) {
    burst(p, x, y - 64, age, 0xffab2e, 54);
    const top = y - 16 - 60 * (1 - clamp(age / 0.48) ** 2);
    p.rect(x - 13, top, 26, 16, 0x361b39);
    p.rect(x - 11, top + 2, 22, 12, 0xb95125);
    for (const dir of [-1, 1])
        p.rect(x + dir * 8 - 1, top + 1, 3, 14, 0xffbf36);
    p.rect(x - 12, top + 5, 24, 2, 0xffcd39);
    p.rect(x - 3, top + 4, 6, 6, 0xffee8c);
    if (age < 0.55)
        return;
    caption(p, x, y - 78, '+500 XP', 0xffe26b, 2);
    for (let i = 0; i < 13; i++) {
        const f = (age - 0.55 - i * 0.054) / 1.15;
        if (f < 0 || f > 1)
            continue;
        const dx = x - (10 + 91 * noise(i)) * f;
        const dy = y - 13 - (28 + 26 * noise(i + 21)) * 4 * f * (1 - f);
        p.rect(dx - 3, dy - 4, 7, 9, 0xbb561d);
        p.rect(dx - 2, dy - 3, 5, 7, 0xffce23);
        p.glint(dx, dy, 2 * cos(f * TAU * 3), 0xfffd9c);
    }
}

export const raid = game((p, time) => {
    const mid = round(p.w / 2);
    const y = round(p.h * 0.56 + 44);
    const base = mid - 112;
    const t = (time + 0.56) % 15;
    const roundIndex = floor((time + 0.56) / 15) % elements.length;
    const element = elements[roundIndex];
    const attacks = patterns[roundIndex];
    clouds(p, time, y);
    island(p, base + 10, y, 0);
    island(p, base + 106, y, 1);
    flag(p, base + 5, y, time);

    let hp = bossHP;
    let tank = 100;
    let leap = 0;
    let dodge = 0;
    let recoil = 0;
    for (const [at, kind, damage] of attacks) {
        const age = t - at;
        if (age >= 0) {
            if (hitsBoss(kind)) {
                hp -= damage;
                recoil += 7 * clamp(1 - age * 5);
            } else {
                tank += kind === 'heal' ? damage : -damage;
            }
        }
        if (kind === 'slash')
            leap += ease(1 - Math.abs(age) / 0.61);
        if (kind === 'rain')
            dodge += ease(1 - Math.abs(age) / 0.64);
    }

    const x = mid + 14 + round(11 * sin(t * 2) + recoil + mid * (1 - ease(t / 0.51)));
    const top = y - 99 + round(9 * cos(t * 3 + roundIndex) + leap * 15);
    if (hp > 0) {
        wyrm(p, x, top, time, element.skin);
        bar(p, x + 5, top - 48, 62, hp / bossHP, 0xff4155);
    } else {
        loot(p, mid + 14, y, t - finish);
    }
    const knight = base + 95 + (x - base - 98) * leap;
    const feet = y - (y - top - 46) * leap;
    const mage = base + 20 - 18 * dodge;
    const priest = base + 56 - 19 * dodge;
    for (const [i, cx] of [mage, priest, knight].entries()) {
        const bottom = (i === 2 ? feet : y) - (hp ? 0 : 7 * max(0, sin(t * 12)));
        const head = bottom - heroes[i].length;
        p.sprite(cx - 8, head, heroes[i], party);
        bar(p, cx - 9, head - 8, 18, i === 2 ? tank / 100 : 1, 0x64ed73);
        if (i === 2) {
            const angle = -0.85 + 1.25 * leap;
            const tx = cx + 7 + 22 * cos(angle);
            const ty = bottom - 8 + 22 * sin(angle);
            beam(p, cx + 7, bottom - 8, tx, ty, 6, 0x29233e);
            beam(p, cx + 7, bottom - 8, tx, ty, 3, 0xfaffe9);
            p.rect(cx + 4, bottom - 10, 7, 4, 0xffb332);
            if (leap > 0.6)
                p.polygon(0xfffcab, [cx + 9, bottom - 23, tx + 8, ty - 13, tx, ty, cx, bottom + 7]);
        } else {
            p.rect(cx + 8, bottom - 17, 2, 17, 0x542a44);
            p.glint(cx + 9, bottom - 18, 3, i ? 0x37ed90 : 0xa542ff);
        }
    }

    for (const [at, kind, damage] of attacks) {
        const age = t - at;
        if (age < -1 || age > 0.76)
            continue;
        const heal = kind === 'heal';
        const boss = hitsBoss(kind);
        const color = heal ? 0x30ef95 : boss ? 0xffdc49 : element.fire;
        const tx = boss ? x + 16 : knight;
        const ty = boss ? top + 30 : feet - 12;
        if (age >= 0) {
            if (kind === 'rain') {
                for (const dx of [20, 56, 95])
                    burst(p, base + dx, y, age, color, 18);
            } else {
                burst(p, tx, ty, age, color, kind === 'storm' ? 39 : 17);
            }
            const label = (heal ? '+' : boss ? '' : '-') + damage;
            caption(p, tx - (boss ? 16 : 0), ty - 22 - age * 27, label,
                heal ? 0x80ff92 : boss ? 0xffe97a : 0xff8664, damage > 100 ? 2 : 1);
        } else if (kind === 'storm') {
            const charge = 1 + age;
            spell(p, mage + 9, y - 20, 3 + charge * 6, t * 9, 0xac58ff);
            if (age > -0.32) {
                for (let i = 0; i < 8; i++) {
                    const zig = j => tx + (j === 8 ? 0 : noise(j + floor(time * 16)) * 32 - 16);
                    for (const w of [7, 3])
                        beam(p, zig(i), ty * i / 8, zig(i + 1), ty * (i + 1) / 8, w,
                            w === 7 ? 0x8634ff : 0xffffff);
                }
            }
        } else if (kind === 'rain') {
            for (const dx of [20, 56, 95]) {
                const px = base + dx;
                p.rect(px - 10, y - 2, 20, 3, element.fire);
                const py = y - 9 - (y + 10) * clamp(-age * 1.8);
                p.rect(px - 4, py - 22, 8, 24, element.fire);
                p.glint(px, py, 7, element.core);
            }
        } else if (kind !== 'slash') {
            const fire = kind === 'fire';
            const sx = fire ? x + 6 : (heal ? priest : mage) + 9;
            const sy = fire ? top + 32 : y - 18;
            for (let i = 4; i >= 0; i--) {
                const f = clamp(1 + age * 1.32 - i * 0.036);
                const px = sx + (tx - sx) * f;
                const py = sy + (ty - sy) * f - (fire ? 0 : heal ? 20 : 43) * sin(f * Math.PI);
                if (fire) {
                    p.rect(px - 5 + i, py - 5 + i, 11 - 2 * i, 11 - 2 * i, color);
                    if (i === 0)
                        p.glint(px, py, 4, element.core);
                } else {
                    spell(p, px, py, i ? 2 : 6, time * 6, heal ? color : 0x9742ff);
                }
            }
        }
    }
}, 296);
