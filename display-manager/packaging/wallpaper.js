// Shell shares a static texture across monitors. Zoom must cover the largest
// physical extent on either axis, including fractional and mixed scaling.
function horizonTexture(file, style, monitors) {
    if (style !== GDesktopEnums.BackgroundStyle.ZOOM ||
        !/^\/usr\/share\/backgrounds\/a5os\/horizon-(?:(?:ascent|beacon)-)?(?:day|dusk)\.jpg$/.test(file.get_path()))
        return null;

    for (const height of [720, 1080, 1440]) {
        if (monitors.length && monitors.every(m =>
            m.width * m.geometry_scale <= height * 16 / 9 &&
            m.height * m.geometry_scale <= height))
            return file.get_parent().get_child(String(height)).get_child(file.get_basename());
    }
    return file;
}
