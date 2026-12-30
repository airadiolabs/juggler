# M0 step 1: spike findings

Machine: Ubuntu 26.04.1 on **aarch64** (VMware Fusion guest), GNOME Shell 50.1 on Wayland, one
virtual display at 3456 × 2168 physical px with scale 2 (Retina-backed, so this is the high-DPI
case). GPU: VMware SVGA3D through Mesa 26.0.8, GL 4.3 / GLES 3.1. There is no hardware Vulkan
driver: Vulkan means lavapipe, which is software. GNOME 50 ships no X11 session, so "X11" below
means XWayland under the GNOME Wayland session. That run is at scale 1, 1728 × 1084, which
gives the standard-DPI check. **Not tested: real 1080p and high-DPI hardware, and bare metal.**

Spike code: `spikes/grid` (winit + wgpu + fontdue). `spikes/grid/inject.py` sends keys
through the compositor using GNOME's RemoteDesktop D-Bus API, so desktop shortcuts apply
exactly as they do for a physical keyboard.

## 1. Full-screen grid rendering

- winit 0.30.13 + wgpu 30.0.1, GL backend. The surface offers Fifo only; Mailbox exists only on
  lavapipe. One full-screen triangle; the fragment shader looks up the cell in an `Rgba32Uint`
  texture (glyph tile, fg RGB, bg RGB) and the coverage in an `R8` atlas. Only changed rows are
  uploaded. The format is non-sRGB, so theme colors reach the screen unaltered.
- Glyph atlas from IBM Plex Mono with fontdue 0.9.4: 0.24 ms to build at 32 px, so Ctrl-plus and
  Ctrl-minus rebuild it instantly.
- Cell size: advance width × (ascent − descent), rounded to whole pixels at font px × scale.
  At 16 logical px: 19 × 42 cells on the 2× display (181 × 51 grid), 10 × 21 cells at 1×.
  The grid is centred and the leftover margin is cleared to black. If 80 × 25 does not fit,
  the font shrinks until it does, and Ctrl-plus refuses a size that would break 80 × 25.
- Box drawing U+2500–257F (light, heavy, double, all mixed single/double junctions, dashes,
  diagonals) and blocks U+2580–259F (eighths, halves, quadrants, shades) are drawn as geometry
  into cell-sized tiles. Line positions come only from the cell size, so neighbours always meet.
  A unit test checks the shared edge of every connecting pair at seven cell sizes from 7 × 15 to
  40 × 84. Captures at 9, 16 and 26 px on the 2× display, and at 16 px on 1×, show clean joins.
  Rounded corners are drawn square in the spike; shades are flat 25/50/75 % blends.
- Alt-Enter toggles full screen. Esc exits.

## 2. Keyboard

All in arrival order; every event logged with physical key, logical key, key without modifiers,
text and modifiers.

**Arrive as themselves, every mode tested:** F1, F2, F10, Enter, keypad Enter (logical Enter,
location Numpad), Ctrl-M, Ctrl-J, Ctrl-S, Shift-Tab, Ctrl-Enter, Alt-M.
Ctrl-M is `Character("m")` + CONTROL, never `Named(Enter)`. Its `text_with_all_modifiers` is
`"\r"` (Ctrl-J: `"\n"`, Ctrl-S: `"\x13"`), so **the keymap must match on logical key +
modifiers, never on text**.

**Desktop-taken keys:**

| Key | GNOME Wayland, full screen | + shortcuts-inhibit | XWayland, full screen | cage kiosk |
|---|---|---|---|---|
| Alt-F4 | taken; app gets a close request | arrives | taken | arrives |
| Alt-F2 | taken; run dialog steals focus | arrives | taken | arrives |
| Alt-F6 | taken; focus flickers | arrives | taken | arrives |
| Alt-F7 | taken (no visible effect in full screen) | arrives | taken | arrives |
| Alt-F8 | taken (no visible effect in full screen) | arrives | taken | arrives |
| Alt-F10 | taken (no visible effect in full screen) | arrives | taken | arrives |
| Alt-Space | taken; window menu steals focus | arrives | not tested | not tested |
| Shift-PrtSc | taken; screenshot saved | arrives | taken | arrives |
| Ctrl-Alt-F3 | not tested | not tested | not tested | arrives (cage without `-s`) |

**keyboard-shortcuts-inhibit:** GNOME 50 advertises it. winit 0.30.13 does not expose it, so the
spike binds it itself, wrapping winit's own `wl_display` and `wl_surface` through
`wayland-backend`'s foreign-display support (wayland-client 0.31.15, wayland-protocols 0.32.13).
It works. No permission prompt appeared and nothing was written to the permission store, with
or without an installed `.desktop` file. **The catch:** every time the inhibitor is requested,
GNOME takes keyboard focus away from the window for about 1.9 s, then gives it back with
shortcuts inhibited. The same happens when it is requested after first focus. Keys typed in that
gap do not reach the app: 20 of 40 keys sent at 100 ms intervals from launch were lost, against
39 of 40 without inhibit. That breaks rule 1 for the first two seconds of every launch.

**Kiosk:** cage 0.2.1 from the Ubuntu archive, run nested for the test, with keys sent into
cage's own seat through the virtual-keyboard protocol (wtype). Every key above arrived with the
right modifiers, and Esc ending the app ended the session. Two problems:
(1) cage aborts on a wlroots assertion if the client asks for full screen before its first
commit, so inside cage the app must not request full screen at creation;
(2) nested in this VM, cage's GLES renderer cannot import our dmabufs. The run used
`WLR_RENDERER=pixman`, so our side fell back to lavapipe. On real hardware, cage on DRM uses
the GPU directly. Session file and install note: `packaging/kiosk/`.

## 3. Latency

Measured from the key event reaching our handler to: frame submitted; `present()` returned;
**scanout reported by the compositor** (wp_presentation, CLOCK_MONOTONIC). Full grid changing on
every key. First five samples dropped.

| Run | Grid | n | ev→present return p50 / p99 | ev→scanout p50 / p99 / max |
|---|---|---|---|---|
| Wayland, injected keys every 40 ms, 16 px | 181 × 51 | 395 | 1.22 / 2.30 ms | 3.61 / 5.22 / 7.16 ms |
| Wayland, injected keys every 40 ms, 9 px | 314 × 94 | 395 | 1.57 / 2.90 ms | 3.98 / 5.64 / 7.01 ms |
| Wayland, 1,000 keys back to back | 181 × 51 | 995 | 7.11 / 7.92 ms | 14.91 / 15.83 / 16.78 ms |
| XWayland, every 40 ms, 1× | 80 × 28 | 312 | 1.11 / 2.54 ms | not available |

The 1,000-key burst delivered 1,000 of 1,000 keys in order, drawn in 75 frames. All queued keys
are applied before each draw, so a burst cannot back up behind vsync. Under a sustained
burst, Fifo blocks in the swap, and the worst key waits one frame: p99 15.8 ms, max 16.8 ms.
That is inside the 16 ms target at p99 but with no margin. **These are VM numbers.** The
virtual display's vblank is not a real 60 Hz panel. On real hardware with Fifo, expect
scanout latency up to one refresh interval higher for isolated keys too, so the real p99 must be
re-measured on the target machines.

## Recommendations

| Need | Crate | Version | Note |
|---|---|---|---|
| Window, keyboard | winit | 0.30.13 | 0.31 is still beta |
| GPU | wgpu | 30.0.1 | GL backend here; Vulkan wherever a real driver exists |
| Glyph raster | fontdue | 0.9.4 | Plex Mono needs no shaping |
| Wayland extras | wayland-client / wayland-backend / wayland-protocols | 0.31.15 / 0.3.17 / 0.32.13 | inhibit + presentation time, in `juggler-window` only |
| Block on wgpu init | pollster | 1.0.1 | startup only |
| Casts | bytemuck | 1.25.2 | |

Not adopted: **ratatui-wgpu 0.6.0**. It is on wgpu 30, but it shapes text with rustybuzz,
rasterises with raqote on the CPU, draws box characters from the font, and is built around
ratatui's Buffer. It is a young single-maintainer crate (about 24k downloads). It was judged on
its design and maturity, not benchmarked. Our renderer is about 500 lines, meets the latency,
and leaves `juggler-ui` depending on nothing graphical. **beamterm** is WebGL-only;
**egui_ratatui** brings egui in.
