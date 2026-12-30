"""Turn `juggler doctor` key names into inject.py combos (GNOME) or wtype arguments (cage).
usage: doctor_drive.py inject|wtype KEY...   prints one combo per line"""
import sys
NAMES = {'Esc': 'esc', 'Enter': 'enter', 'Tab': 'tab', 'Space': 'space', 'Backspace': 'backspace',
         'Del': 'delete', 'Ins': 'insert', 'Home': 'home', 'End': 'end', 'PgUp': 'pgup', 'PgDn': 'pgdn',
         'Up': 'up', 'Down': 'down', 'Left': 'left', 'Right': 'right', 'PrtSc': 'print'}
CHARS = {'?': ('shift', 'slash'), '-': (None, 'minus'), '=': (None, 'equal'), '+': ('shift', 'equal')}
XK = {'esc': 'Escape', 'enter': 'Return', 'tab': 'Tab', 'space': 'space', 'backspace': 'BackSpace',
      'delete': 'Delete', 'insert': 'Insert', 'home': 'Home', 'end': 'End', 'pgup': 'Prior', 'pgdn': 'Next',
      'up': 'Up', 'down': 'Down', 'left': 'Left', 'right': 'Right', 'print': 'Print', 'slash': 'question',
      'minus': 'minus', 'equal': 'equal'}

def parse(k):
    mods = []
    while True:
        for m in ('Ctrl-', 'Alt-', 'Shift-'):
            if k.startswith(m) and len(k) > len(m):
                mods.append(m[:-1].lower()); k = k[len(m):]; break
        else:
            break
    if k in NAMES:
        key = NAMES[k]
    elif k in CHARS:
        extra, key = CHARS[k]
        if extra: mods.append(extra)
    elif len(k) == 1:
        key = k.lower()
    elif k[0] == 'F' and k[1:].isdigit():
        key = k.lower()
    else:
        raise SystemExit(f'cannot type {k}')
    return mods, key

mode, keys = sys.argv[1], sys.argv[2:]
for k in keys:
    mods, key = parse(k)
    if mode == 'wtype' and key == 'equal' and 'shift' in mods:
        # wtype sends keysyms through its own keymap: send `plus` itself, not Shift+equal.
        mods.remove('shift'); key = 'plus'
    if mode == 'wtype' and key == 'slash' and 'shift' in mods:
        mods.remove('shift'); key = 'question'
    if mode == 'inject':
        print('+'.join(mods + [key]))
    else:
        args = []
        for m in mods: args += ['-M', m]
        if len(key) == 1 and key.isalnum():
            args += [key]
        else:
            args += ['-k', XK.get(key, key.upper() if key.startswith('f') else key)]
        for m in reversed(mods): args += ['-m', m]
        print(' '.join(args))
