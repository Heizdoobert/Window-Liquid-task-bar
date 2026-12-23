#!/usr/bin/env python3
"""Checks a running headless GNOME Shell. Exit 0 pass, 1 fail, 3 shell never up."""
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
shot = os.path.join(out, 'shot.png')
log = os.path.join(out, 'shell.log')
bus = Gio.bus_get_sync(Gio.BusType.SESSION)


def call(dest, path, iface, method, args):
    return bus.call_sync(dest, path, iface, method, args, None,
                         Gio.DBusCallFlags.NONE, 15000, None).unpack()


def evaluate(code):
    ok, result = call('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell',
                      'Eval', GLib.Variant('(s)', (code,)))
    if not ok:
        raise RuntimeError(f'Eval failed: {result!r} for {code!r}')
    return json.loads(result) if result else None


def wait(what, probe, seconds=60):
    end = time.monotonic() + seconds
    last = None
    while time.monotonic() < end:
        try:
            value = probe()
            if value:
                return value
        except Exception as error:  # not there yet
            last = error
        if not os.path.exists(f'/proc/{shell_pid}/stat') or \
                open(f'/proc/{shell_pid}/stat').read().split(') ')[1][0] == 'Z':
            raise TimeoutError(f'{what}: gnome-shell exited')
        time.sleep(0.5)
    raise TimeoutError(f'{what}: timed out ({last})')


results = {}


def point(name, passed, detail):
    results[name] = passed
    print(f'{"PASS" if passed else "FAIL"} {name}: {detail}', flush=True)


try:
    wait('org.gnome.Shell', lambda: evaluate('1 + 1') == 2)
    wait('startup', lambda: evaluate('!Main.layoutManager._startingUp'))
except TimeoutError as error:
    print(f'FAIL shell: {error}')
    sys.exit(3)

ext = f'Main.extensionManager.lookup({json.dumps(uuid)})'
try:
    # 1. Version 50 and the extension active (ExtensionState.ACTIVE is 1).
    version = subprocess.check_output(['gnome-shell', '--version'], text=True).strip()
    # Ubuntu mode's own extensions load one after another: wait for the dock too.
    dock = 'Main.extensionManager.lookup("ubuntu-dock@ubuntu.com")?.state'
    try:
        wait('extensions', lambda: evaluate(f'[{ext}?.state, {dock}]') == [1, 1], 30)
    except TimeoutError:
        pass
    state = evaluate(f'[{ext}?.state ?? null, String({ext}?.error ?? ""), Main.sessionMode.currentMode, '
                     'Array.from(Main.extensionManager.getUuids()).filter('
                     'u => Main.extensionManager.lookup(u).state === 1)]')
    point('version-and-enabled',
          bool(re.search(r' 50\.', version)) and state[0] == 1
          and state[2] == 'ubuntu' and 'ubuntu-dock@ubuntu.com' in state[3],
          f'{version}; state={state[0]} error={state[1]!r} mode={state[2]} active={state[3]}')

    # 2. The actor is in the picture with the overview closed.
    evaluate('Main.overview.hide(); true')
    wait('overview closed', lambda: evaluate('!Main.overview.visible'), 20)
    time.sleep(2)
    box = evaluate(f'(() => {{ const a = {ext}.stateObj.actor; '
                   'const [x, y] = a.get_transformed_position(); '
                   'const [w, h] = a.get_transformed_size(); '
                   'return [x, y, w, h, a.mapped]; })()')
    centre = (box[0] + box[2] / 2, box[1] + box[3] / 2)
    ok, used = call('org.gnome.Shell.Screenshot', '/org/gnome/Shell/Screenshot',
                    'org.gnome.Shell.Screenshot', 'Screenshot',
                    GLib.Variant('(bbs)', (False, False, shot)))
    image = GdkPixbuf.Pixbuf.new_from_file(used)
    offset = int(centre[1]) * image.get_rowstride() + int(centre[0]) * image.get_n_channels()
    pixel = tuple(image.get_pixels()[offset:offset + 3])
    overview = evaluate('Main.overview.visible')
    point('screenshot',
          ok and not overview and box[4] and pixel == (255, 0, 255)
          and image.get_width() == 1280 and image.get_height() == 800,
          f'{image.get_width()}x{image.get_height()} actor={box[:4]} pixel={pixel} overview={overview}')

    # 3. A scroll from a virtual pointer reaches the actor.
    count = f'{ext}.stateObj.scrollCount'
    before = evaluate(count)
    evaluate('globalThis.liquidPointer = global.stage.context.get_backend().get_default_seat()'
             '.create_virtual_device(imports.gi.Clutter.InputDeviceType.POINTER_DEVICE); true')

    def move():
        evaluate('globalThis.liquidPointer.notify_absolute_motion('
                 f'imports.gi.GLib.get_monotonic_time(), {centre[0]}, {centre[1]}); true')
        time.sleep(0.5)
        x, y = evaluate('global.get_pointer()')[:2]
        return abs(x - centre[0]) < 2 and abs(y - centre[1]) < 2

    # The first motion of a new virtual device can lose a coordinate: repeat it.
    wait('pointer on the actor', move, 10)
    evaluate('(() => { const Clutter = imports.gi.Clutter; '
             'globalThis.liquidPointer.notify_discrete_scroll(imports.gi.GLib.get_monotonic_time(), '
             'Clutter.ScrollDirection.DOWN, Clutter.ScrollSource.WHEEL); return true; })()')
    try:
        wait('scroll', lambda: evaluate(count) > before, 10)
    except TimeoutError:
        pass
    after = evaluate(count)
    point('scroll', after > before, f'counter {before} -> {after}')
except Exception as error:
    point('checks-ran', False, repr(error))

# 4. No JavaScript error that names the extension. The shell logs them as
# "JS ERROR" or as "...-CRITICAL **:" (a throwing enable() is only the latter),
# each followed by its stack.
time.sleep(1)
with open(log, errors='replace') as file:
    lines = file.read().splitlines()
blocks = []
inside = False
for line in lines:
    if re.search(r'JS ERROR|-CRITICAL \*\*', line):
        blocks.append([line])
        inside = True
    elif inside and (not line.strip() or line.startswith((' ', 'Stack trace:'))
                     or re.search(r'@(file|resource)://', line)):
        blocks[-1].append(line)
    else:
        inside = False
mine = [b for b in blocks if uuid in '\n'.join(b)]
point('no-extension-js-error', bool(lines) and not mine,
      f'{len(mine)} from {uuid}, {len(blocks) - len(mine)} other errors or criticals in shell.log')
for block in mine:
    print('\n'.join(block))

wanted = ('version-and-enabled', 'screenshot', 'scroll', 'no-extension-js-error')
sys.exit(0 if all(results.get(n) for n in wanted) and all(results.values()) else 1)
