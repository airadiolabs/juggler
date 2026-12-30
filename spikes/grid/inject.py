"""Inject evdev key combos through GNOME's compositor (org.gnome.Mutter.RemoteDesktop).
Usage: inject.py [--gap ms] combo [combo ...]   combo like 'ctrl+m', 'alt+f4', 'f1', 'sleep:500'
Keys go through the compositor exactly as a physical keyboard would, so desktop shortcuts apply."""
import sys, time
from gi.repository import Gio, GLib

CODES = {'esc': 1, 'tab': 15, 'enter': 28, 'kpenter': 96, 'ctrl': 29, 'alt': 56, 'shift': 42,
         'space': 57, 'print': 99, 'm': 50, 'j': 36, 's': 31, 'a': 30, 'v': 47, 'x': 45,
         'equal': 13, 'minus': 12, 'super': 125, 'home': 102, 'end': 107, 'up': 103, 'down': 108}
for i, ch in enumerate('qwertyuiop'):
    CODES[ch] = 16 + i
for i, ch in enumerate('asdfghjkl'):
    CODES[ch] = 30 + i
for i, ch in enumerate('zxcvbnm'):
    CODES[ch] = 44 + i
for i, ch in enumerate('1234567890'):
    CODES[ch] = 2 + i
CODES['backspace'] = 14
CODES.update({'pgup': 104, 'pgdn': 109, 'insert': 110, 'delete': 111, 'slash': 53})
CODES['left'], CODES['right'] = 105, 106
for i in range(1, 11):
    CODES[f'f{i}'] = 58 + i
CODES['f11'], CODES['f12'] = 87, 88

bus = Gio.bus_get_sync(Gio.BusType.SESSION)
rd = Gio.DBusProxy.new_sync(bus, 0, None, 'org.gnome.Mutter.RemoteDesktop',
                            '/org/gnome/Mutter/RemoteDesktop', 'org.gnome.Mutter.RemoteDesktop', None)
path = rd.call_sync('CreateSession', None, 0, -1, None).unpack()[0]
s = Gio.DBusProxy.new_sync(bus, 0, None, 'org.gnome.Mutter.RemoteDesktop', path,
                           'org.gnome.Mutter.RemoteDesktop.Session', None)
s.call_sync('Start', None, 0, -1, None)

def key(code, down):
    s.call_sync('NotifyKeyboardKeycode', GLib.Variant('(ub)', (code, down)), 0, -1, None)

args = sys.argv[1:]
gap = 0.15
if args and args[0] == '--gap':
    gap = float(args[1]) / 1000; args = args[2:]
for combo in args:
    if combo.startswith('sleep:'):
        time.sleep(int(combo[6:]) / 1000); continue
    parts = [CODES[p] for p in combo.lower().split('+')]
    for c in parts: key(c, True)
    for c in reversed(parts): key(c, False)
    if gap: time.sleep(gap)
s.call_sync('Stop', None, 0, -1, None)
