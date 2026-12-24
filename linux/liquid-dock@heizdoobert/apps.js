import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';
import St from 'gi://St';

import * as AppFavorites from 'resource:///org/gnome/shell/ui/appFavorites.js';
import {AppMenu} from 'resource:///org/gnome/shell/ui/appMenu.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

const ICON = 32;

// One button for every pinned app, then one for every other running app in the order they started.
// ponytail: no overflow menu, so about 25 buttons fit on a 1920 px screen before they reach the art.
export class AppButtons {
    constructor() {
        this.actor = new St.BoxLayout({name: 'liquidDockApps', style: 'spacing: 4px;'});
        this._system = Shell.AppSystem.get_default();
        this._tracker = Shell.WindowTracker.get_default();
        this._favorites = AppFavorites.getAppFavorites();
        this._menus = new PopupMenu.PopupMenuManager(this.actor);
        this._buttons = new Map(); // app ID to button

        this._system.connectObject('app-state-changed', () => this._sync(), this);
        this._favorites.connectObject('changed', () => this._sync(), this);
        this._tracker.connectObject('notify::focus-app', () => this._syncState(), this);
        this._sync();
    }

    destroy() {
        this._system.disconnectObject(this);
        this._favorites.disconnectObject(this);
        this._tracker.disconnectObject(this);
        this.actor.destroy();
        this._buttons.clear();
    }

    _sync() {
        const wanted = new Map(this._favorites.getFavorites().map(app => [app.id, app]));
        const running = new Map(this._system.get_running().map(app => [app.id, app]));
        // get_running() sorts by last use; keep the buttons that exist where they are.
        for (const id of [...this._buttons.keys(), ...[...running.keys()].reverse()]) {
            if (running.has(id) && !wanted.has(id))
                wanted.set(id, running.get(id));
        }

        const buttons = new Map();
        for (const [id, app] of wanted) {
            // An updated app is a new object with the same ID.
            const old = this._buttons.get(id);
            buttons.set(id, old?.app === app ? old : this._makeButton(app));
        }
        for (const [id, button] of this._buttons) {
            if (buttons.get(id) !== button)
                button.destroy();
        }
        this._buttons = buttons;
        [...buttons.values()].forEach((button, i) => {
            if (!button.get_parent())
                this.actor.insert_child_at_index(button, i);
            else
                this.actor.set_child_at_index(button, i);
        });
        this._syncState();
    }

    _syncState() {
        for (const button of this._buttons.values()) {
            const running = button.app.state === Shell.AppState.RUNNING;
            button.dot.opacity = running ? 255 : 0;
            if (running && this._tracker.focus_app === button.app)
                button.add_style_class_name('focused');
            else
                button.remove_style_class_name('focused');
        }
    }

    _makeButton(app) {
        const dot = new St.Widget({
            style_class: 'liquid-dock-dot',
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.END,
            x_expand: true,
            y_expand: true,
        });
        const face = new St.Widget({layout_manager: new Clutter.BinLayout()});
        face.add_child(app.create_icon_texture(ICON));
        face.add_child(dot);
        const button = new St.Button({
            style_class: 'liquid-dock-app',
            child: face,
            accessible_name: app.get_name(),
            button_mask: St.ButtonMask.ONE | St.ButtonMask.TWO | St.ButtonMask.THREE,
            can_focus: true,
        });
        button.app = app;
        button.dot = dot;
        button.connect('clicked', (actor, which) => this._onClicked(button, which));
        button.connect('popup-menu', () => this._openMenu(button));
        button.connect('destroy', () => {
            // Laid out first: Clutter would else measure the menu after it is destroyed.
            button.menu?.close();
            button.menu?.actor.get_allocation_box();
            button.menu?.destroy();
        });
        return button;
    }

    _onClicked(button, which) {
        const {app} = button;
        if (which === Clutter.BUTTON_SECONDARY) {
            this._openMenu(button);
            return;
        }

        const state = Clutter.get_current_event()?.get_state() ?? 0;
        const another = which === Clutter.BUTTON_MIDDLE || state & Clutter.ModifierType.CONTROL_MASK;
        const windows = app.get_windows().filter(w => !w.skip_taskbar);
        if (another && app.can_open_new_window())
            app.open_new_window(-1);
        else if (Main.overview.visible || this._tracker.focus_app !== app || !windows.length)
            app.activate();
        else if (windows.length === 1)
            windows[0].minimize();
        else
            Main.activateWindow(windows.at(-1)); // the least recent one, so clicks go through them all
        Main.overview.hide();
    }

    _openMenu(button) {
        if (!button.menu) {
            button.menu = new AppMenu(button, St.Side.BOTTOM, {favoritesSection: true, showSingleWindows: true});
            button.menu.setApp(button.app);
            Main.uiGroup.add_child(button.menu.actor);
            this._menus.addMenu(button.menu);
        }
        button.menu.open();
    }
}
