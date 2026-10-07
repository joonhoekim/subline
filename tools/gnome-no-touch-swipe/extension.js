import Clutter from 'gi://Clutter';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

// GNOME's swipe trackers capture three-finger touch on the stage before any window sees it, and its
// edge drags (on-screen keyboard from the bottom, unfullscreen from the top) take one-finger edge
// touch. Detach them while enabled, and refuse ones added later (trackers can be rebuilt at runtime).
const isShellSwipe = a => a instanceof Clutter.GestureAction &&
    (a.get_n_touch_points() >= 3 || a.constructor.name === 'EdgeDragAction');

export default class SublineDev extends Extension {
    enable() {
        const stage = global.stage;
        for (const a of stage.get_actions())
            console.log(`subline-dev: stage action ${a.constructor.name} name=${a.get_name()} touch_points=${a instanceof Clutter.GestureAction ? a.get_n_touch_points() : '-'}`);

        this._detached = stage.get_actions().filter(isShellSwipe);
        for (const action of this._detached)
            stage.remove_action(action);

        this._addActionFull = stage.add_action_full;
        this._addAction = stage.add_action;
        const detached = this._detached;
        stage.add_action_full = function (name, phase, action) {
            if (isShellSwipe(action)) {
                console.log(`subline-dev: refused late ${action.constructor.name} name=${name}`);
                detached.push(action);
                return;
            }
            return Clutter.Actor.prototype.add_action_full.call(this, name, phase, action);
        };
        stage.add_action = function (action) {
            if (isShellSwipe(action)) {
                console.log(`subline-dev: refused late ${action.constructor.name}`);
                detached.push(action);
                return;
            }
            return Clutter.Actor.prototype.add_action.call(this, action);
        };
        console.log(`subline-dev: detached ${this._detached.length} touch swipe actions`);
    }

    disable() {
        const stage = global.stage;
        delete stage.add_action_full;
        delete stage.add_action;
        for (const action of this._detached ?? [])
            stage.add_action_full('swipe', Clutter.EventPhase.CAPTURE, action);
        this._detached = null;
    }
}
