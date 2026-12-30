// Only in the private Shell fixture. Locate the real notification actions
// after layout, whether the panel positions banners centrally or on the right.
if (!this._observedBanner) {
    this._observedBanner = true;
    let attempts = 0;
    GLib.timeout_add(GLib.PRIORITY_DEFAULT, 50, () => {
        if (++attempts > 100)
            return GLib.SOURCE_REMOVE;
        const banner = Main.messageTray._banner;
        if (banner?.notification !== notice || !banner.mapped)
            return GLib.SOURCE_CONTINUE;
        const edit = banner._buttonBox.get_last_child();
        const actor = edit?.mapped && edit.has_allocation() ? edit : banner;
        const [x, y] = actor.get_transformed_position();
        const [w, h] = actor.get_transformed_size();
        if (w > 0 && h > 0) {
            const point = [Math.round(x + w / 2), Math.round(y + h / 2)];
            GLib.file_set_contents(GLib.get_home_dir() + (actor === banner ? '/banner' : '/edit'),
                JSON.stringify(point));
        }
        return GLib.SOURCE_CONTINUE;
    });
}
