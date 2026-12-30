# JUGGLER

A keyboard-driven music scheduler for radio, written in Rust: a native Ubuntu desktop app that
draws a DOS-style character grid in its own window. It does not run inside a terminal emulator.
The binary, crate prefix, data folder and file extension are all `juggler` (Q-163).

Read `docs/SPEC.md` before writing code. Read `docs/DECISIONS.md` (the canonical
decisions file) before implementing any behavior marked `[Q-…]` in the spec.

## Rules that are never traded away

These are the product. A change that breaks one is a bug even if every feature test passes.

1. **The input queue is sacred.** One event loop. Every key is processed in arrival order against
   the state that existed when it was typed. No key is ever dropped, reordered or swallowed by a
   screen that is still opening.
2. **One frame.** A keypress is fully handled and the screen redrawn within 16 ms. Nothing on the
   input path touches disk, network, a lock held by another thread, or an allocation-heavy rebuild.
3. **State lives in memory.** The UI reads and writes in-memory state only. Persistence runs on a
   background thread and never blocks input.
4. **Nothing animates, nothing loads.** No fades, spinners, debounce or progressive rendering.
5. **Nothing moves.** A key does the same thing on the same screen forever. No adaptive menus.
6. **The keymap is data.** Bindings come from a profile file. No key is hard-coded in screen logic.
7. **Deterministic engine.** Same database state + same run options + same seed = the same log,
   byte for byte. All randomness comes from one seeded generator that is passed in.
8. **Unbreakable means unbreakable.** The automatic scheduler never places a song that fails an
   unbreakable rule. It leaves the position unscheduled instead.
9. **Every decision is explainable.** Each scheduled position records which songs were tested,
   which rule rejected each, and which rules were dropped.
10. **A saved edit is never lost.** Writes are atomic and crash-safe.

## How to work in this repo

- `juggler-core` has no I/O, no wall clock and no global RNG. If you need one of those in the engine,
  the design is wrong; pass it in.
- When the spec says `[Q-xx]`, look it up in `docs/DECISIONS.md`. If it has an answer, follow
  the answer. If not, implement the stated default and leave a `// Q-xx default` comment at the
  decision point so it can be found later. Never invent a third behavior.
- When you hit an ambiguity that has no `[Q-…]`, add it to `docs/DECISIONS.md` with a
  proposed default, then continue with that default.
- Fixtures in the spec are tests first. Write the test, watch it fail, then implement.
- A milestone is done when its exit criteria pass, not when its features exist.

## Naming and sources

JUGGLER is an original program, named JUGGLER everywhere, with its logo (`logo-juggler.svg`, also
the app icon).

- Do not name other products anywhere in the repository.
- Do not commit documents from outside the project, or screenshots of other programs.
- Describe our own behavior in our own words: no quotes, page numbers or citations of outside
  documentation. No personal names either; decisions are dated, not attributed.
