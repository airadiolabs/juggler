# Kiosk session: install note

Runs JUGGLER as its own login session under the `cage` kiosk compositor. No desktop runs,
so no desktop shortcut takes a key: Alt-F2, Alt-F4, Alt-F6, Alt-F7, Alt-F8, Alt-F10 and
Shift-PrtSc all reach the app.

    sudo apt install cage
    sudo install -m 0755 target/release/juggler /usr/local/bin/juggler
    sudo install -m 0644 packaging/kiosk/juggler-kiosk.desktop /usr/share/wayland-sessions/

Log out. On the login screen, pick the user, then the gear button, then "JUGGLER".
Leaving the app (Esc on the main menu) ends the session and returns to the login screen.

Notes:
- `--kiosk` tells juggler not to ask for full screen; cage fills the screen itself.
- cage 0.2.1 (Ubuntu 26.04) aborts with a wlroots assertion if a client asks for full screen
  before its first commit. Inside cage the app must not request full screen at window creation;
  cage maximises it anyway.
- Without `-s`, Ctrl-Alt-F1..F12 do not switch virtual terminals. Add `-s` to `Exec` if the
  machine needs VT switching more than it needs those keys.
