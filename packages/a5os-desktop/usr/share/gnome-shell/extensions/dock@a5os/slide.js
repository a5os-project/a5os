import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';
import St from 'gi://St';

// Transparent room for the GTK rail's shadow on all four sides.
export const INSET = 8;

// Keep Mutter's frame (and the reveal target) still. Only the visible
// portion of the Wayland surface should paint or pick on a shared edge.
export class DockSlide {
    constructor(actor) {
        this._actor = actor;
        this._progress = new St.Adjustment({actor, upper: 1});
        this._paintId = this._progress.connect('notify::value', () => this._paint());
        this.shown = false;
        actor.hide();
        // Keep the backdrop under the Wayland surface so it shares the
        // slide, clipping, stacking and visibility of the dock itself.
        this._glass = new St.Widget({reactive: false});
        this._glass.add_effect_with_name('dock-blur', new Shell.BlurEffect({
            mode: Shell.BlurMode.BACKGROUND, radius: 16, brightness: 1,
        }));
        actor.insert_child_at_index(this._glass, 0);
        // On logout Mutter can destroy the actor and its children before
        // the window reports 'unmanaged'. Stop drawing at the first event.
        this._destroyId = actor.connect('destroy', () => {
            this._actor = this._glass = null;
            this._stop();
        });
    }

    backdrop(rect, opacity) {
        if (!this._glass)
            return;
        // Shell 51 blurs a rectangle. Inset its edges inside the rounded
        // border so no square corners spill into the transparent shadow.
        const pad = INSET + 6;
        this._glass.visible = opacity > 0 && opacity < 1;
        this._glass.set_position(pad, pad);
        this._glass.set_size(Math.max(0, rect.width - 2 * pad), Math.max(0, rect.height - 2 * pad));
    }

    _paint() {
        const actor = this._actor;
        const hidden = 1 - this._progress.value;
        const x = Math.round(this._dx * hidden * actor.width);
        const y = Math.round(this._dy * hidden * actor.height);
        actor.set_translation(x, y, 0);
        if (x || y)
            actor.set_clip(-x, -y, actor.width, actor.height);
        else
            actor.remove_clip();
    }

    setVisible(shown, edge, duration) {
        const actor = this._actor;
        if (!actor)
            return;
        if (this.shown === shown && this._edge === edge &&
            (duration || !this._progress.get_transition('value')))
            return;

        this.shown = shown;
        this._edge = edge;
        this._dx = edge === 'LEFT' ? -1 : Number(edge === 'RIGHT');
        this._dy = edge === 'TOP' ? -1 : Number(edge === 'BOTTOM');
        const target = Number(shown);
        if (shown) {
            this._paint();
            actor.show();
        }
        // Reversing mid-slide starts at the current position. Only a
        // completed hide may unmap the actor and release the edge.
        this._progress.ease(target, {
            duration: duration * Math.abs(target - this._progress.value),
            mode: shown ? Clutter.AnimationMode.EASE_OUT_CUBIC : Clutter.AnimationMode.EASE_IN_QUAD,
            onComplete: () => {
                if (!shown)
                    this._actor?.hide();
            },
        });
    }

    _stop() {
        this._progress.remove_transition('value');
        this._progress.disconnect(this._paintId);
    }

    destroy() {
        if (!this._actor)
            return;
        this._actor.disconnect(this._destroyId);
        this._stop();
        this._glass.destroy();
        this._actor.hide();
        this._actor.set_translation(0, 0, 0);
        this._actor.remove_clip();
        this._actor = this._glass = null;
    }
}
