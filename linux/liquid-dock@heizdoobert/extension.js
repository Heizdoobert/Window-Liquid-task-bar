import Cairo from 'cairo';
import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';
import St from 'gi://St';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {getMixerControl} from 'resource:///org/gnome/shell/ui/status/volume.js';

import {AppButtons} from './apps.js';
import {LEFT, RIGHT, PALETTE} from './art.js';
import {SongSearch, Transport} from './media.js';

// Logical pixels; multiplied by the theme's scale factor.
const HEIGHT = 48;
const PAD = 5;
const STEP = 2; // volume points per wheel notch
const MINI_APP = 'liquid-mini.desktop';
const MPRIS_PREFIX = 'org.mpris.MediaPlayer2.';

export default class LiquidDockExtension extends Extension {
    enable() {
        // The shell's own MprisSource (ui/mpris.js), owned by the notification list.
        // It has no destroy(), so a second one could never be fully removed.
        this._source = Main.panel.statusArea.dateMenu._messageList._messageView._mediaSource;
        this._mixer = getMixerControl();
        this._apps = Shell.AppSystem.get_default();
        this._players = new Set();
        this._player = null;
        this._scroll = 0;

        this._strip = new St.Widget({
            name: 'liquidDock',
            reactive: true,
            layout_manager: new Clutter.BinLayout(),
        });
        this._arts = [
            this._makeArt(LEFT, Clutter.ActorAlign.START),
            this._makeArt(RIGHT, Clutter.ActorAlign.END),
        ];

        this._label = new St.Label({y_align: Clutter.ActorAlign.CENTER});
        this._chip = new St.Button({name: 'liquidDockChip', child: this._label, visible: false});
        this._chip.connect('clicked', () => {
            if (this._player?._playerProxy)
                this._player.playPause();
        });
        this._chip.connect('scroll-event', (actor, event) => this._onScroll(event));

        this._mini = new St.Button({name: 'liquidDockMini', label: 'Mini player'});
        this._mini.connect('clicked', () => this._apps.lookup_app(MINI_APP)?.activate());

        const middle = new St.BoxLayout({
            style: 'spacing: 8px;',
            x_expand: true,
            y_expand: true,
            x_align: Clutter.ActorAlign.CENTER,
            y_align: Clutter.ActorAlign.CENTER,
        });
        this._appButtons = new AppButtons();
        middle.add_child(this._appButtons.actor);
        this._transport = new Transport();
        this._search = new SongSearch();
        middle.add_child(this._transport.actor);
        middle.add_child(this._chip);
        middle.add_child(this._search.actor);
        middle.add_child(this._mini);
        this._strip.add_child(middle);

        Main.layoutManager.addChrome(this._strip, {affectsStruts: true, trackFullscreen: true});
        // Ctrl+Alt+Tab reaches the strip's buttons from the keyboard.
        Main.ctrlAltTabManager.addGroup(this._strip, 'Liquid dock', 'audio-x-generic-symbolic');
        Main.layoutManager.connectObject('monitors-changed', () => this._place(), this);
        St.ThemeContext.get_for_stage(global.stage).connectObject(
            'notify::scale-factor', () => this._place(), this);
        this._place();

        this._source.connectObject(
            'player-added', (source, player) => this._addPlayer(player),
            'player-removed', (source, player) => this._removePlayer(player), this);
        this._source.players.forEach(player => this._addPlayer(player));
        this._apps.connectObject('installed-changed', () => this._syncMini(), this);
        this._syncChip();
        this._syncMini();
    }

    disable() {
        this._apps.disconnectObject(this);
        this._source.disconnectObject(this);
        this._players.forEach(player => player.disconnectObject(this));
        Main.layoutManager.disconnectObject(this);
        St.ThemeContext.get_for_stage(global.stage).disconnectObject(this);
        this._appButtons.destroy();
        this._search.destroy();
        Main.ctrlAltTabManager.removeGroup(this._strip);
        Main.layoutManager.removeChrome(this._strip);
        this._strip.destroy();

        this._strip = this._appButtons = this._arts = this._chip = this._label = this._mini = null;
        this._transport = this._search = null;
        this._source = this._mixer = this._apps = this._players = this._player = null;
    }

    _makeArt(rows, align) {
        const area = new St.DrawingArea({
            x_expand: true,
            y_expand: true,
            x_align: align,
            y_align: Clutter.ActorAlign.CENTER,
        });
        area.cell = 0; // device pixels per sprite cell
        area.connect('repaint', () => {
            const cr = area.get_context();
            const unit = 1 / area.get_resource_scale();
            const k = area.cell;
            cr.scale(unit, unit);
            cr.setAntialias(Cairo.Antialias.NONE);
            rows.forEach((row, y) => [...row].forEach((letter, x) => {
                const rgb = PALETTE[letter];
                if (rgb === undefined)
                    return;
                cr.setSourceRGB((rgb >> 16) / 255, ((rgb >> 8) & 255) / 255, (rgb & 255) / 255);
                cr.rectangle(x * k, y * k, k, k);
                cr.fill();
            }));
            cr.$dispose();
        });
        area.connect('resource-scale-changed', () => this._sizeArt(area));
        area.rows = rows;
        this._strip.add_child(area);
        return area;
    }

    // The largest whole number of device pixels a cell can be inside the padding.
    _sizeArt(area) {
        const factor = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const scale = area.get_resource_scale();
        const height = area.rows.length;
        area.cell = Math.floor((HEIGHT - 2 * PAD) * factor * scale / height);
        area.set_size(area.rows[0].length * area.cell / scale, height * area.cell / scale);
        area.queue_repaint();
    }

    _place() {
        const monitor = Main.layoutManager.primaryMonitor;
        if (!monitor)
            return;
        const factor = St.ThemeContext.get_for_stage(global.stage).scale_factor;
        const height = HEIGHT * factor;
        this._strip.set_position(monitor.x, monitor.y + monitor.height - height);
        this._strip.set_size(monitor.width, height);
        this._arts.forEach(area => this._sizeArt(area));
    }

    _addPlayer(player) {
        player.disconnectObject(this);
        player.connectObject('changed', () => this._syncChip(), this);
        this._players.add(player);
        this._syncChip();
    }

    _removePlayer(player) {
        player.disconnectObject(this);
        this._players.delete(player);
        this._syncChip();
    }

    // A playing player wins; otherwise the shown one stays, so pausing does not jump away.
    _syncChip() {
        // A player that has left the bus has no proxy any more.
        const players = this._source.players.filter(p => p._playerProxy);
        const playing = players.filter(p => p.status === 'Playing');
        const pool = playing.length ? playing : players;
        const next = pool.includes(this._player) ? this._player : pool[0] ?? null;
        if (next !== this._player)
            this._scroll = 0;
        this._player = next;

        this._chip.visible = next !== null;
        this._transport.setPlayer(next);
        if (next) {
            this._label.text = [next.trackTitle, next.trackArtists?.join(', ')]
                .filter(text => text).join(' - ') || next.app?.get_name() || 'Playing';
        }
    }

    _syncMini() {
        this._mini.visible = this._apps.lookup_app(MINI_APP) !== null;
    }

    _onScroll(event) {
        // One wheel notch arrives twice, as a smooth and as a discrete event,
        // and one of the two is flagged as emulated.
        if (event.get_flags() & Clutter.EventFlags.FLAG_POINTER_EMULATED)
            return Clutter.EVENT_STOP;

        let notches = 0;
        const direction = event.get_scroll_direction();
        if (direction === Clutter.ScrollDirection.UP) {
            notches = 1;
        } else if (direction === Clutter.ScrollDirection.DOWN) {
            notches = -1;
        } else if (direction === Clutter.ScrollDirection.SMOOTH) {
            let [, dy] = event.get_scroll_delta();
            // Follow the wheel itself, as the panel's volume icon does.
            if (event.get_scroll_flags() & Clutter.ScrollFlags.INVERTED)
                dy = -dy;
            // Touchpads and fine wheels send fractions: act on whole notches only.
            this._scroll -= dy;
            notches = Math.trunc(this._scroll);
            this._scroll -= notches;
        }
        if (notches)
            this._changeVolume(notches * STEP);
        return Clutter.EVENT_STOP;
    }

    // Changes the streams of the shown player's app, never the output's volume.
    _changeVolume(points) {
        const player = this._player;
        if (!player?._mprisProxy)
            return;

        const lower = text => text?.toLowerCase() ?? '';
        const entry = lower(player._mprisProxy.DesktopEntry);
        const identity = lower(player._mprisProxy.Identity);
        // Chrome, Chromium and programs that embed them all take the bus name "chromium",
        // so it names the app only when the player says nothing else about itself.
        const bus = entry || identity ? ''
            : lower(player._busName.slice(MPRIS_PREFIX.length).replace(/\.instance.*$/, ''));
        const ids = [entry, bus].filter(text => text);
        const names = [identity, lower(player.app?.get_name()), ...ids].filter(text => text);

        const streams = this._mixer.get_sink_inputs().filter(
            s => names.includes(lower(s.name)) || ids.includes(lower(s.application_id)));
        const apps = new Set(streams.map(s => s.application_id || s.name));
        if (apps.size !== 1) {
            console.log(`Liquid dock: volume unchanged, ${apps.size
                ? `streams of different apps match: ${[...apps].join(', ')}`
                : 'no stream matches'} (player ${player._busName})`);
            return;
        }

        const full = this._mixer.get_vol_max_norm();
        for (const stream of streams) {
            const now = Math.round(stream.volume * 100 / full);
            // Kept within 0 to 100. Amplified above 100, scrolling up must not pull it down.
            if (points > 0 && now >= 100)
                continue;
            const next = Math.min(Math.max(now + points, 0), 100);
            if (next !== now) {
                stream.volume = Math.round(next * full / 100);
                stream.push_volume();
            }
        }
    }
}
