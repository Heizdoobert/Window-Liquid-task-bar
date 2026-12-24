#!/usr/bin/env python3
"""A made-up MPRIS player. Usage: fake_mpris.py NAME IDENTITY DESKTOP_ENTRY TITLE ARTIST

Reads "play", "pause", "title X", "can PROPERTY 0|1" and "quit" lines on stdin; prints each method
it is asked to run.
"""
import sys

from gi.repository import Gio, GLib

name, identity, entry, title, artist = sys.argv[1:6]
XML = """<node>
 <interface name="org.mpris.MediaPlayer2">
  <method name="Raise"/>
  <property name="Identity" type="s" access="read"/>
  <property name="DesktopEntry" type="s" access="read"/>
  <property name="CanRaise" type="b" access="read"/>
 </interface>
 <interface name="org.mpris.MediaPlayer2.Player">
  <method name="PlayPause"/>
  <method name="Next"/>
  <method name="Previous"/>
  <property name="PlaybackStatus" type="s" access="read"/>
  <property name="Metadata" type="a{sv}" access="read"/>
  <property name="CanPlay" type="b" access="read"/>
  <property name="CanGoNext" type="b" access="read"/>
  <property name="CanGoPrevious" type="b" access="read"/>
 </interface>
</node>"""
PATH = '/org/mpris/MediaPlayer2'
PLAYER = 'org.mpris.MediaPlayer2.Player'
status = 'Paused'
can = {'CanPlay': True, 'CanGoNext': False, 'CanGoPrevious': False}
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
loop = GLib.MainLoop()


def get(_bus, _sender, _path, _iface, prop):
    values = {
        'Identity': GLib.Variant('s', identity),
        'DesktopEntry': GLib.Variant('s', entry),
        'CanRaise': GLib.Variant('b', False),
        'PlaybackStatus': GLib.Variant('s', status),
        'Metadata': GLib.Variant('a{sv}', {
            'xesam:title': GLib.Variant('s', title),
            'xesam:artist': GLib.Variant('as', [artist])}),
        **{key: GLib.Variant('b', value) for key, value in can.items()},
    }
    return values[prop]


def set_status(value):
    global status
    status = value
    changed = {'PlaybackStatus': GLib.Variant('s', status)}
    bus.emit_signal(None, PATH, 'org.freedesktop.DBus.Properties', 'PropertiesChanged',
                    GLib.Variant('(sa{sv}as)', (PLAYER, changed, [])))


def set_title(value):
    global title
    title = value
    changed = {'Metadata': get(None, None, None, None, 'Metadata')}
    bus.emit_signal(None, PATH, 'org.freedesktop.DBus.Properties', 'PropertiesChanged',
                    GLib.Variant('(sa{sv}as)', (PLAYER, changed, [])))


def set_can(prop, value):
    can[prop] = value == '1'
    changed = {prop: GLib.Variant('b', can[prop])}
    bus.emit_signal(None, PATH, 'org.freedesktop.DBus.Properties', 'PropertiesChanged',
                    GLib.Variant('(sa{sv}as)', (PLAYER, changed, [])))


def call(_bus, _sender, _path, _iface, method, _args, invocation):
    print(method, flush=True)
    if method == 'PlayPause':
        set_status('Paused' if status == 'Playing' else 'Playing')
    invocation.return_value(None)


def command(channel, _condition):
    line = sys.stdin.readline().strip()
    if line == 'play':
        set_status('Playing')
    elif line == 'pause':
        set_status('Paused')
    elif line.startswith('title '):
        set_title(line[len('title '):])
    elif line.startswith('can '):
        set_can(*line.split()[1:])
    else:
        loop.quit()
        return False
    return True


for interface in Gio.DBusNodeInfo.new_for_xml(XML).interfaces:
    bus.register_object(PATH, interface, call, get, None)
Gio.bus_own_name_on_connection(bus, f'org.mpris.MediaPlayer2.{name}',
                               Gio.BusNameOwnerFlags.NONE, None, None)
GLib.io_add_watch(sys.stdin, GLib.IO_IN | GLib.IO_HUP, command)
loop.run()
