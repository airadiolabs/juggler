# Where to continue

Last session: 2026-10-17. The first layout pass over every screen is complete (Q-155); the
polish list is finished.

## Polish list

Done:

- Categories edited in place, F5 pass order
- Artist window and artist information screen; renaming carries special artist settings and
  notes
- Note reports window over the menu; F5 opens every note (Q-161)
- Dayparted song handling window over the categories' levels (Alt-D)
- Renamed JUGGLER (Q-162)
- Manual scheduler: split screen date typed in place, parameters screen, four-hour mode ruled
- Menus: Left/Right cross the two columns
- Category/level distribution as its own screen
- Copy songs: the Copy into column
- Clocks keep the day they were last edited

The polish list is finished.

## Release 0.1.0-alpha.1

Published as a pre-release in airadiolabs/juggler-releases with Linux (x86_64, arm64), macOS
(Apple silicon, Intel) and Windows (x86_64) packages.

The Windows zip was cross-built on Linux:
`cargo zigbuild --release --locked --target x86_64-pc-windows-gnu -p juggler-cli` with zig from
`uv tool install ziglang`. It imports only system DLLs. Still to do:

1. Try the Windows build on a real PC: first launch, a station, `--share` / `--join`.
2. The exe is a console-subsystem program, so a console window opens beside JUGGLER. Set the
   Windows GUI subsystem for the window launch (keep the console for CLI subcommands).
3. The Linux and macOS packages predate `strip = true` and the Windows share fix; rebuild them
   on the next release.
4. `--station` with a relative path is saved to `stations.toml` as given, so the entry breaks
   when the app starts from another folder. Store the absolute path.
5. `install-desktop` writes `Exec` as the running binary's path. Run from `target/release`, the
   launcher breaks on the next `cargo clean`. Copy the binary to `~/.local/bin` first, or warn.
6. The 0.1.0-alpha.1 downloads still hold the program under its earlier name. The
   juggler-releases README already says `juggler`, with a note for alpha.1; drop that note once a
   newer release is out (Q-163).
