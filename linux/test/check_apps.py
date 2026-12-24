#!/usr/bin/env python3
"""Checks liquid-dock's app buttons in a headless GNOME Shell (CHECK=.../check_apps.py run.sh ...)."""
import json
import os
import sys
import time

from gi.repository import Gio, GLib

uuid, out = sys.argv[1], sys.argv[2]
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
results = []


def js(code):
    ok, result = bus.call_sync('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell', 'Eval',
                               GLib.Variant('(s)', (code,)), None, Gio.DBusCallFlags.NONE, 15000, None).unpack()
    if not ok:
        raise RuntimeError(f'Eval failed: {result!r} for {code!r}')
    return json.loads(result) if result else None


def wait(probe, seconds=15):
    end = time.monotonic() + seconds
    while True:
        try:
            value = probe()
        except Exception as error:
            value = None
            print('  retry:', error)
        if value or time.monotonic() > end:
            return value
        time.sleep(0.3)


def point(name, passed, detail=''):
    results.append(bool(passed))
    print(f'{"PASS" if passed else "FAIL"} {name}: {detail}', flush=True)


FIND = ('const find = (a, n) => a.name === n ? a : a.get_children().map(c => find(c, n)).find(x => x); '
        'const all = find(Main.uiGroup, "liquidDockApps")?.get_children() ?? []; ')


def buttons():
    """[app ID, running, focused] of every button, left to right."""
    return js(f'(() => {{ {FIND}return all.map(b => [b.app.id.replace(".desktop", ""), '
              'b.dot.opacity > 0, b.has_style_class_name("focused")]); })()')


def of(app, expression):
    return js(f'(() => {{ {FIND}const b = all.find(b => b.app.id === "{app}.desktop"); return {expression}; }})()')


def click(app, button=1):
    def centre():
        point = of(app, '(() => { const [x, y] = b.get_transformed_position(); '
                        'const [w, h] = b.get_transformed_size(); return [x + w / 2, y + h / 2]; })()')
        return None not in point and point  # NaN until a new button is laid out

    x, y = wait(centre)
    for _ in range(3):  # the first motion of a new virtual device can lose a coordinate
        js(f'pointer.notify_absolute_motion(imports.gi.GLib.get_monotonic_time(), {x}, {y}); true')
        time.sleep(0.2)
    for state in ('PRESSED', 'RELEASED'):
        js(f'pointer.notify_button(imports.gi.GLib.get_monotonic_time(), {button}, '
           f'imports.gi.Clutter.ButtonState.{state}); true')
        time.sleep(0.15)


def windows(app):
    return of(app, 'b.app.get_windows().map(w => w.minimized)')


def toggle(on):
    js(f'Main.extensionManager.{"enable" if on else "disable"}Extension("{uuid}"); true')
    wait(lambda: js(f'Main.extensionManager.lookup("{uuid}").state') == (1 if on else 2))


apps = os.path.expanduser('~/.local/share/applications')
os.makedirs(apps, exist_ok=True)
program = os.path.join(out, 'window.py')
with open(program, 'w') as file:
    file.write('import sys, gi\ngi.require_version("Gtk", "4.0")\nfrom gi.repository import Gtk\n'
               'a = Gtk.Application(application_id=sys.argv[1])\n'
               'a.connect("activate", lambda a: Gtk.ApplicationWindow('
               'application=a, title=sys.argv[1], default_width=400, default_height=300).present())\na.run()\n')
for name in ('org.liquid.One', 'org.liquid.Two'):
    with open(os.path.join(apps, name + '.desktop'), 'w') as file:
        file.write(f'[Desktop Entry]\nType=Application\nName={name[-3:]}\nIcon=utilities-terminal\n'
                   f'Exec={sys.executable} {program} {name}\nActions=new-window;\n'
                   f'[Desktop Action new-window]\nName=New Window\nExec={sys.executable} {program} {name}\n')
one, two = 'org.liquid.One', 'org.liquid.Two'


def pin(*names):
    js(f'global.settings.set_strv("favorite-apps", {json.dumps([n + ".desktop" for n in names])}); true')


if not wait(lambda: js('!Main.layoutManager._startingUp'), 60):
    print('FAIL shell: did not come up')
    sys.exit(3)
try:
    # The dock is still loading when ours is up; disabled then, the shell's dash throws.
    for name in (uuid, 'ubuntu-dock@ubuntu.com'):
        wait(lambda: js(f'Main.extensionManager.lookup("{name}")?.state') == 1, 30)
    js('Main.extensionManager.disableExtension("ubuntu-dock@ubuntu.com"); Main.overview.hide(); true')
    wait(lambda: js('!Main.overview.visible'))
    js('globalThis.pointer = global.stage.context.get_backend().get_default_seat()'
       '.create_virtual_device(imports.gi.Clutter.InputDeviceType.POINTER_DEVICE); true')
    wait(lambda: js(f'!!imports.gi.Shell.AppSystem.get_default().lookup_app("{two}.desktop")'))

    pin(one)
    point('pinned-app-shown', wait(lambda: buttons() == [[one, False, False]]), buttons())
    click(one)
    point('click-starts-it', wait(lambda: buttons() == [[one, True, True]]), buttons())
    click(one)
    point('click-on-active-minimizes', wait(lambda: windows(one) == [True]), windows(one))
    click(one)
    point('click-again-restores', wait(lambda: windows(one) == [False] and buttons()[0][2]), windows(one))

    js(f'imports.gi.Shell.AppSystem.get_default().lookup_app("{two}.desktop").activate(); true')
    point('running-app-added-after-pinned',
          wait(lambda: buttons() == [[one, True, False], [two, True, True]]), buttons())
    click(one)
    point('click-switches', wait(lambda: buttons() == [[one, True, True], [two, True, False]]), buttons())
    click(one, 2)
    point('middle-click-opens-another', wait(lambda: len(windows(one)) == 2), windows(one))
    time.sleep(1)
    title = 'global.display.focus_window.get_id()'
    first = js(title)
    click(one)
    second = wait(lambda: js(title) != first and js(title))
    click(one)
    point('clicks-go-through-the-windows', second and wait(lambda: js(title) == first), [first, second])

    click(two, 3)
    point('right-click-menu', wait(lambda: of(two, 'b.menu?.isOpen')))
    time.sleep(0.5)
    shot = os.path.join(out, 'shot.png')
    bus.call_sync('org.gnome.Shell.Screenshot', '/org/gnome/Shell/Screenshot', 'org.gnome.Shell.Screenshot',
                  'Screenshot', GLib.Variant('(bbs)', (False, False, shot)), None, Gio.DBusCallFlags.NONE, 15000, None)
    of(two, 'b.menu._toggleFavoriteItem.activate(null) ?? true')
    point('menu-pins', wait(lambda: js('global.settings.get_strv("favorite-apps")') == [one + '.desktop', two + '.desktop']))
    pin(two, one)
    point('order-follows-pins', wait(lambda: [b[0] for b in buttons()] == [two, one]), buttons())

    menus = 'Main.uiGroup.get_children().filter(a => a.has_style_class_name?.("app-menu")).length'
    of(two, 'b.menu.open() ?? true')
    before = js(menus)
    toggle(False)
    point('disable-removes-buttons-and-menu', buttons() == [] and before == 1 and js(menus) == 0
          and not js('Main.actionMode & imports.gi.Shell.ActionMode.POPUP'), [before, js(menus)])
    pin(one)
    toggle(True)
    point('enable-brings-them-back', wait(lambda: [b[:2] for b in buttons()] == [[one, True], [two, True]]), buttons())
    for app in (one, two):
        of(app, 'b.app.request_quit()')
    point('closed-app-leaves-pinned-stays', wait(lambda: buttons() == [[one, False, False]]), buttons())
except Exception as error:
    point('checks-ran', False, repr(error))

time.sleep(1)
with open(os.path.join(out, 'shell.log'), errors='replace') as file:
    lines = [line for line in file.read().splitlines() if uuid in line or 'JS ERROR' in line and not line.startswith('DING:')]
point('no-js-error', not lines, lines[:5])
print(f'{sum(results)} of {len(results)} passed')
sys.exit(0 if all(results) else 1)
