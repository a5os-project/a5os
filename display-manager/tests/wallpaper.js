const root = '/usr/share/backgrounds/a5os/';
const zoom = GDesktopEnums.BackgroundStyle.ZOOM;
const hd = {width: 1280, height: 720, geometry_scale: 1};
const full = {width: 1920, height: 1080, geometry_scale: 1};
const wide = {width: 3440, height: 1440, geometry_scale: 1};
const scaled = {...full, geometry_scale: 2};

function check(monitors, expected, name = 'horizon-dusk.jpg', style = zoom) {
    const file = Gio.File.new_for_path(root + name);
    const chosen = horizonTexture(file, style, monitors);
    const path = expected === null ? null : root + (expected ? expected + '/' : '') + name;
    if ((chosen?.get_path() ?? null) !== path)
        throw new Error(`Expected ${path}, got ${chosen?.get_path()}`);
}

check([hd], 720);
check([hd, full], 1080, 'horizon-ascent-day.jpg');
check([{...hd, geometry_scale: 1.25}], 1080);
check([{...hd, geometry_scale: 2}], 1440, 'horizon-beacon-dusk.jpg');
check([full, scaled], 0);
check([{...hd, width: 720, height: 1280}], 1440);
check([{...full, width: 2560, height: 1440}], 1440);
check([{...full, width: 2560}], '3440x1440');
check([{...full, width: 3440}], '3440x1440');
check([wide, full], '3440x1440');
check([wide, scaled], 0);
check([{...wide, geometry_scale: 1.25}], 0);
check([{width: 2752, height: 1152, geometry_scale: 1.25}], '3440x1440');
check([{width: 1720, height: 720, geometry_scale: 2}], '3440x1440');
for (const scene of ['horizon', 'horizon-ascent', 'horizon-beacon', 'horizon-cobalt', 'horizon-comet']) {
    for (const style of ['day', 'dusk'])
        check([wide], '3440x1440', scene + '-' + style + '.jpg');
}
check([wide], null, 'horizon-ascent-day.jpg', GDesktopEnums.BackgroundStyle.SCALED);
check([wide], null, 'custom.jpg');
check([], 0);
check([hd], null, 'horizon-day.jpg', GDesktopEnums.BackgroundStyle.SPANNED);
check([hd], null, 'custom.jpg');
check([hd], null, '../horizon-day.jpg');
check([hd], null, 'horizon-comet.jpg');
check([hd], null, 'horizon-../comet-day.jpg');

// Hold the second decode open across a switch and make cache invalidation
// observable without a GPU, a user account or access to the actual catalog.
const PICTURE_URI_KEY = 'picture-uri';
const PICTURE_URI_DARK_KEY = 'picture-uri-dark';
const day = Gio.File.new_for_path(root + 'horizon-ascent-day.jpg');
const night = Gio.File.new_for_path(root + 'horizon-dusk.jpg');
const custom = Gio.File.new_for_path('/tmp/horizon-dusk.jpg');
const choices = new Map([[PICTURE_URI_KEY, day], [PICTURE_URI_DARK_KEY, night]]);
const settings = {get_string: key => choices.get(key).get_uri()};
const pending = [];
const purged = [];
let changed;

function getBackgroundCache() {
    return {
        connect(_signal, callback) {
            changed = callback;
            return 1;
        },
        disconnect() {
            changed = null;
        },
        monitorFile() {},
    };
}

function getBackgroundTextureCache() {
    return {
        load(file, cancellable) {
            return new Promise((resolve, reject) => {
                pending.push({file, cancellable, resolve, reject});
            });
        },
        purge(file) {
            purged.push(file.get_path());
        },
    };
}

function assert(condition, message) {
    if (!condition)
        throw new Error(message);
}

const pair = new HorizonPair();
pair.select(settings, zoom, [full]);
const first = pair.load(night);
assert(pending.length === 1 && pending[0].file.equal(horizonTexture(night, zoom, [full])),
    'Visible wallpaper must load first');
pending[0].resolve('dusk');
assert(await first === 'dusk' && pending.length === 2, 'Day picture was not prepared');
pair.select(settings, zoom, [full]);
const switchToDay = pair.load(day);
assert(pending.length === 2, 'Switch duplicated an in-flight decode');
pending[1].resolve('day');
assert(await switchToDay === 'day' && await pair.load(night) === 'dusk' && pending.length === 2,
    'Switching back decoded the pair again');

changed(null, pending[1].file);
pair.select(settings, zoom, [full]);
const missing = pair.load(day);
pending[2].reject(new Error('Missing 1080p asset'));
assert(await missing === null, 'Failed decode did not request the original');
pair.select(settings, zoom, [wide]);
assert(purged.includes(pending[0].file.get_path()), 'Old display size retained');
const resized = pair.load(day);
assert(pending[3].file.equal(horizonTexture(day, zoom, [wide])), 'Wrong ultrawide texture');
pending[3].resolve('wide');
await resized;
choices.set(PICTURE_URI_DARK_KEY, custom);
pair.select(settings, zoom, [wide]);
assert(pending[4].cancellable.is_cancelled(), 'Superseded preparation still running');
pending[4].reject(new Error('Cancelled'));
assert(await pair.load(custom) === null && pending.length === 5, 'Personal picture prepared');
pair.destroy();
assert(!changed && purged.includes(pending[3].file.get_path()), 'Source teardown leaked state');
