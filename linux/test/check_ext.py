#!/usr/bin/env python3
"""Checks liquid-dock in a running headless GNOME Shell (CHECK=.../check_ext.py run.sh ...)."""
import json
import os
import re
import subprocess
import sys
import time

import gi

gi.require_version('GdkPixbuf', '2.0')
from gi.repository import GdkPixbuf, Gio, GLib

uuid, out, shell_pid = sys.argv[1], sys.argv[2], int(sys.argv[3])
here = os.path.dirname(os.path.realpath(__file__))
log_path = os.path.join(out, 'shell.log')
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
results = []


def call(dest, path, iface, method, args):
    return bus.call_sync(dest, path, iface, method, args, None,
                         Gio.DBusCallFlags.NONE, 15000, None).unpack()


def js(code):
    ok, result = call('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell',
                      'Eval', GLib.Variant('(s)', (code,)))
    if not ok:
        raise RuntimeError(f'Eval failed: {result!r} for {code!r}')
    return json.loads(result) if result else None


def wait(probe, seconds=15):
    end = time.monotonic() + seconds
    value = None
    while time.monotonic() < end:
        try:
            value = probe()
            if value:
                return value
        except Exception as error:
            value = None
            last = error
        time.sleep(0.3)
    return value


def point(name, passed, detail=''):
    results.append(bool(passed))
    print(f'{"PASS" if passed else "FAIL"} {name}: {detail}', flush=True)


def note(text):
    with open(os.path.join(out, 'pactl.txt'), 'a') as file:
        file.write(text + '\n')


def pactl(*args):
    return subprocess.check_output(['pactl', *args], text=True)


def inputs():
    """{"application.name|application.id": percent} of every stream, and the sink."""
    found = {}
    for item in json.loads(pactl('-f', 'json', 'list', 'sink-inputs')):
        props = item['properties']
        key = props.get('application.name', '?')
        if 'application.id' in props:
            key += '|' + props['application.id']
        found[key] = int(next(iter(item['volume'].values()))['value_percent'].rstrip('%'))
    sink = json.loads(pactl('-f', 'json', 'list', 'sinks'))
    sink = next(s for s in sink if s['name'] == 'test')
    found['SINK'] = int(next(iter(sink['volume'].values()))['value_percent'].rstrip('%'))
    return found


def set_input(key, percent):
    for item in json.loads(pactl('-f', 'json', 'list', 'sink-inputs')):
        props = item['properties']
        name = props.get('application.name', '?')
        if 'application.id' in props:
            name += '|' + props['application.id']
        if name == key:
            pactl('set-sink-input-volume', str(item['index']), f'{percent}%')
    # Gvc hears of it through a subscription.
    stream = ('getMixerControl().get_sink_inputs().filter(s => '
              f'`${{s.name}}${{s.application_id ? "|" + s.application_id : ""}}` === {json.dumps(key)})')
    wait(lambda: js(f'globalThis.liquidVolume.{stream}.every(s => Math.round(s.volume * 100 / 65536) === {percent})'))


class Player:
    def __init__(self, name, identity, entry='', title=None, playing=True):
        self.log = os.path.join(out, f'player-{name}.log')
        self.process = subprocess.Popen(
            [sys.executable, os.path.join(here, 'fake_mpris.py'), name, identity, entry,
             title or f'Song {identity}', f'Artist {identity}'],
            stdin=subprocess.PIPE, stdout=open(self.log, 'w'), text=True)
        wait(lambda: js(f'Main.panel.statusArea.dateMenu._messageList._messageView._mediaSource.players'
                        f'.some(p => p._busName === "org.mpris.MediaPlayer2.{name}")'))
        if playing:
            self.send('play')

    def send(self, line):
        self.process.stdin.write(line + '\n')
        self.process.stdin.flush()
        time.sleep(0.5)

    def calls(self):
        with open(self.log) as file:
            return file.read().split()

    def close(self):
        self.send('quit')
        self.process.wait(10)
        time.sleep(0.5)


find = 'const find = (a, n) => a.name === n ? a : a.get_children().map(c => find(c, n)).find(x => x); '


def actor(name, expression):
    return js(f'(() => {{ {find}const a = find(Main.uiGroup, "{name}"); return a ? ({expression}) : null; }})()')


def chip():
    return actor('liquidDockChip', 'a.visible ? a.child.text : ""')


def centre(name):
    return actor(name, '(() => { const [x, y] = a.get_transformed_position(); '
                 'const [w, h] = a.get_transformed_size(); return [x + w / 2, y + h / 2]; })()')


def move(x, y):
    def there():
        js(f'liquidPointer.notify_absolute_motion(imports.gi.GLib.get_monotonic_time(), {x}, {y}); true')
        time.sleep(0.3)
        px, py = js('global.get_pointer()')[:2]
        return abs(px - x) < 2 and abs(py - y) < 2
    # The first motion of a new virtual device can lose a coordinate: repeat it.
    return wait(there, 10)


def scroll(direction, times=1):
    js(f'(() => {{ for (let i = 0; i < {times}; i++) liquidPointer.notify_discrete_scroll('
       'imports.gi.GLib.get_monotonic_time(), '
       f'imports.gi.Clutter.ScrollDirection.{direction}, imports.gi.Clutter.ScrollSource.WHEEL); return true; }})()')
    time.sleep(1)


def click(name):
    move(*centre(name))
    for state in ('PRESSED', 'RELEASED'):
        js('liquidPointer.notify_button(imports.gi.GLib.get_monotonic_time(), 1, '
           f'imports.gi.Clutter.ButtonState.{state}); true')
        time.sleep(0.2)
    time.sleep(0.8)


def notch(label, direction, expected, times=1):
    """Scrolls on the chip and compares every stream and the sink with the expected change."""
    move(*centre('liquidDockChip'))
    before = inputs()
    scroll(direction, times)
    after = inputs()
    want = {**before, **expected}
    note(f'{label}\n  chip:   {chip()!r}\n  before: {before}\n  after:  {after}')
    point(label, after == want, f'{ {k: (before[k], after[k]) for k in after if before[k] != after[k]} }')


def log_text():
    with open(log_path, errors='replace') as file:
        return file.read()


def state():
    return js(f'(() => {{ const w = Main.layoutManager.getWorkAreaForMonitor(Main.layoutManager.primaryIndex); '
              f'{find}return [Main.uiGroup.get_n_children(), Main.layoutManager._trackedActors.length, '
              '[w.x, w.y, w.width, w.height], !!find(Main.uiGroup, "liquidDock"), '
              'Main.ctrlAltTabManager._items.length]; })()')


def ext_state():
    return js(f'Main.extensionManager.lookup("{uuid}").state')


def toggle(on):
    js(f'Main.extensionManager.{"enable" if on else "disable"}Extension("{uuid}"); true')
    wait(lambda: ext_state() == (1 if on else 2))
    time.sleep(1.5)


# A stand-in liquid-mini. It records its arguments; files in CONTROL say how it behaves.
CONTROL = os.path.join(out, 'mini')
STAND_IN = """#!/usr/bin/python3
import json, os, sys, time
control = %r
args = sys.argv[1:]
with open(os.path.join(control, 'calls'), 'a') as file:
    file.write(json.dumps(args) + chr(10))
running = os.path.join(control, 'running')
if args == ['--background']:
    if os.path.exists(running):
        sys.exit(0)
    if os.path.exists(os.path.join(control, 'broken')):
        time.sleep(600)
    time.sleep(1.5)
    with open(running, 'w') as file:
        file.write(str(os.getpid()))
    time.sleep(600)
elif len(args) == 2 and args[0] == '--play':
    if os.path.exists(os.path.join(control, 'slowplay')):
        time.sleep(600)
    sys.exit(0 if os.path.exists(running) else 1)
elif len(args) == 2 and args[0] == '--search':
    if not os.path.exists(running):
        sys.exit(1)
    query = args[1]
    song = lambda n, title: {'id': 'abcdefgh_-%%d' %% n, 'title': title, 'artist': 'Artist %%d' %% n}
    if query == 'none':
        print('[]')
    elif query == 'fail':
        sys.exit(2)
    elif query == 'junk':
        print('not json')
    elif query == 'badid':
        print(json.dumps([{'id': '--background', 'title': 'x', 'artist': 'y'}]))
    elif query == 'nine':
        print(json.dumps([song(n, 'x') for n in range(9)]))
    elif query == 'huge':
        print(json.dumps([song(1, 'x' * 200000)]))
    elif query == 'hang':
        time.sleep(600)
    else:
        if query == 'slow':
            time.sleep(4)
        print(json.dumps([song(1, query + ' first'), song(2, '<b>' + query + '</b> second')]))
else:
    sys.exit(64)
""" % CONTROL


def install_stand_in(folder):
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, 'liquid-mini')
    with open(path, 'w') as file:
        file.write(STAND_IN)
    os.chmod(path, 0o755)
    return path


def mini_calls():
    try:
        with open(os.path.join(CONTROL, 'calls')) as file:
            return [json.loads(line) for line in file]
    except FileNotFoundError:
        return []


def new_calls(seen):
    return mini_calls()[seen:]


def alive():
    try:
        with open(os.path.join(CONTROL, 'running')) as file:
            os.kill(int(file.read()), 0)
        return True
    except (OSError, ValueError):
        return False


def stop_player():
    path = os.path.join(CONTROL, 'running')
    if alive():
        with open(path) as file:
            os.kill(int(file.read()), 9)
    if os.path.exists(path):
        os.remove(path)


def press(*names):
    for name in names:
        keyval = f'imports.gi.Clutter.KEY_{name}'
        for state in ('PRESSED', 'RELEASED'):
            js(f'liquidKeyboard.notify_keyval(imports.gi.GLib.get_monotonic_time(), {keyval}, '
               f'imports.gi.Clutter.KeyState.{state}); true')
            time.sleep(0.05)
    time.sleep(0.4)


def query(text):
    """Replaces the entry's text by typing, and presses Enter."""
    actor('liquidDockSearchEntry', 'a.clutter_text.set_selection(0, -1) ?? true')
    press(*('minus' if c == '-' else c for c in text), 'Return')


def rows():
    """The text of every row of the popup."""
    return actor('liquidDockSearchResults', '(() => { const texts = x => x.text !== undefined ? [x.text] '
                 ': x.get_children().flatMap(texts); return a.get_children().map(row => '
                 'texts(row).filter(t => t)); })()')


def opened():
    return actor('liquidDockSearchEntry', 'a.mapped')


def focused(name, inner=''):
    return actor(name, f'a{inner}.has_key_focus()')


def focus(name):
    actor(name, 'a.grab_key_focus() ?? true')


def found(word):
    return [[f'{word} first', 'Artist 1'], [f'<b>{word}</b> second', 'Artist 2']]


def screenshot(name, crop=None):
    path = os.path.join(out, name)
    ok, used = call('org.gnome.Shell.Screenshot', '/org/gnome/Shell/Screenshot',
                    'org.gnome.Shell.Screenshot', 'Screenshot',
                    GLib.Variant('(bbs)', (False, False, path)))
    if crop:
        GdkPixbuf.Pixbuf.new_from_file(used).new_subpixbuf(*crop).savev(path, 'png', [], [])


def check_media():
    shown = 'a.visible'
    can = '[a.reactive, a.can_focus]'
    icon = 'a.child.icon_name'
    buttons = ('liquidDockPrevious', 'liquidDockPlay', 'liquidDockNext')
    js('globalThis.liquidKeyboard = global.stage.context.get_backend().get_default_seat()'
       '.create_virtual_device(imports.gi.Clutter.InputDeviceType.KEYBOARD_DEVICE); true')
    os.makedirs(CONTROL, exist_ok=True)
    local = install_stand_in(os.path.expanduser('~/.local/bin'))

    point('no-player-no-transport', actor('liquidDockTransport', shown) is False
          and actor('liquidDockSearch', shown) is True, 'three hidden, search shown')

    alpha = Player('alpha', 'Alpha')
    point('transport-shown', wait(lambda: actor('liquidDockTransport', shown)))
    point('icon-playing', wait(lambda: actor('liquidDockPlay', icon) == 'media-playback-pause-symbolic'))
    names = [actor(n, 'a.accessible_name') for n in (*buttons, 'liquidDockSearch')]
    point('accessible-names', names == ['Previous track', 'Pause', 'Next track', 'Search songs'], str(names))
    got = [actor(n, can) for n in buttons]
    point('previous-next-insensitive', got == [[False, False], [True, True], [False, False]], str(got))
    click('liquidDockNext')
    click('liquidDockPrevious')
    point('insensitive-does-nothing', alpha.calls() == [], str(alpha.calls()))
    alpha.send('can CanGoNext 1')
    alpha.send('can CanGoPrevious 1')
    point('previous-next-sensitive', wait(lambda: all(actor(n, can) == [True, True] for n in buttons)))
    for name in buttons:
        click(name)
    point('buttons-drive-the-player', alpha.calls() == ['Previous', 'PlayPause', 'Next'], str(alpha.calls()))
    point('icon-paused', wait(lambda: actor('liquidDockPlay', icon) == 'media-playback-start-symbolic'
                              and actor('liquidDockPlay', 'a.accessible_name') == 'Play'))
    for name in buttons:
        focus(name)
        press('Return')
    point('buttons-work-by-keyboard', alpha.calls()[3:] == ['Previous', 'PlayPause', 'Next'],
          str(alpha.calls()))
    alpha.send('pause')
    beta = Player('beta', 'Beta')
    wait(lambda: chip() == 'Song Beta - Artist Beta')
    before = len(alpha.calls())
    click('liquidDockPlay')
    point('buttons-follow-the-chip', beta.calls() == ['PlayPause'] and len(alpha.calls()) == before,
          f'alpha={alpha.calls()} beta={beta.calls()}')
    beta.close()
    alpha.send('can CanGoNext 0')
    point('next-turns-insensitive-again', wait(lambda: actor('liquidDockNext', can) == [False, False]))
    alpha.close()
    point('transport-hidden-after-exit', wait(lambda: actor('liquidDockTransport', shown) is False))

    # No player, no chip and no copy of liquid-mini running.
    js('Main.overview.hide(); true')
    wait(lambda: not js('Main.overview.visible'))
    time.sleep(1)
    click('liquidDockSearch')
    point('popup-opens-with-focused-entry', opened() and focused('liquidDockSearchEntry', '.clutter_text'))
    query('harvest')
    point('searching-shown', rows() == [['Searching...']], str(rows()))
    point('search-starts-a-copy', wait(lambda: rows() == found('harvest'), 30), str(rows()))
    calls = mini_calls()
    point('background-then-retry', calls[0] == ['--search', 'harvest'] and calls.count(['--background']) == 1
          and calls[-1] == ['--search', 'harvest'], str(calls))
    screenshot('search.png')
    seen = len(mini_calls())
    move(*actor('liquidDockSearchResults', '(() => { const r = a.get_child_at_index(1); '
                'const [x, y] = r.get_transformed_position(); const [w, h] = r.get_transformed_size(); '
                'return [x + w / 2, y + h / 2]; })()'))
    for state_name in ('PRESSED', 'RELEASED'):
        js('liquidPointer.notify_button(imports.gi.GLib.get_monotonic_time(), 1, '
           f'imports.gi.Clutter.ButtonState.{state_name}); true')
        time.sleep(0.2)
    point('click-plays-and-closes', wait(lambda: new_calls(seen) == [['--play', 'abcdefgh_-2']])
          and not opened(), str(new_calls(seen)))

    move(100, 300)  # a row under the pointer would take the focus by hover
    focus('liquidDockSearch')
    press('Return')
    point('keyboard-opens-empty', opened() and rows() == [] and focused('liquidDockSearchEntry', '.clutter_text')
          and actor('liquidDockSearchEntry', 'a.text') == '', str(rows()))
    seen = len(mini_calls())
    query('-x')
    point('leading-dash-is-the-query', wait(lambda: rows() == found('-x'))
          and new_calls(seen) == [['--search', '-x']], str(new_calls(seen)))
    press('Down')
    seen = len(mini_calls())
    press('Return')
    point('enter-on-a-row-plays-and-closes', wait(lambda: new_calls(seen) == [['--play', 'abcdefgh_-1']])
          and not opened(), str(new_calls(seen)))

    click('liquidDockSearch')
    query('none')
    point('no-results-shown', wait(lambda: rows() == [['No results']]), str(rows()))
    for word in ('fail', 'junk', 'badid', 'nine', 'huge'):
        query(word)
        point(f'failure-shown-{word}', wait(lambda: rows() == [['Search failed']], 25), str(rows()))
    started = time.monotonic()
    query('hang')
    point('hung-search-ends', wait(lambda: rows() == [['Search failed']], 45),
          f'{time.monotonic() - started:.0f} s, {rows()}')
    hung = subprocess.run(['pgrep', '-af', 'liquid-mini --search'], capture_output=True, text=True).stdout
    point('no-client-left', not hung, repr(hung))

    seen = len(mini_calls())
    query('slow')
    query('fast')
    time.sleep(5)
    point('stale-search-ignored', rows() == found('fast'), f'{rows()} {new_calls(seen)}')
    query('slow')
    press('Escape')
    point('escape-closes', not opened())
    click('liquidDockSearch')
    time.sleep(5)
    point('closed-search-ignored', rows() == [], str(rows()))
    point('player-survives-cancelling', alive())
    press('Escape')

    # disable() with the popup open and a search running.
    click('liquidDockSearch')
    query('slow')
    toggle(False)
    seen = len(mini_calls())
    time.sleep(5)
    point('disable-mid-search', actor('liquidDockSearchEntry', 'true') is None and not new_calls(seen)
          and alive() and not js('Main.actionMode & imports.gi.Shell.ActionMode.POPUP'), str(new_calls(seen)))
    toggle(True)

    # disable() with a play request that does not return.
    open(os.path.join(CONTROL, 'slowplay'), 'w').close()
    click('liquidDockSearch')
    query('held')
    wait(lambda: rows() == found('held'))
    press('Down')
    press('Return')

    def playing():
        return subprocess.run(['pgrep', '-f', 'liquid-mini --play'], capture_output=True).returncode == 0

    started = wait(playing)
    toggle(False)
    point('disable-ends-the-play', started and wait(lambda: not playing(), 3))  # RUN_MS is 12 s
    toggle(True)
    os.remove(os.path.join(CONTROL, 'slowplay'))

    # No copy and one that never answers: the retries end. Then disable() between two retries.
    stop_player()
    open(os.path.join(CONTROL, 'broken'), 'w').close()
    click('liquidDockSearch')
    started = time.monotonic()
    query('never')
    point('retries-are-bounded', wait(lambda: rows() == [['Search failed']], 40),
          f'{time.monotonic() - started:.0f} s')
    query('again')
    time.sleep(2)
    toggle(False)
    seen = len(mini_calls())
    time.sleep(4)
    point('disable-stops-retries', not new_calls(seen), str(new_calls(seen)))
    toggle(True)
    subprocess.run(['pkill', '-f', 'liquid-mini --background'])
    os.remove(os.path.join(CONTROL, 'broken'))

    # Without ~/.local/bin/liquid-mini the one in PATH is used.
    os.remove(local)
    click('liquidDockSearch')
    query('lost')
    point('not-installed-fails', wait(lambda: rows() == [['Search failed']]), str(rows()))
    folder = os.path.join(CONTROL, 'bin')
    install_stand_in(folder)
    js(f'imports.gi.GLib.setenv("PATH", {json.dumps(folder)} + ":" + imports.gi.GLib.getenv("PATH"), true)')
    query('path')
    point('found-in-path', wait(lambda: rows() == found('path'), 30), str(rows()))
    press('Escape')

    every = mini_calls()
    plain = [c for c in every if not c or c[0] not in ('--background', '--search', '--play')]
    point('plain-liquid-mini-never-called', every and not plain, f'{len(every)} calls, {plain} without a command')
    stop_player()


if not wait(lambda: js('!Main.layoutManager._startingUp'), 90):
    print('FAIL shell: did not come up')
    sys.exit(3)

streams = []
try:
    version = subprocess.check_output(['gnome-shell', '--version'], text=True).strip()
    dock = 'Main.extensionManager.lookup("ubuntu-dock@ubuntu.com")?.state'
    wait(lambda: js(f'[Main.extensionManager.lookup("{uuid}")?.state, {dock}]') == [1, 1], 30)
    got = js(f'[Main.extensionManager.lookup("{uuid}")?.state, {dock}, Main.sessionMode.currentMode]')
    point('enabled', re.search(r' 50\.', version) and got == [1, 1, 'ubuntu'], f'{version} {got}')
    js('Main.overview.hide(); true')
    wait(lambda: not js('Main.overview.visible'))
    time.sleep(2)
    js("import('resource:///org/gnome/shell/ui/status/volume.js').then(m => globalThis.liquidVolume = m); true")
    js('globalThis.liquidPointer = global.stage.context.get_backend().get_default_seat()'
       '.create_virtual_device(imports.gi.Clutter.InputDeviceType.POINTER_DEVICE); true')

    point('no-player-chip-hidden', chip() == '', repr(chip()))
    point('no-mini-app-button-hidden', actor('liquidDockMini', 'a.visible') is False)

    pactl('set-sink-volume', 'test', '70%')
    for name, app_id in (('Alpha', 'org.alpha'), ('Beta', None), ('Unrelated', 'org.gamma'),
                         ('Delta', 'org.delta.one'), ('Delta', 'org.delta.two'),
                         ('Echo', 'org.echo'), ('Echo two', 'org.echo')):
        extra = [f'--property=application.id={app_id}'] if app_id else []
        streams.append(subprocess.Popen(['pacat', f'--client-name={name}', *extra, '/dev/zero']))
        time.sleep(0.3)  # PulseAudio refuses a burst of connections
    point('seven-streams', wait(lambda: len(inputs()) == 8), str(inputs()))
    time.sleep(1)
    keys = [k for k in inputs() if k != 'SINK']
    for key in keys:
        set_input(key, 50)
    note(f'start: {inputs()}')
    a, b, g = 'Alpha|org.alpha', 'Beta', 'Unrelated|org.gamma'

    beta = Player('beta', 'Beta', playing=False)
    alpha = Player('alpha', 'Alpha')
    point('chip-shows-playing', wait(lambda: chip() == 'Song Alpha - Artist Alpha'), repr(chip()))

    alpha.send('title Next Track')
    point('chip-follows-a-new-track', wait(lambda: chip() == 'Next Track - Artist Alpha'), repr(chip()))
    alpha.send('title Song Alpha')
    wait(lambda: chip() == 'Song Alpha - Artist Alpha')

    move(*centre('liquidDockChip'))
    js(f'(() => {{ {find}globalThis.liquidEvents = []; globalThis.liquidChip = find(Main.uiGroup, "liquidDockChip"); '
       'globalThis.liquidSpy = liquidChip.connect("captured-event", (o, e) => { '
       'if (e.type() === imports.gi.Clutter.EventType.SCROLL) liquidEvents.push('
       '[e.get_scroll_direction(), e.get_scroll_direction() === 4 ? e.get_scroll_delta()[1] : 0, e.get_flags()]); return false; }); return true; })()')
    notch('one-notch-down-is-2', 'DOWN', {a: 48})
    events = js('liquidEvents.splice(0)')
    point('one-notch-events', len(events) == 2,
          f'[direction, dy, flags] (4 = smooth, 32 = emulated): {events}')
    notch('one-notch-up-is-2', 'UP', {a: 50})
    notch('ten-fast-notches-are-20', 'DOWN', {a: 30}, 10)
    set_input(a, 99)
    notch('clamp-100', 'UP', {a: 100}, 3)
    set_input(a, 1)
    notch('clamp-0', 'DOWN', {a: 0}, 3)
    set_input(a, 130)
    notch('amplified-up-unchanged', 'UP', {})
    notch('amplified-down-clamps-to-100', 'DOWN', {a: 100})
    set_input(a, 50)

    # A smooth source (touchpad, fine wheel): fractions add up, 2 points per whole unit.
    move(*centre('liquidDockChip'))
    js('liquidEvents.splice(0); true')
    before = inputs()
    for _ in range(8):
        js('liquidPointer.notify_scroll_continuous(imports.gi.GLib.get_monotonic_time(), 0, 2.5, '
           'imports.gi.Clutter.ScrollSource.FINGER, imports.gi.Clutter.ScrollFinishFlags.NONE); true')
        time.sleep(0.1)
    time.sleep(1)
    events = js('liquidEvents.splice(0)')
    units = sum(e[1] for e in events if e[0] == 4 and not e[2] & 32)
    after = inputs()
    note(f'smooth: units {units} events {events}\n  before: {before}\n  after:  {after}')
    point('smooth-scroll', units >= 1 and after == {**before, a: before[a] - 2 * int(units + 1e-6)},
          f'{len(events)} events, {units} units down, alpha {before[a]} -> {after[a]}')
    js('liquidChip.disconnect(liquidSpy); true')
    set_input(a, 50)

    click('liquidDockChip')
    point('click-pauses', alpha.calls() == ['PlayPause'] and beta.calls() == [],
          f'alpha={alpha.calls()} beta={beta.calls()}')
    point('paused-player-stays', chip() == 'Song Alpha - Artist Alpha', repr(chip()))
    click('liquidDockChip')
    point('click-plays', alpha.calls() == ['PlayPause', 'PlayPause'], f'alpha={alpha.calls()}')

    alpha.send('pause')
    beta.send('play')
    point('chip-follows-playing', wait(lambda: chip() == 'Song Beta - Artist Beta'), repr(chip()))
    notch('only-beta-moves', 'DOWN', {b: 48})
    alpha.close()
    beta.close()
    point('no-player-after-exit-chip-hidden', wait(lambda: chip() == ''), repr(chip()))

    for label, args, expected in (
            ('match-by-application-id', ('gamma', 'Gamma Player', 'org.gamma'), {g: 48}),
            ('two-streams-of-one-app-both-move', ('echo', 'Echo', 'org.echo'),
             {'Echo|org.echo': 48, 'Echo two|org.echo': 48}),
            ('no-match-moves-nothing', ('nobody', 'Nobody'), {}),
            ('two-apps-match-moves-nothing', ('delta', 'Delta'), {})):
        player = Player(*args)
        wait(lambda: chip())
        notch(label, 'DOWN', expected)
        player.close()
    # Every Chromium-based browser takes this bus name: it must not reach another browser.
    streams.append(subprocess.Popen(['pacat', '--client-name=Chromium', '/dev/zero']))
    wait(lambda: 'Chromium' in inputs())
    set_input('Chromium', 50)
    player = Player('chromium.instance1', 'Google Chrome')
    wait(lambda: chip() == 'Song Google Chrome - Artist Google Chrome')
    notch('chrome-bus-name-leaves-chromium-alone', 'DOWN', {})
    player.close()
    lines = [line for line in log_text().splitlines() if 'Liquid dock:' in line]
    point('mismatch-logged', any('no stream matches' in line for line in lines)
          and any('different apps' in line for line in lines), ' / '.join(sorted(set(lines))))

    marker = os.path.join(out, 'mini-launched')
    if os.path.exists(marker):
        os.remove(marker)
    apps = os.path.expanduser('~/.local/share/applications')
    os.makedirs(apps, exist_ok=True)
    with open(os.path.join(apps, 'liquid-mini.desktop'), 'w') as file:
        file.write(f'[Desktop Entry]\nType=Application\nName=Fake mini\nExec=/usr/bin/touch {marker}\n')
    point('mini-app-button-shown', wait(lambda: actor('liquidDockMini', 'a.visible'), 30))
    click('liquidDockMini')
    point('mini-button-launches', wait(lambda: os.path.exists(marker)), 'stand-in liquid-mini.desktop ran')

    check_media()

    # Disable and enable again and again: the same state every time.
    enabled = state()
    toggle(False)
    disabled = state()
    seen = [(enabled, disabled)]
    for _ in range(3):
        toggle(True)
        on = state()
        toggle(False)
        seen.append((on, state()))
    point('disable-removes', disabled[3] is False and enabled[1] - disabled[1] == 1
          and disabled[2][3] - enabled[2][3] == 48, f'enabled={enabled} disabled={disabled}')
    point('cycles-leave-nothing', all(pair == (enabled, disabled) for pair in seen), f'{seen}')
    # While disabled: everything it listened to still changes.
    length = len(log_text())
    ghost = Player('ghost', 'Alpha')
    ghost.send('pause')
    ghost.close()
    os.remove(os.path.join(apps, 'liquid-mini.desktop'))
    time.sleep(3)
    fresh = log_text()[length:]
    ours = [line for line in fresh.splitlines() if uuid in line or 'Liquid dock' in line or 'St.' in line]
    point('quiet-while-disabled', not ours, f'{len(ours)} lines about it in {len(fresh)} new log bytes {ours}')
    toggle(True)
    point('enabled-again', ext_state() == 1 and state() == enabled, f'{state()}')

    with open(os.path.join(apps, 'liquid-mini.desktop'), 'w') as file:
        file.write('[Desktop Entry]\nType=Application\nName=Fake mini\nExec=true\n')
    wait(lambda: actor('liquidDockMini', 'a.visible'), 30)
    # The same with a player present, as at a screen lock and unlock.
    set_input(a, 50)
    player = Player('alpha', 'Alpha')
    wait(lambda: chip())
    toggle(False)
    length = len(log_text())
    player.send('pause')
    player.send('play')
    point('quiet-with-live-player', uuid not in log_text()[length:] and 'St.' not in log_text()[length:]
          and state() == disabled, f'{state()}')
    toggle(True)
    point('chip-back-at-enable', chip() == 'Song Alpha - Artist Alpha', repr(chip()))
    notch('one-notch-after-re-enable-is-2', 'DOWN', {a: 48})
    toggle(False)
    length = len(log_text())
    player.close()
    time.sleep(2)
    ours = [line for line in log_text()[length:].splitlines() if uuid in line or 'St.' in line]
    point('player-exit-while-disabled-quiet', not ours, f'{ours}')
    toggle(True)
    point('chip-hidden-after-that', chip() == '', repr(chip()))

    player = Player('alpha', 'Alpha', title='Harvest Moon')
    wait(lambda: chip())
    wait(lambda: js(dock) == 1)
    js('Main.overview.hide(); true')
    wait(lambda: not js('Main.overview.visible'))
    move(640, 300)
    time.sleep(3)
    shot = os.path.join(out, 'shot.png')
    ok, used = call('org.gnome.Shell.Screenshot', '/org/gnome/Shell/Screenshot',
                    'org.gnome.Shell.Screenshot', 'Screenshot',
                    GLib.Variant('(bbs)', (False, False, shot)))
    image = GdkPixbuf.Pixbuf.new_from_file(used)
    pixels, stride, channels = image.get_pixels(), image.get_rowstride(), image.get_n_channels()
    art = open(os.path.join(os.path.expanduser('~/.local/share/gnome-shell/extensions'), uuid, 'art.js')).read()
    palette = json.loads(re.search(r'PALETTE = (\{.*?\});', art)[1])
    boxes = actor('liquidDock', 'a.get_children().filter(c => c.rows).map(c => '
                  '[...c.get_transformed_position(), ...c.get_transformed_size(), c.cell])')
    for side, (x, y, w, h, k) in zip(('LEFT', 'RIGHT'), boxes):
        rows = re.findall(r"'([^']*)'", re.search(rf'{side} = \[(.*?)\];', art, re.S)[1])
        total = wrong = 0
        for row, letters in enumerate(rows):
            for column, letter in enumerate(letters):
                if letter == '.':
                    continue
                rgb = palette[letter].to_bytes(3, 'big')
                for dy in range(k):
                    for dx in range(k):
                        offset = (int(y) + row * k + dy) * stride + (int(x) + column * k + dx) * channels
                        total += 1
                        wrong += pixels[offset:offset + 3] != rgb
        point(f'art-{side.lower()}-on-screen', k >= 1 and total and not wrong and (w, h) == (24 * k, 18 * k),
              f'at {x},{y} {w}x{h} scale {k}: {wrong} of {total} opaque pixels differ')
    left, right = boxes
    point('art-inset-5px-both-ends', left[0] == 5 and 1280 - (right[0] + right[2]) == 5,
          f'left {left[0]}, right {1280 - (right[0] + right[2])}')
    strip = actor('liquidDock', '[...a.get_transformed_position(), ...a.get_transformed_size()]')
    point('strip-full-width-bottom', strip == [0, 752, 1280, 48], f'{strip}, work area {state()[2]}')
    screenshot('strip.png', (0, 752, 1280, 48))

    fullscreen = subprocess.Popen(
        [sys.executable, '-c',
         'import gi; gi.require_version("Gtk", "4.0"); from gi.repository import Gtk, GLib\n'
         'w = Gtk.Window(); w.fullscreen(); w.present(); GLib.MainLoop().run()'],
        env={**os.environ, 'WAYLAND_DISPLAY': 'wayland-0', 'GDK_BACKEND': 'wayland'},
        stdout=open(os.path.join(out, 'fullscreen.log'), 'w'), stderr=subprocess.STDOUT)
    if wait(lambda: js('Main.layoutManager.primaryMonitor.inFullscreen'), 20):
        point('fullscreen-hides-strip', wait(lambda: actor('liquidDock', 'a.visible') is False))
        fullscreen.kill()
        point('fullscreen-ends-strip-back', wait(lambda: actor('liquidDock', 'a.visible') is True))
    else:
        print('NOT RUN fullscreen: no fullscreen window (see fullscreen.log)')
        fullscreen.kill()
    player.close()
except Exception as error:
    import traceback
    traceback.print_exc(file=sys.stdout)
    point('checks-ran', False, repr(error))
finally:
    for process in streams:
        process.kill()

time.sleep(1)
text = log_text()
bad = [line for line in text.splitlines() if re.search(r'JS ERROR|-CRITICAL \*\*', line)]
mine = text.count(uuid)
disposed = text.count('already disposed')
point('no-extension-js-error', text and not mine and not disposed,
      f'{uuid} named {mine} times in shell.log, {disposed} uses of a disposed object; '
      f'{len(bad)} error or critical lines in all')
for line in bad:
    print('  log:', line)
print(f'{sum(results)} of {len(results)} passed')
sys.exit(0 if all(results) else 1)
