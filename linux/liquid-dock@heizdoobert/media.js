import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as PopupMenu from 'resource:///org/gnome/shell/ui/popupMenu.js';

Gio._promisify(Gio.InputStream.prototype, 'read_bytes_async');
Gio._promisify(Gio.Subprocess.prototype, 'wait_async');

const RUN_MS = 12000; // liquid-mini gives up after about 10 s
const START_MS = 20000; // for a copy started here to begin answering
const RETRY_MS = 1000;
const MAX_OUTPUT = 64 * 1024;
const MAX_RESULTS = 8;
const MAX_TEXT = 200;
const VIDEO_ID = /^[A-Za-z0-9_-]{11}$/;

function makeButton(name, icon, label) {
    return new St.Button({
        name,
        style_class: 'liquid-dock-media',
        child: new St.Icon({icon_name: icon, icon_size: 16}),
        accessible_name: label,
        can_focus: true,
    });
}

// Previous, play or pause, and next for the player the chip shows.
export class Transport {
    constructor() {
        this.actor = new St.BoxLayout({name: 'liquidDockTransport', style: 'spacing: 2px;', visible: false});
        this._player = null;
        const add = (name, icon, label, method) => {
            const button = makeButton(name, icon, label);
            button.connect('clicked', () => {
                if (this._player?._playerProxy)
                    this._player[method]();
            });
            this.actor.add_child(button);
            return button;
        };
        this._previous = add('liquidDockPrevious', 'media-skip-backward-symbolic', 'Previous track', 'previous');
        this._play = add('liquidDockPlay', 'media-playback-start-symbolic', 'Play', 'playPause');
        this._next = add('liquidDockNext', 'media-skip-forward-symbolic', 'Next track', 'next');
    }

    setPlayer(player) {
        this._player = player;
        this.actor.visible = player !== null;
        if (!player)
            return;
        const playing = player.status === 'Playing';
        this._play.child.icon_name = `media-playback-${playing ? 'pause' : 'start'}-symbolic`;
        this._play.accessible_name = playing ? 'Pause' : 'Play';
        for (const [button, can] of [[this._previous, player.canGoPrevious], [this._next, player.canGoNext]])
            button.reactive = button.can_focus = can;
    }
}

// The search button and its popup. liquid-mini does the searching and the playing.
export class SongSearch {
    constructor() {
        this.actor = makeButton('liquidDockSearch', 'system-search-symbolic', 'Search songs');
        this._cancellable = null;
        this._wait = 0;
        this._playing = new Gio.Cancellable(); // every play request, ended by destroy()

        this._menu = new PopupMenu.PopupMenu(this.actor, 0.5, St.Side.BOTTOM);
        this._menu.actor.add_style_class_name('liquid-dock-search');
        this._menu.actor.hide();
        Main.uiGroup.add_child(this._menu.actor);
        this._menus = new PopupMenu.PopupMenuManager(this.actor);
        this._menus.addMenu(this._menu);

        this._entry = new St.Entry({
            name: 'liquidDockSearchEntry',
            hint_text: 'Search songs',
            accessible_name: 'Search songs',
            can_focus: true,
        });
        this._entry.clutter_text.max_length = MAX_TEXT;
        this._entry.clutter_text.connect('activate', () => this._search(this._entry.text.trim()));
        // The text field keeps the arrow keys to itself: Down goes on to the results.
        this._entry.clutter_text.connect('key-press-event', (actor, event) =>
            event.get_key_symbol() === Clutter.KEY_Down &&
                this._results.actor.navigate_focus(null, St.DirectionType.TAB_FORWARD, false)
                ? Clutter.EVENT_STOP : Clutter.EVENT_PROPAGATE);
        this._menu.box.add_child(this._entry);
        this._results = new PopupMenu.PopupMenuSection();
        this._results.actor.name = 'liquidDockSearchResults';
        this._menu.addMenuItem(this._results);

        // The menu opens itself for Enter and Space on the button, so focus is set here.
        this._menu.connect('open-state-changed', (menu, open) => {
            if (!open) {
                this._stop();
                return;
            }
            // Cleared now, not on closing: a clicked row must outlive its click.
            this._results.removeAll();
            this._entry.text = '';
            this._entry.grab_key_focus();
        });
        this.actor.connect('clicked', () => this._menu.toggle());
    }

    destroy() {
        this._stop();
        this._playing.cancel();
        // Laid out first: Clutter would else measure the popup after it is destroyed.
        this._menu.close();
        this._menu.actor.get_allocation_box();
        this._menu.destroy();
        this.actor.destroy();
    }

    // Ends the search in progress; a copy of liquid-mini started for it keeps running.
    _stop() {
        this._cancellable?.cancel();
        this._cancellable = null;
        if (this._wait)
            GLib.source_remove(this._wait);
        this._wait = 0;
    }

    _status(text) {
        // The row about to go may hold the key focus.
        this._entry.grab_key_focus();
        this._results.removeAll();
        this._results.addMenuItem(new PopupMenu.PopupMenuItem(text, {reactive: false, can_focus: false}));
    }

    async _search(query) {
        if (!query)
            return;
        this._stop();
        const cancellable = this._cancellable = new Gio.Cancellable();
        this._status('Searching...');
        try {
            const songs = await this._ask(query, cancellable);
            if (cancellable.is_cancelled())
                return;
            if (!songs.length) {
                this._status('No results');
                return;
            }
            this._results.removeAll();
            songs.forEach(song => this._addResult(song));
        } catch (error) {
            if (cancellable.is_cancelled())
                return;
            console.log(`Liquid dock: search failed: ${error.message}`);
            this._status('Search failed');
        }
    }

    // Asks the running copy; with none, starts one and asks until it answers.
    async _ask(query, cancellable) {
        const deadline = GLib.get_monotonic_time() + START_MS * 1000;
        let background = null;
        let exited = false;
        let tries = 3; // left once a copy is known to be there
        for (;;) {
            const output = await run(['--search', query], cancellable);
            if (output !== null)
                return parseSongs(output);
            if (cancellable.is_cancelled() || GLib.get_monotonic_time() > deadline)
                throw new Error('liquid-mini did not answer');
            if (!background) {
                // Becomes the player, or exits at once if one runs. Nothing ends it.
                background = spawn(['--background'], Gio.SubprocessFlags.STDOUT_SILENCE);
                background.wait_async(null).then(() => (exited = true), logError);
            } else if (exited && --tries === 0) {
                throw new Error('liquid-mini runs but the search fails');
            }
            await new Promise(resolve => {
                this._wait = GLib.timeout_add(GLib.PRIORITY_DEFAULT, RETRY_MS, () => {
                    this._wait = 0;
                    resolve();
                    return GLib.SOURCE_REMOVE;
                });
            });
        }
    }

    _addResult({id, title, artist}) {
        const item = new PopupMenu.PopupBaseMenuItem();
        const text = new St.BoxLayout({orientation: Clutter.Orientation.VERTICAL, x_expand: true});
        text.add_child(new St.Label({text: title}));
        // Dimmed by opacity, which reads on both the light and the dark menu.
        text.add_child(new St.Label({text: artist, style_class: 'liquid-dock-artist', opacity: 160}));
        item.add_child(text);
        item.accessible_name = `${title}, ${artist}`;
        // Activating a row closes the popup; the play request outlives it.
        item.connect('activate', () => {
            const cancellable = this._playing;
            run(['--play', id], cancellable).then(output => {
                if (output === null && !cancellable.is_cancelled())
                    console.log('Liquid dock: liquid-mini did not accept the song');
            }).catch(error => console.log(`Liquid dock: play failed: ${error.message}`));
        });
        this._results.addMenuItem(item);
    }
}

// Never without an argument: plain liquid-mini shows its window.
function spawn(args, flags) {
    const local = GLib.build_filenamev([GLib.get_home_dir(), '.local', 'bin', 'liquid-mini']);
    const program = GLib.file_test(local, GLib.FileTest.IS_EXECUTABLE)
        ? local : GLib.find_program_in_path('liquid-mini');
    if (!program)
        throw new Error('liquid-mini is not installed');
    return Gio.Subprocess.new([program, ...args], flags | Gio.SubprocessFlags.STDERR_SILENCE);
}

// The program's output, or null if it did not exit with 0 in time.
async function run(args, cancellable) {
    const process = spawn(args, Gio.SubprocessFlags.STDOUT_PIPE);
    const kill = () => process.force_exit();
    const timeout = GLib.timeout_add(GLib.PRIORITY_DEFAULT, RUN_MS, () => {
        kill();
        return GLib.SOURCE_CONTINUE; // removed below
    });
    const cancelled = cancellable.connect(kill);
    try {
        const stream = process.get_stdout_pipe();
        const output = new Uint8Array(MAX_OUTPUT);
        let size = 0;
        for (;;) {
            const bytes = await stream.read_bytes_async(4096, GLib.PRIORITY_DEFAULT, cancellable);
            if (!bytes.get_size())
                break;
            if (size + bytes.get_size() > MAX_OUTPUT)
                throw new Error('liquid-mini wrote too much');
            output.set(bytes.toArray(), size);
            size += bytes.get_size();
        }
        await process.wait_async(cancellable);
        return process.get_successful() ? new TextDecoder().decode(output.subarray(0, size)) : null;
    } catch (error) {
        kill();
        if (cancellable.is_cancelled())
            return null;
        throw error;
    } finally {
        GLib.source_remove(timeout);
        cancellable.disconnect(cancelled);
    }
}

// The output is not trusted: anything but the agreed shape is a failure.
function parseSongs(output) {
    const songs = JSON.parse(output);
    if (!Array.isArray(songs) || songs.length > MAX_RESULTS)
        throw new Error('not a list of songs');
    const plain = text => text.replace(/\s+/g, ' ').slice(0, MAX_TEXT);
    return songs.map(song => {
        if (typeof song?.id !== 'string' || !VIDEO_ID.test(song.id) ||
            typeof song.title !== 'string' || typeof song.artist !== 'string')
            throw new Error('not a song');
        return {id: song.id, title: plain(song.title), artist: plain(song.artist)};
    });
}
