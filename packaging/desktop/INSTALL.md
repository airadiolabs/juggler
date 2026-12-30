# Desktop entry and icon

The window identifies itself to Wayland as `com.airadiolabs.juggler`. GNOME matches that ID to a
desktop entry of the same name and shows the entry's icon in the dock, the app grid and Alt-Tab.

For one user, from the binary itself (it writes `Exec=` with its own path):

    juggler install-desktop

That writes `~/.local/share/applications/com.airadiolabs.juggler.desktop` and
`~/.local/share/icons/hicolor/scalable/apps/com.airadiolabs.juggler.svg`.

For every user on the machine:

    sudo install -m 0755 target/release/juggler /usr/local/bin/juggler
    sudo install -m 0644 packaging/desktop/com.airadiolabs.juggler.desktop /usr/share/applications/
    sudo install -m 0644 packaging/desktop/com.airadiolabs.juggler.svg \
        /usr/share/icons/hicolor/scalable/apps/
    sudo gtk-update-icon-cache /usr/share/icons/hicolor
