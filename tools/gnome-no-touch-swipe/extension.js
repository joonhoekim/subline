import Clutter from 'gi://Clutter';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

// GNOME's swipe trackers capture three-finger touch on the stage before any window sees it.
export default class SublineDev extends Extension {
    enable() {
        this._detached = global.stage.get_actions().filter(
            a => a instanceof Clutter.GestureAction && a.get_n_touch_points() >= 3);
        for (const action of this._detached)
            global.stage.remove_action(action);
    }

    disable() {
        for (const action of this._detached ?? [])
            global.stage.add_action_full('swipe', Clutter.EventPhase.CAPTURE, action);
        this._detached = null;
    }
}
