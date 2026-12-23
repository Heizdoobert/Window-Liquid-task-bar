import Clutter from 'gi://Clutter';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const WIDTH = 400;
const HEIGHT = 64;

// Contract with run.sh: while enabled, `actor` is on stage and `scrollCount`
// counts the scroll events it received.
export default class HelloExtension extends Extension {
    enable() {
        this.scrollCount = 0;
        this.actor = new St.Widget({
            name: 'liquidHello',
            style: 'background-color: #ff00ff;',
            reactive: true,
            width: WIDTH,
            height: HEIGHT,
        });
        this.actor.connect('scroll-event', () => {
            this.scrollCount++;
            return Clutter.EVENT_STOP;
        });
        Main.layoutManager.addChrome(this.actor);
        this._monitorsId = Main.layoutManager.connect(
            'monitors-changed', () => this._place());
        this._place();
    }

    _place() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return;
        this.actor.set_position(
            monitor.x + Math.floor((monitor.width - WIDTH) / 2),
            monitor.y + monitor.height - HEIGHT);
    }

    disable() {
        Main.layoutManager.disconnect(this._monitorsId);
        this.actor.destroy();
        this.actor = null;
    }
}
