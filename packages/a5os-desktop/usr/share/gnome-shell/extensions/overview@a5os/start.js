import * as Main from 'resource:///org/gnome/shell/ui/main.js';

let started = false;

// GNOME opens its overview at every sign-in and has no setting for it. Shell
// loads extensions while that animation is being prepared, so this can run
// before, during or after it. Close the overview in every case. The mode file
// must keep hasOverview, because Shell creates the overview from it.
export function startOnDesktop() {
    if (started)
        return;
    started = true;
    const {layoutManager, overview, sessionMode} = Main;
    if (!layoutManager._startingUp) {
        overview.hide();
        return;
    }
    // Shell waits for the first layout of an overview it is opening. Without
    // animations it disappears at once, and hiding it earlier would leave Shell
    // waiting forever, with every shortcut disabled.
    if (overview.visible)
        overview._overview.controls.layout_manager.ensureAllocation().then(() => overview.hide());
    sessionMode.hasOverview = false;
    // Finish this even when the extension is disabled meanwhile. Shell hides
    // the desktop first and must see the same answer until it is visible.
    const complete = layoutManager.connect('startup-complete', () => {
        layoutManager.disconnect(complete);
        sessionMode.hasOverview = true;
        if (overview.visible)
            overview.hide();
    });
}
