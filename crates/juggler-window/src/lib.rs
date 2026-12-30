//! The JUGGLER window. It opens full screen, turns raw key events into
//! [`juggler_ui::KeyInput`]s, feeds them to the [`App`] in arrival order on this one thread, and
//! draws the app's grid on the GPU once the queued events are handled.

mod boxdraw;
mod render;
#[cfg(target_os = "linux")]
mod wl;

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::sync::Arc;

use juggler_ui::{App, Effect, Event, Grid, KeyInput, Mods};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

use render::{Atlas, Gpu, build_atlas};

#[derive(Clone, Debug)]
pub struct Options {
    /// Start in a window instead of full screen (development).
    pub windowed: bool,
    /// Running as its own session under a kiosk compositor: do not ask for full screen,
    /// the compositor fills the screen (cage aborts if a client asks before its first frame).
    pub kiosk: bool,
    /// Ask the desktop to pass its own shortcuts (Alt-F4 and friends) to us while focused.
    pub classic_keys: bool,
    /// Columns of the text screen; the rows follow at 80 × 25 proportions and the cells grow
    /// to fill the window (Q-38).
    pub columns: usize,
    /// Write per-key latency (event to present, and to scanout where the compositor reports
    /// it) to this CSV on exit.
    pub latency_log: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            windowed: false,
            kiosk: false,
            classic_keys: false,
            // Q-38: an 80 × 25 text screen that fills the window.
            columns: 80,
            latency_log: None,
        }
    }
}

enum UserEvent {
    App(Event),
}

/// The text screen sizes Ctrl-minus and Ctrl-plus step through (Q-38).
pub const COLUMNS: [usize; 5] = [80, 100, 120, 160, 200];
/// Smallest cell height that still reads; a size whose cells would be smaller is refused.
const MIN_CELL_H: u32 = 12;

/// Rows for a text screen of `cols` columns, at 80 × 25 proportions.
pub fn rows_for(cols: usize) -> usize {
    (cols * 25).div_ceil(80)
}

fn fits(size: winit::dpi::PhysicalSize<u32>, cols: usize) -> bool {
    size.height / rows_for(cols) as u32 >= MIN_CELL_H
}

/// One frame of `grid` as the window would draw it filling `width` × `height` pixels, as RGB
/// rows: for previews and tests.
pub fn preview(grid: &Grid, width: u32, height: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let font = fontdue::Font::from_bytes(render::FONT, fontdue::FontSettings::default())
        .map_err(|e| e.to_string())?;
    let atlas = build_atlas(
        &font,
        width / grid.cols() as u32,
        height / grid.rows() as u32,
    );
    Ok(render::cpu_frame(grid, &atlas))
}

/// Open the window and run until the app quits. `make_app` receives the poster that other
/// threads (the store's writer, jobs) use to put events into the loop. Returns the app so the
/// caller can read its final state (the doctor report, for instance).
pub fn run(opts: Options, make_app: impl FnOnce(juggler_ui::Post) -> App) -> Result<App, String> {
    let el = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|e| format!("event loop: {e}"))?;
    let proxy: EventLoopProxy<UserEvent> = el.create_proxy();
    let proxy = std::sync::Mutex::new(proxy);
    let app = make_app(Arc::new(move |ev| {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(UserEvent::App(ev));
        }
    }));
    el.set_control_flow(ControlFlow::Wait);
    let mut shell = Shell {
        font: fontdue::Font::from_bytes(render::FONT, fontdue::FontSettings::default())
            .map_err(|e| e.to_string())?,
        cols: opts.columns.clamp(COLUMNS[0], COLUMNS[COLUMNS.len() - 1]),
        opts,
        app,
        window: None,
        gpu: None,
        #[cfg(target_os = "linux")]
        wl: None,
        atlas: None,
        grid: Grid::new(80, 25),
        dirty: true,
        effects: Vec::new(),
        mods: ModifiersState::empty(),
        error: None,
        lat: Latency::default(),
        frame: 0,
    };
    el.run_app(&mut shell)
        .map_err(|e| format!("event loop: {e}"))?;
    if let Some(e) = shell.error.take() {
        return Err(e);
    }
    shell.lat.write(shell.opts.latency_log.as_ref());
    Ok(shell.app)
}

#[derive(Default)]
struct Latency {
    /// Key events not yet drawn: monotonic ns.
    pending: Vec<u64>,
    /// (frame, event, present returned, scanout)
    rows: Vec<(u64, u64, u64, Option<u64>)>,
}

impl Latency {
    fn write(&self, path: Option<&PathBuf>) {
        let Some(path) = path else { return };
        let Ok(f) = File::create(path) else {
            eprintln!("juggler: cannot write {}", path.display());
            return;
        };
        let mut f = BufWriter::new(f);
        let _ = writeln!(f, "frame,event_to_present_us,event_to_scanout_us");
        for (frame, ev, pres, scan) in &self.rows {
            let scan = scan
                .map(|s| (s.saturating_sub(*ev) / 1000).to_string())
                .unwrap_or_default();
            let _ = writeln!(f, "{frame},{},{scan}", (pres - ev) / 1000);
        }
        let pct = |mut v: Vec<u64>| {
            if v.is_empty() {
                return "n/a".to_string();
            }
            v.sort_unstable();
            let p = |q: f64| {
                v[((v.len() as f64 * q).ceil() as usize)
                    .saturating_sub(1)
                    .min(v.len() - 1)] as f64
                    / 1e6
            };
            format!(
                "n={} p50={:.2}ms p99={:.2}ms max={:.2}ms",
                v.len(),
                p(0.5),
                p(0.99),
                p(1.0)
            )
        };
        eprintln!(
            "juggler latency, key to present: {}",
            pct(self.rows.iter().map(|r| r.2 - r.1).collect())
        );
        eprintln!(
            "juggler latency, key to scanout: {}",
            pct(self
                .rows
                .iter()
                .filter_map(|r| r.3.map(|s| s.saturating_sub(r.1)))
                .collect())
        );
    }
}

fn mono_ns() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos() as u64
}

struct Shell {
    opts: Options,
    font: fontdue::Font,
    cols: usize,
    app: App,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    #[cfg(target_os = "linux")]
    wl: Option<wl::WlExtras>,
    atlas: Option<Atlas>,
    grid: Grid,
    dirty: bool,
    effects: Vec<Effect>,
    mods: ModifiersState,
    error: Option<String>,
    lat: Latency,
    frame: u64,
}

/// Turn a winit key press into the UI's key model. Bindings are built from the logical key and
/// the modifier state, never from the produced text: Ctrl-M produces "\r" but is not Enter.
pub fn key_input(ev: &KeyEvent, mods: ModifiersState) -> Option<KeyInput> {
    use juggler_ui::Key;
    let mut m = Mods::NONE;
    if mods.control_key() {
        m = m.with(Mods::CTRL);
    }
    if mods.alt_key() {
        m = m.with(Mods::ALT);
    }
    if mods.shift_key() {
        m = m.with(Mods::SHIFT);
    }
    let key = match &ev.logical_key {
        WKey::Named(n) => match n {
            NamedKey::Escape => Key::Esc,
            NamedKey::Enter => Key::Enter,
            NamedKey::Tab => Key::Tab,
            NamedKey::Space => Key::Space,
            NamedKey::Backspace => Key::Backspace,
            NamedKey::Insert => Key::Insert,
            NamedKey::Delete => Key::Delete,
            NamedKey::Home => Key::Home,
            NamedKey::End => Key::End,
            NamedKey::PageUp => Key::PageUp,
            NamedKey::PageDown => Key::PageDown,
            NamedKey::ArrowUp => Key::Up,
            NamedKey::ArrowDown => Key::Down,
            NamedKey::ArrowLeft => Key::Left,
            NamedKey::ArrowRight => Key::Right,
            NamedKey::PrintScreen => Key::PrintScreen,
            NamedKey::F1 => Key::F(1),
            NamedKey::F2 => Key::F(2),
            NamedKey::F3 => Key::F(3),
            NamedKey::F4 => Key::F(4),
            NamedKey::F5 => Key::F(5),
            NamedKey::F6 => Key::F(6),
            NamedKey::F7 => Key::F(7),
            NamedKey::F8 => Key::F(8),
            NamedKey::F9 => Key::F(9),
            NamedKey::F10 => Key::F(10),
            NamedKey::F11 => Key::F(11),
            NamedKey::F12 => Key::F(12),
            _ => return None,
        },
        WKey::Character(s) => {
            let mut cs = s.chars();
            match (cs.next(), cs.next()) {
                (Some(c), None) if !c.is_control() => Key::Char(c),
                _ => return None,
            }
        }
        _ => return None,
    };
    Some(KeyInput::new(key, m))
}

impl Shell {
    /// Fit the text screen to the window: `cols` × its rows, cells as large as the window
    /// allows (text mode, Q-38). A window too small for the chosen size falls back to fewer
    /// columns.
    fn relayout(&mut self) {
        let Some(size) = self.window.as_ref().map(|w| w.inner_size()) else {
            return;
        };
        while self.cols > COLUMNS[0] && !fits(size, self.cols) {
            self.step_down();
        }
        let Some(gpu) = self.gpu.as_mut() else {
            return;
        };
        let (cols, rows) = (self.cols as u32, rows_for(self.cols) as u32);
        let atlas = build_atlas(&self.font, size.width / cols, size.height / rows);
        let (cols, rows) = gpu.layout(size.width, size.height, &atlas);
        self.grid = Grid::new(cols as usize, rows as usize);
        self.app.resize(cols as usize, rows as usize);
        self.atlas = Some(atlas);
        self.dirty = true;
    }

    fn step_down(&mut self) {
        self.cols = COLUMNS
            .iter()
            .rev()
            .find(|c| **c < self.cols)
            .copied()
            .unwrap_or(COLUMNS[0]);
    }

    /// Smaller text: the next larger text screen, if its cells still read.
    fn more_columns(&mut self) {
        let Some(win) = self.window.clone() else {
            return;
        };
        if let Some(&next) = COLUMNS.iter().find(|c| **c > self.cols)
            && fits(win.inner_size(), next)
        {
            self.cols = next;
            self.relayout();
        }
    }

    fn apply_effects(&mut self, el: &ActiveEventLoop) {
        // Swap the buffer out and back so its capacity is reused: no allocation per key.
        let mut effects = std::mem::take(&mut self.effects);
        for e in effects.drain(..) {
            match e {
                Effect::Quit => {
                    // The only place the UI waits: the store's queue is written before exit.
                    self.app.shutdown();
                    self.teardown();
                    el.exit();
                }
                // Bigger text is fewer cells; smaller text is more.
                Effect::FontBigger => {
                    if self.cols > COLUMNS[0] {
                        self.step_down();
                        self.relayout();
                    }
                }
                Effect::FontSmaller => self.more_columns(),
                Effect::ToggleWindow => {
                    if let Some(w) = &self.window {
                        let full = w.fullscreen().is_some();
                        w.set_fullscreen(if full {
                            None
                        } else {
                            Some(Fullscreen::Borderless(None))
                        });
                    }
                }
            }
        }
        self.effects = effects;
    }

    fn draw(&mut self) {
        if !self.dirty {
            return;
        }
        let (Some(gpu), Some(atlas)) = (self.gpu.as_mut(), self.atlas.as_ref()) else {
            return;
        };
        self.dirty = false;
        self.app.render(&mut self.grid);
        if let Some(w) = &self.window {
            w.pre_present_notify();
        }
        self.frame += 1;
        let frame = self.frame;
        #[cfg(target_os = "linux")]
        let wl = &mut self.wl;
        let shown = gpu.present(&self.grid, atlas, || {
            #[cfg(target_os = "linux")]
            if let Some(wl) = wl.as_mut() {
                wl.request_feedback(frame);
            }
        });
        if !shown {
            self.dirty = true;
            return;
        }
        // Debug aids. JUGGLER_SCREENSHOT=path saves the first frame as a PPM (a GPU readback
        // per frame stalls the GL backend, so only one). JUGGLER_DUMP_TEXT=path writes the grid's
        // characters after every frame.
        if frame == 1
            && let Some(p) = std::env::var_os("JUGGLER_SCREENSHOT")
            && let Err(e) = gpu.screenshot(std::path::Path::new(&p))
        {
            eprintln!("juggler: screenshot: {e}");
        }
        if let Some(p) = std::env::var_os("JUGGLER_DUMP_TEXT") {
            let _ = std::fs::write(p, self.grid.text());
        }
        if self.opts.latency_log.is_some() {
            let t = mono_ns();
            for ev in self.lat.pending.drain(..) {
                self.lat.rows.push((frame, ev, t, None));
            }
        }
    }

    /// Release our Wayland objects and the GPU surface while winit's display is still alive.
    /// They wrap winit's own wl_display and wl_surface, so they must go first.
    fn teardown(&mut self) {
        self.collect_presentation();
        #[cfg(target_os = "linux")]
        {
            self.wl = None;
        }
        self.gpu = None;
    }

    fn collect_presentation(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(wl) = self.wl.as_mut() {
            wl.pump();
            for (frame, t) in wl.state.presented.drain(..) {
                for r in self
                    .lat
                    .rows
                    .iter_mut()
                    .rev()
                    .take(256)
                    .filter(|r| r.0 == frame)
                {
                    r.3 = t;
                }
            }
        }
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes().with_title("JUGGLER");
        #[cfg(target_os = "linux")]
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs =
                WindowAttributesExtWayland::with_name(attrs, "com.airadiolabs.juggler", "juggler");
        }
        if self.opts.windowed {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1024.0, 640.0));
        } else if !self.opts.kiosk {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.error = Some(format!("cannot open the window: {e}"));
                el.exit();
                return;
            }
        };
        #[cfg(target_os = "linux")]
        {
            use raw_window_handle::{
                HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
            };
            if let (Ok(RawDisplayHandle::Wayland(d)), Ok(RawWindowHandle::Wayland(s))) = (
                window.display_handle().map(|h| h.as_raw()),
                window.window_handle().map(|h| h.as_raw()),
            ) {
                // SAFETY: both pointers belong to the window we just created and outlive `wl`,
                // which is dropped with the shell before the window.
                match unsafe { wl::WlExtras::new(d.display.as_ptr(), s.surface.as_ptr()) } {
                    Ok(mut x) => {
                        if self.opts.classic_keys {
                            if x.has_inhibit() {
                                x.set_inhibit(true);
                            } else {
                                eprintln!(
                                    "juggler: this desktop cannot pass its shortcuts through; using alternates"
                                );
                            }
                        }
                        self.wl = Some(x);
                    }
                    Err(e) => eprintln!("juggler: Wayland extras unavailable: {e}"),
                }
            }
        }
        match Gpu::new(window.clone()) {
            Ok(g) => {
                if self.opts.latency_log.is_some() {
                    eprintln!("juggler gpu: {}", g.info);
                }
                self.gpu = Some(g)
            }
            Err(e) => {
                self.error = Some(e);
                el.exit();
                return;
            }
        }
        // A text screen has no pointer.
        window.set_cursor_visible(false);
        self.window = Some(window);
        self.relayout();
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ev: UserEvent) {
        let UserEvent::App(ev) = ev;
        self.app.handle(ev, &mut self.effects);
        self.dirty = true;
        self.apply_effects(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state != ElementState::Pressed {
                    return;
                }
                if let Some(k) = key_input(&event, self.mods) {
                    if self.opts.latency_log.is_some() {
                        self.lat.pending.push(mono_ns());
                    }
                    self.app.handle(Event::Key(k), &mut self.effects);
                    self.dirty = true;
                    self.apply_effects(el);
                }
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.relayout();
            }
            WindowEvent::RedrawRequested => self.dirty = true,
            WindowEvent::Focused(f) => {
                self.app.handle(Event::Focus(f), &mut self.effects);
                self.dirty = true;
            }
            WindowEvent::CloseRequested => {
                self.app.handle(Event::CloseRequested, &mut self.effects);
                self.dirty = true;
                self.apply_effects(el);
            }
            _ => {}
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.teardown();
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        // Every queued event has been handled in order; now draw the state they left.
        self.draw();
        self.collect_presentation();
    }
}
