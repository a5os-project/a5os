import {game, logo, noise, TAU} from './pixels.js';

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

function wyrm(p, x, y, t) {
    for (const dir of [-1, 1]) {
        const base = x + 47;
        const lift = sin(t * 5 + dir * 0.3) * 19;
        const tip = y - 16 + lift;
        const span = dir > 0 ? 1 : -0.75;
        const edge = n => base + n * span;
        const membrane = dir > 0 ? 0x9c2050 : 0x641d48;
        p.polygon(0x401638, [base, y + 31, edge(23), tip, edge(22), tip - 7,
            edge(54), tip + 6, edge(65), tip + 20, edge(51), tip + 15,
            edge(55), tip + 36, edge(45), tip + 29, edge(42), tip + 47, edge(23), tip + 36, base, y + 49]);
        p.polygon(membrane, [base, y + 35, edge(25), tip, edge(52), tip + 9,
            edge(46), tip + 12, edge(52), tip + 30, edge(42), tip + 25,
            edge(40), tip + 42, edge(22), tip + 32, base, y + 45]);
        p.polygon(0xf34546, [base, y + 32, edge(24), tip - 3, edge(54), tip + 8,
            edge(26), tip + 4, edge(41), tip + 39, edge(23), tip + 8, base, y + 41]);
        p.rect(edge(24), tip - 6, 3, 5, 0xffdf71);
    }
    p.sprite(x, y, dragon, scales, 2);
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

export const raid = game((p, t) => {
    const mid = round(p.w / 2);
    const y = round(p.h * 0.56 + 44);
    const base = mid - 112;
    const beat = t * TAU / 4;
    clouds(p, t, y);
    island(p, base + 10, y, 0);
    island(p, base + 106, y, 1);
    flag(p, base + 5, y, t);

    const x = mid + 23 + round(10 * sin(beat));
    const top = y - 102 + round(8 * cos(beat * 2));
    const impact = (t + 0.6) % 2;
    wyrm(p, x, top, t);
    if (impact < 0.45) {
        const radius = 6 + impact * 45;
        for (let i = 0; i < 7; i++) {
            const a = i * TAU / 7;
            p.glint(x + 14 + radius * cos(a), top + 22 + radius * sin(a), 4 - 9 * impact, 0xffc833);
        }
    }
    const wingtip = top - 44 + round(8 * sin(t * 5));
    bar(p, x + 5, wingtip, 62, 1 - floor((t + 0.6) % 12 / 2) / 6, 0xff4155);
    for (let i = 0; i < 3; i++) {
        const left = base + 8 + 37 * i + round(5 * sin(beat + i));
        const feet = y - round(max(0, sin(beat * 2 + i)) ** 6 * 11);
        const head = feet - heroes[i].length;
        p.sprite(left, head, heroes[i], party);
        const health = i === 2 ? 0.5 + 0.46 * (t % 2 / 2) : 0.84 + 0.1 * cos(beat * 2 + i);
        bar(p, left - 1, head - 8, 18, health, 0x64ed73);
        if (i === 2) {
            p.polygon(0x29233e, [left + 12, feet - 7, left + 27, feet - 23,
                left + 27, feet - 16, left + 17, feet - 5]);
            p.polygon(0xfaffe9, [left + 15, feet - 8, left + 26, feet - 21,
                left + 26, feet - 17, left + 17, feet - 7]);
            p.rect(left + 12, feet - 9, 7, 3, 0xffb332);
        } else {
            p.rect(left + 16, feet - 17, 2, 17, 0x542a44);
            p.glint(left + 17, feet - 18, 3, i ? 0x37ed90 : 0xa542ff);
        }
    }

    // Incoming fire, a heal from the cleric, and a volley from the mage.
    const phase = t % 2 / 2;
    const hit = base + 96;
    for (let i = 4; i >= 0; i--) {
        const f = max(0, phase - i / 27);
        const fx = x + 6 + (hit - x - 6) * f;
        const fy = top + 32 + (y - top - 43) * f;
        p.rect(fx - 5 + i, fy - 5 + i, 11 - 2 * i, 11 - 2 * i, 0xff4626);
        p.rect(fx - 3 + i, fy - 3 + i, max(0, 7 - 2 * i), max(0, 7 - 2 * i), 0xffdc40);
    }
    const f = (phase + 0.3) % 1;
    spell(p, base + 26 + (x - base - 12) * f, y - 18 + (top - y + 40) * f -
        47 * sin(f * Math.PI), 7, t * 5, 0x9742ff);
    spell(p, base + 64 + 31 * phase, y - 21 - 15 * sin(phase * Math.PI), 4, t * 3, 0x28df81);
}, 296);
