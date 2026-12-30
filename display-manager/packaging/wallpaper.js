// Shell shares a static texture across monitors. Zoom must cover the largest
// physical extent on either axis, including fractional and mixed scaling.
function horizonTexture(file, style, monitors) {
    if (style !== GDesktopEnums.BackgroundStyle.ZOOM ||
        !/^\/usr\/share\/backgrounds\/a5os\/horizon-(?:(?:ascent|beacon)-)?(?:day|dusk)\.jpg$/.test(file.get_path()))
        return null;

    // The ultrawide render extends the sides of the same 16:9 scene.
    // Prefer it even for 2560×1080 so zoom keeps the full vertical framing.
    if (monitors.some(m => m.width >= 2 * m.height) &&
        monitors.every(m => m.width * m.geometry_scale <= 3440 &&
            m.height * m.geometry_scale <= 1440))
        return file.get_parent().get_child('3440x1440').get_child(file.get_basename());

    for (const height of [720, 1080, 1440]) {
        if (monitors.length && monitors.every(m =>
            m.width * m.geometry_scale <= height * 16 / 9 &&
            m.height * m.geometry_scale <= height))
            return file.get_parent().get_child(String(height)).get_child(file.get_basename());
    }
    return file;
}

// The desktop source keeps at most two built-in textures as actors change.
// Personal pictures and slideshows stay with Shell.
class HorizonPair {
    constructor() {
        this._pictures = new Map();
        this._watch = getBackgroundCache().connect('file-changed', (_, file) => {
            for (const picture of this._pictures.values()) {
                if (file.equal(picture.file) || file.equal(picture.texture))
                    this._release(picture);
            }
        });
    }

    _release(picture) {
        picture.cancellable?.cancel();
        getBackgroundTextureCache().purge(picture.texture);
        getBackgroundTextureCache().purge(picture.file);
        this._pictures.delete(picture.file.get_uri());
    }

    select(settings, style, monitors) {
        const selected = new Set();
        for (const key of [PICTURE_URI_KEY, PICTURE_URI_DARK_KEY]) {
            const file = Gio.File.new_for_commandline_arg(settings.get_string(key));
            const texture = horizonTexture(file, style, monitors);
            if (!texture)
                continue;

            const uri = file.get_uri();
            selected.add(uri);
            const old = this._pictures.get(uri);
            if (old?.texture.equal(texture))
                continue;
            if (old)
                this._release(old);
            this._pictures.set(uri, {file, texture});
        }
        for (const [uri, picture] of this._pictures) {
            if (!selected.has(uri))
                this._release(picture);
        }
    }

    async _load(picture) {
        picture.cancellable = new Gio.Cancellable();
        getBackgroundCache().monitorFile(picture.file);
        getBackgroundCache().monitorFile(picture.texture);
        return getBackgroundTextureCache().load(picture.texture, picture.cancellable);
    }

    _prepare(picture) {
        picture.loading ??= this._load(picture).catch(() => {
            // A missing size falls back to the original on demand.
            picture.loading = null;
            return null;
        });
        return picture.loading;
    }

    async load(file) {
        const picture = this._pictures.get(file.get_uri());
        if (!picture)
            return null;

        const entry = await this._prepare(picture);
        // Give the visible picture priority. If the style changes during
        // preparation the new actor can await the same request.
        if (entry && !picture.cancellable.is_cancelled()) {
            for (const other of this._pictures.values()) {
                if (other !== picture)
                    this._prepare(other);
            }
        }
        return entry;
    }

    destroy() {
        getBackgroundCache().disconnect(this._watch);
        for (const picture of this._pictures.values())
            this._release(picture);
    }
}
