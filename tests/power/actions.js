// Imported only by the staged copy. No session or power action leaves the fixture.
import GObject from 'gi://GObject';
import * as SystemActions from 'resource:///org/gnome/shell/misc/systemActions.js';

const properties = ['lock-screen', 'suspend', 'logout', 'restart', 'power-off']
    .map(id => `can-${id}`);
const RecordingActions = GObject.registerClass({
    Properties: Object.fromEntries(properties.map(name => [name,
        GObject.ParamSpec.boolean(name, null, null, GObject.ParamFlags.READWRITE, true)])),
}, class RecordingActions extends GObject.Object {
    forceUpdate() {
        print('POWER refresh');
    }

    getIconName(id) {
        return SystemActions.getDefault().getIconName(id);
    }

    activateAction(id) {
        print(`POWER request ${id}`);
    }
});

const fixture = new RecordingActions();
export function getDefault() {
    return fixture;
}
