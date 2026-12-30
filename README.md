<p align="center"><img src="logo-juggler.svg" width="120" alt="JUGGLER"></p>

# JUGGLER

A keyboard-driven music scheduler for radio. JUGGLER builds the day's music log from your
library, clocks and rules, explains every choice it makes, and lets you edit the result by hand,
all from the keyboard in a fast, DOS-style screen.

<p align="center"><img src="docs/screenshots/main-menu.png" width="720" alt="The main menu"></p>
<p align="center"><img src="docs/screenshots/manual-scheduler.png" width="720" alt="A scheduled hour in the manual scheduler"></p>

## Build and run

```sh
cargo build --release -p juggler-cli
target/release/juggler            # open the default station
target/release/juggler --help     # everything else
```

Published builds are in [airadiolabs/juggler-releases](https://github.com/airadiolabs/juggler-releases/releases).

## Docs

- `docs/SPEC.md`: what the program does.
- `docs/DECISIONS.md`: the decisions behind it.
- `docs/KEYS.md`: the keys.
- `docs/NEXT.md`: what comes next.

## License

MIT. See [LICENSE](LICENSE).
