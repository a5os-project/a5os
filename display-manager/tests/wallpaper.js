const root = '/usr/share/backgrounds/a5os/';
const zoom = GDesktopEnums.BackgroundStyle.ZOOM;
const hd = {width: 1280, height: 720, geometry_scale: 1};
const full = {width: 1920, height: 1080, geometry_scale: 1};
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
check([{...full, width: 3440}], 0);
check([], 0);
check([hd], null, 'horizon-day.jpg', GDesktopEnums.BackgroundStyle.SPANNED);
check([hd], null, 'custom.jpg');
check([hd], null, '../horizon-day.jpg');
