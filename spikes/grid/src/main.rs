//! Throwaway M0 spike: full-screen cell grid on winit + wgpu, key logging, latency.
//!
//! Env:
//!   SPIKE_WINDOWED=1        start windowed instead of full screen
//!   SPIKE_FONT_PX=n         logical font size in px (default 16)
//!   SPIKE_PRESENT=fifo|mailbox|immediate|auto (default auto: mailbox if offered, else fifo)
//!   SPIKE_INHIBIT=1         request keyboard-shortcuts-inhibit at startup (Wayland)
//!   SPIKE_KEYLOG=path       key event log (default spike-keys.log)
//!   SPIKE_LAT=path          per-key latency CSV (default spike-latency.csv)
//!   SPIKE_SELFBENCH=n       after startup, run n synthetic full-grid changes, then exit
//!   SPIKE_SELFBENCH_MS=ms   gap between synthetic changes (default 50; 0 = back to back)
//!   SPIKE_SHOT=path         after first frame, dump the frame to a PPM and exit

mod boxdraw;
mod wl;

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Arc;
use std::time::{Duration, Instant};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::{Fullscreen, Window, WindowId};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/ibm-plex-mono/IBMPlexMono-Regular.ttf");

fn mono_ns() -> u64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

fn env_flag(k: &str) -> bool {
    std::env::var(k).map(|v| v == "1").unwrap_or(false)
}

// ---------------------------------------------------------------- font atlas

struct Atlas {
    cell_w: u32,
    cell_h: u32,
    cols: u32,
    rows: u32,
    pixels: Vec<u8>,
    index: HashMap<char, u32>,
    build_ms: f64,
}

fn glyph_set() -> Vec<char> {
    let mut v: Vec<char> = (0x20u8..=0x7E).map(|b| b as char).collect();
    v.extend((0xA0u32..=0xFF).filter_map(char::from_u32));
    v.extend((0x2500u32..=0x259F).filter_map(char::from_u32));
    v.extend("·•■▲►▼◄←↑→↓↔↕♪√∞≡±≥≤÷≈°".chars());
    v
}

fn build_atlas(font: &fontdue::Font, px: f32) -> Atlas {
    let t0 = Instant::now();
    let lm = font.horizontal_line_metrics(px).expect("horizontal metrics");
    let adv = font.metrics('M', px).advance_width;
    let cell_w = adv.round().max(1.0) as u32;
    let cell_h = (lm.ascent - lm.descent).round().max(2.0) as u32;
    let baseline = lm.ascent.round() as i32;
    let chars = glyph_set();
    let cols = 32u32;
    let rows = (chars.len() as u32).div_ceil(cols);
    let aw = (cols * cell_w) as usize;
    let mut pixels = vec![0u8; aw * (rows * cell_h) as usize];
    let mut index = HashMap::new();
    let (w, h) = (cell_w as usize, cell_h as usize);
    let mut tile = vec![0u8; w * h];
    for (i, &c) in chars.iter().enumerate() {
        index.insert(c, i as u32);
        tile.iter_mut().for_each(|p| *p = 0);
        if !boxdraw::draw(c, w, h, &mut tile) && c != ' ' {
            let (m, bmp) = font.rasterize(c, px);
            let x0 = m.xmin;
            let y0 = baseline - (m.height as i32 + m.ymin);
            for gy in 0..m.height {
                for gx in 0..m.width {
                    let (x, y) = (x0 + gx as i32, y0 + gy as i32);
                    if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h {
                        tile[y as usize * w + x as usize] = bmp[gy * m.width + gx];
                    }
                }
            }
        }
        let (tx, ty) = ((i as u32 % cols) as usize * w, (i as u32 / cols) as usize * h);
        for y in 0..h {
            pixels[(ty + y) * aw + tx..(ty + y) * aw + tx + w].copy_from_slice(&tile[y * w..y * w + w]);
        }
    }
    Atlas { cell_w, cell_h, cols, rows, pixels, index, build_ms: t0.elapsed().as_secs_f64() * 1e3 }
}

// ---------------------------------------------------------------- grid content

#[derive(Clone, Copy, PartialEq)]
struct Cell {
    ch: char,
    fg: u32,
    bg: u32,
}

const PAL: [u32; 16] = [
    0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xAA5500, 0xAAAAAA, 0x555555,
    0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF,
];

struct Grid {
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
}

impl Grid {
    fn new(cols: usize, rows: usize) -> Self {
        Self { cols, rows, cells: vec![Cell { ch: ' ', fg: PAL[3], bg: PAL[0] }; cols * rows] }
    }
    fn put(&mut self, x: usize, y: usize, ch: char, fg: u32, bg: u32) {
        if x < self.cols && y < self.rows {
            self.cells[y * self.cols + x] = Cell { ch, fg, bg };
        }
    }
    fn text(&mut self, x: usize, y: usize, s: &str, fg: u32, bg: u32) {
        for (i, c) in s.chars().enumerate() {
            self.put(x + i, y, c, fg, bg);
        }
    }
}

/// Fixed test pattern: frames and every kind of junction, plus a churning text area.
fn draw_pattern(g: &mut Grid, n: u64, status: &str) {
    let (cols, rows) = (g.cols, g.rows);
    let (fg, bg) = (PAL[11], PAL[1]);
    // churn everything first
    for y in 0..rows {
        for x in 0..cols {
            let k = (x as u64 * 7 + y as u64 * 13 + n) as usize;
            let ch = (b'!' + (k % 94) as u8) as char;
            g.put(x, y, ch, PAL[(x + y + n as usize) % 16], PAL[(y + n as usize / 3) % 8]);
        }
    }
    // title bar
    let title = " JUGGLER grid spike ";
    for x in 0..cols {
        g.put(x, 0, ' ', PAL[15], PAL[4]);
    }
    g.text((cols.saturating_sub(title.len())) / 2, 0, title, PAL[15], PAL[4]);
    // outer double frame with a divider
    let (top, bot) = (1, rows - 2);
    let mid = 44.min(cols - 2);
    for x in 0..cols {
        g.put(x, top, '═', fg, bg);
        g.put(x, bot, '═', fg, bg);
        g.put(x, 8, '─', fg, bg);
    }
    for y in top..=bot {
        g.put(0, y, '║', fg, bg);
        g.put(cols - 1, y, '║', fg, bg);
        g.put(mid, y, '║', fg, bg);
    }
    g.put(0, top, '╔', fg, bg);
    g.put(cols - 1, top, '╗', fg, bg);
    g.put(0, bot, '╚', fg, bg);
    g.put(cols - 1, bot, '╝', fg, bg);
    g.put(mid, top, '╦', fg, bg);
    g.put(mid, bot, '╩', fg, bg);
    g.put(0, 8, '╟', fg, bg);
    g.put(cols - 1, 8, '╢', fg, bg);
    g.put(mid, 8, '╫', fg, bg);
    // junction samples, left panel
    let samples = [
        "┌──┬──┐ ┏━━┳━━┓ ╔══╦══╗ ╒══╤══╕",
        "│  │  │ ┃  ┃  ┃ ║  ║  ║ │  │  │",
        "├──┼──┤ ┣━━╋━━┫ ╠══╬══╣ ╞══╪══╡",
        "│  │  │ ┃  ┃  ┃ ║  ║  ║ │  │  │",
        "└──┴──┘ ┗━━┻━━┛ ╚══╩══╝ ╘══╧══╛",
        "╓──╥──╖ ┍━━┯━━┑ ╭──┬──╮ ┄┄┈┈╌╌ ╱╲╳",
    ];
    for (i, s) in samples.iter().enumerate() {
        for x in 1..mid {
            g.put(x, 2 + i, ' ', fg, bg);
        }
        g.text(2, 2 + i, s, fg, bg);
    }
    for x in 1..mid {
        g.put(x, 9, ' ', fg, bg);
        g.put(x, 10, ' ', fg, bg);
    }
    g.text(2, 9, "█▓▒░ ▀▄▌▐ ▖▗▘▝▙▚▛▜▞▟ ▁▂▃▄▅▆▇█ ▏▎▍▌▋▊▉", PAL[14], bg);
    g.text(2, 10, "████████▄▄▄▄▀▀▀▀░░░░▒▒▒▒▓▓▓▓", PAL[15], PAL[0]);
    // status / legend line
    for x in 0..cols {
        g.put(x, rows - 1, ' ', PAL[0], PAL[7]);
    }
    g.text(1, rows - 1, status, PAL[0], PAL[7]);
}

// ---------------------------------------------------------------- GPU

const SHADER: &str = r#"
struct U { a: vec4<u32>, b: vec4<u32>, clear: vec4<f32> };
@group(0) @binding(0) var cells: texture_2d<u32>;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var<uniform> u: U;

@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn unpack(c: u32) -> vec3<f32> {
    return vec3<f32>(f32((c >> 16u) & 255u), f32((c >> 8u) & 255u), f32(c & 255u)) / 255.0;
}

@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<u32>(pos.xy);
    let cell = u.a.xy;
    let origin = u.a.zw;
    if (p.x < origin.x || p.y < origin.y) { return u.clear; }
    let q = p - origin;
    let c = q / cell;
    if (c.x >= u.b.x || c.y >= u.b.y) { return u.clear; }
    let l = q % cell;
    let d = textureLoad(cells, vec2<i32>(c), 0);
    let ac = u.b.z;
    let t = vec2<u32>((d.x % ac) * cell.x + l.x, (d.x / ac) * cell.y + l.y);
    let cov = textureLoad(atlas, vec2<i32>(t), 0).r;
    return vec4<f32>(mix(unpack(d.z), unpack(d.y), cov), 1.0);
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    a: [u32; 4],
    b: [u32; 4],
    clear: [f32; 4],
}

struct Gpu {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    ubuf: wgpu::Buffer,
    cells_tex: Option<wgpu::Texture>,
    atlas_tex: Option<wgpu::Texture>,
    bind: Option<wgpu::BindGroup>,
    info: String,
}

impl Gpu {
    fn new(window: Arc<Window>) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(window.clone())));
        let surface = instance.create_surface(window.clone()).expect("surface");
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("adapter");
        let ai = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .expect("device");
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let want = std::env::var("SPIKE_PRESENT").unwrap_or_else(|_| "auto".into());
        let present_mode = match want.as_str() {
            "fifo" => wgpu::PresentMode::Fifo,
            "mailbox" => wgpu::PresentMode::Mailbox,
            "immediate" => wgpu::PresentMode::Immediate,
            _ if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) => wgpu::PresentMode::Mailbox,
            _ => wgpu::PresentMode::Fifo,
        };
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            desired_maximum_frame_latency: 1,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let tex_entry = |binding, sample_type| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                tex_entry(0, wgpu::TextureSampleType::Uint),
                tex_entry(1, wgpu::TextureSampleType::Float { filterable: false }),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let ubuf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let info = format!(
            "{} / {:?} / {} / {:?} / {:?}",
            ai.name, ai.backend, ai.driver, format, present_mode
        );
        Self { surface, device, queue, config, pipeline, layout, ubuf, cells_tex: None, atlas_tex: None, bind: None, info }
    }

    fn resize(&mut self, w: u32, h: u32) {
        self.config.width = w.max(1);
        self.config.height = h.max(1);
        self.surface.configure(&self.device, &self.config);
    }

    fn set_atlas(&mut self, a: &Atlas) {
        let size = wgpu::Extent3d { width: a.cols * a.cell_w, height: a.rows * a.cell_h, depth_or_array_layers: 1 };
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("atlas"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            tex.as_image_copy(),
            &a.pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size.width), rows_per_image: None },
            size,
        );
        self.atlas_tex = Some(tex);
        self.bind = None;
    }

    fn set_grid_size(&mut self, cols: u32, rows: u32) {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cells"),
            size: wgpu::Extent3d { width: cols, height: rows, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.cells_tex = Some(tex);
        self.bind = None;
    }

    fn ensure_bind(&mut self) {
        if self.bind.is_some() {
            return;
        }
        let cv = self.cells_tex.as_ref().unwrap().create_view(&Default::default());
        let av = self.atlas_tex.as_ref().unwrap().create_view(&Default::default());
        self.bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&cv) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&av) },
                wgpu::BindGroupEntry { binding: 2, resource: self.ubuf.as_entire_binding() },
            ],
        }));
    }

    /// Upload rows [r0, r1) of packed cell data.
    fn upload_rows(&self, cols: u32, r0: u32, r1: u32, data: &[[u32; 4]]) {
        if r1 <= r0 {
            return;
        }
        let tex = self.cells_tex.as_ref().unwrap();
        let start = (r0 * cols) as usize;
        let end = (r1 * cols) as usize;
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: r0, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&data[start..end]),
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(cols * 16), rows_per_image: None },
            wgpu::Extent3d { width: cols, height: r1 - r0, depth_or_array_layers: 1 },
        );
    }

    fn render_offscreen(&mut self, u: &Uniforms) -> wgpu::Texture {
        self.queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(u));
        self.ensure_bind();
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shot"),
            size: wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            rp.set_pipeline(&self.pipeline);
            rp.set_bind_group(0, self.bind.as_ref(), &[]);
            rp.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        tex
    }

    /// Returns (submitted at, present returned at) in mono ns, or None if no frame.
    fn render(&mut self, u: &Uniforms, before_present: impl FnOnce()) -> Option<(u64, u64)> {
        self.queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(u));
        self.ensure_bind();
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                return None;
            }
            _ => return None,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            rp.set_pipeline(&self.pipeline);
            rp.set_bind_group(0, self.bind.as_ref(), &[]);
            rp.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        let t_sub = mono_ns();
        before_present();
        self.queue.present(frame);
        Some((t_sub, mono_ns()))
    }
}

// ---------------------------------------------------------------- app

struct LatRow {
    frame: u64,
    t_ev: u64,
    t_sub: u64,
    t_pres_ret: u64,
    t_scanout: Option<u64>,
}

struct App {
    font: fontdue::Font,
    font_px: f32,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    wl: Option<wl::WlExtras>,
    atlas: Option<Atlas>,
    grid: Grid,
    packed: Vec<[u32; 4]>,
    prev: Vec<[u32; 4]>,
    origin: (u32, u32),
    n: u64,
    dirty: bool,
    pending_ev: Vec<u64>,
    frame_id: u64,
    lat: Vec<LatRow>,
    keylog: BufWriter<File>,
    mods: ModifiersState,
    last_key: String,
    backend: &'static str,
    selfbench_left: u64,
    selfbench_gap: Duration,
    next_synth: Option<Instant>,
    shot: Option<String>,
    started: Instant,
}

impl App {
    fn scale(&self) -> f64 {
        self.window.as_ref().map(|w| w.scale_factor()).unwrap_or(1.0)
    }

    /// Rebuild atlas and grid for the current font size and window size. Shrinks the font
    /// until at least 80 × 25 cells fit.
    fn relayout(&mut self) {
        let Some(win) = self.window.clone() else { return };
        let size = win.inner_size();
        let scale = self.scale() as f32;
        loop {
            let a = build_atlas(&self.font, self.font_px * scale);
            let cols = size.width / a.cell_w;
            let rows = size.height / a.cell_h;
            if (cols >= 80 && rows >= 25) || self.font_px <= 6.0 {
                let (cols, rows) = (cols.max(1), rows.max(1));
                self.origin = ((size.width - cols * a.cell_w) / 2, (size.height - rows * a.cell_h) / 2);
                self.grid = Grid::new(cols as usize, rows as usize);
                self.packed = vec![[0; 4]; (cols * rows) as usize];
                self.prev = vec![[u32::MAX; 4]; (cols * rows) as usize];
                let gpu = self.gpu.as_mut().unwrap();
                gpu.resize(size.width, size.height);
                gpu.set_atlas(&a);
                gpu.set_grid_size(cols, rows);
                self.atlas = Some(a);
                break;
            }
            self.font_px -= 1.0;
        }
        self.dirty = true;
    }

    fn status(&self) -> String {
        let a = self.atlas.as_ref().unwrap();
        let inh = match &self.wl {
            Some(w) if w.has_inhibit() => {
                format!("inhibit:{}{:?}", if w.inhibiting() { "on" } else { "off" }, w.state.inhibit_events.last())
            }
            Some(_) => "inhibit:n/a".into(),
            None => "inhibit:n/a(x11)".into(),
        };
        format!(
            "{} | font {}px×{:.2} cell {}x{} grid {}x{} | {} | {} | key: {} | Esc quit, Ctrl± size, Alt-Enter window, F12 inhibit",
            self.backend,
            self.font_px,
            self.scale(),
            a.cell_w,
            a.cell_h,
            self.grid.cols,
            self.grid.rows,
            self.gpu.as_ref().unwrap().info,
            inh,
            self.last_key
        )
    }

    fn update(&mut self) {
        self.n += 1;
        let st = self.status();
        draw_pattern(&mut self.grid, self.n, &st);
        self.dirty = true;
    }

    fn present(&mut self) {
        if !self.dirty || self.gpu.is_none() {
            return;
        }
        self.dirty = false;
        let a = self.atlas.as_ref().unwrap();
        // Pack and find changed rows.
        let cols = self.grid.cols;
        let (mut r0, mut r1) = (usize::MAX, 0);
        for (i, c) in self.grid.cells.iter().enumerate() {
            let tile = *a.index.get(&c.ch).unwrap_or(&(b'?' as u32 - 0x20));
            let p = [tile, c.fg, c.bg, 0];
            self.packed[i] = p;
            if self.prev[i] != p {
                let r = i / cols;
                r0 = r0.min(r);
                r1 = r1.max(r + 1);
            }
        }
        let gpu = self.gpu.as_mut().unwrap();
        if r0 < r1 {
            gpu.upload_rows(cols as u32, r0 as u32, r1 as u32, &self.packed);
            self.prev.copy_from_slice(&self.packed);
        }
        let u = Uniforms {
            a: [a.cell_w, a.cell_h, self.origin.0, self.origin.1],
            b: [cols as u32, self.grid.rows as u32, a.cols, 0],
            clear: [0.0, 0.0, 0.0, 1.0],
        };
        self.frame_id += 1;
        let fid = self.frame_id;
        if let Some(w) = &self.window {
            w.pre_present_notify();
        }
        let wl = &mut self.wl;
        let res = gpu.render(&u, || {
            if let Some(wl) = wl.as_mut() {
                wl.request_feedback(fid);
            }
        });
        if let Some((t_sub, t_ret)) = res {
            for t_ev in self.pending_ev.drain(..) {
                self.lat.push(LatRow { frame: fid, t_ev, t_sub, t_pres_ret: t_ret, t_scanout: None });
            }
            if let Some(path) = self.shot.take() {
                let tex = gpu.render_offscreen(&u);
                dump_frame(gpu, &tex, &path);
                eprintln!("SPIKE shot: {}", self.status());
                std::process::exit(0);
            }
        }
    }

    fn collect_presented(&mut self) {
        if let Some(wl) = self.wl.as_mut() {
            wl.pump();
            for (frame, t) in wl.state.presented.drain(..) {
                for r in self.lat.iter_mut().rev().take(4096) {
                    if r.frame == frame {
                        r.t_scanout = t;
                    }
                }
            }
        }
    }

    fn on_key(&mut self, el: &ActiveEventLoop, ev: &KeyEvent, t_ev: u64) {
        let _ = writeln!(
            self.keylog,
            "{t_ev} {:?} phys={:?} logical={:?} nomods={:?} text={:?} text_all={:?} loc={:?} mods={:?} repeat={}",
            ev.state,
            ev.physical_key,
            ev.logical_key,
            ev.key_without_modifiers(),
            ev.text,
            ev.text_with_all_modifiers(),
            ev.location,
            self.mods,
            ev.repeat
        );
        if ev.state != ElementState::Pressed {
            return;
        }
        let ctrl = self.mods.control_key();
        let alt = self.mods.alt_key();
        self.last_key = format!(
            "{}{}{}{:?}",
            if ctrl { "C-" } else { "" },
            if alt { "A-" } else { "" },
            if self.mods.shift_key() { "S-" } else { "" },
            ev.key_without_modifiers()
        );
        match (&ev.logical_key, ev.physical_key) {
            (Key::Named(NamedKey::Escape), _) => {
                self.finish();
                el.exit();
                return;
            }
            (Key::Named(NamedKey::Enter), _) if alt => {
                let w = self.window.as_ref().unwrap();
                w.set_fullscreen(if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) });
            }
            (_, PhysicalKey::Code(KeyCode::Equal | KeyCode::NumpadAdd)) if ctrl => {
                self.font_px = (self.font_px + 1.0).min(64.0);
                self.relayout();
                // undo if 80x25 no longer fits
                if self.grid.cols < 80 || self.grid.rows < 25 {
                    self.font_px -= 1.0;
                    self.relayout();
                }
            }
            (_, PhysicalKey::Code(KeyCode::Minus | KeyCode::NumpadSubtract)) if ctrl => {
                self.font_px = (self.font_px - 1.0).max(6.0);
                self.relayout();
            }
            (Key::Named(NamedKey::F12), _) => {
                if let Some(wl) = self.wl.as_mut() {
                    let on = !wl.inhibiting();
                    wl.set_inhibit(on);
                }
            }
            _ => {}
        }
        self.pending_ev.push(t_ev);
        self.update();
    }

    fn finish(&mut self) {
        // Give late presentation feedback a moment.
        for _ in 0..20 {
            self.collect_presented();
            if self.lat.iter().rev().take(3).all(|r| r.t_scanout.is_some()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.keylog.flush();
        let path = std::env::var("SPIKE_LAT").unwrap_or_else(|_| "spike-latency.csv".into());
        if let Ok(f) = File::create(&path) {
            let mut f = BufWriter::new(f);
            let _ = writeln!(f, "frame,ev_to_submit_us,ev_to_present_return_us,ev_to_scanout_us");
            for r in &self.lat {
                let _ = writeln!(
                    f,
                    "{},{},{},{}",
                    r.frame,
                    (r.t_sub - r.t_ev) / 1000,
                    (r.t_pres_ret - r.t_ev) / 1000,
                    r.t_scanout.map(|s| (s.saturating_sub(r.t_ev) / 1000).to_string()).unwrap_or_default()
                );
            }
        }
        let pct = |mut v: Vec<u64>| -> String {
            if v.is_empty() {
                return "n/a".into();
            }
            v.sort_unstable();
            let p = |q: f64| v[((v.len() as f64 * q).ceil() as usize).saturating_sub(1).min(v.len() - 1)] as f64 / 1000.0;
            format!("n={} p50={:.2}ms p99={:.2}ms max={:.2}ms", v.len(), p(0.5), p(0.99), p(1.0))
        };
        // Skip the first 5 samples (startup / pipeline warm-up).
        let rows: Vec<&LatRow> = self.lat.iter().skip(5).collect();
        eprintln!("SPIKE gpu: {}", self.gpu.as_ref().map(|g| g.info.as_str()).unwrap_or(""));
        eprintln!("SPIKE ev->submit         {}", pct(rows.iter().map(|r| (r.t_sub - r.t_ev) / 1000).collect()));
        eprintln!("SPIKE ev->present-return {}", pct(rows.iter().map(|r| (r.t_pres_ret - r.t_ev) / 1000).collect()));
        eprintln!(
            "SPIKE ev->scanout        {}",
            pct(rows.iter().filter_map(|r| r.t_scanout.map(|s| s.saturating_sub(r.t_ev) / 1000)).collect())
        );
        if let Some(a) = &self.atlas {
            eprintln!("SPIKE atlas build {:.2}ms", a.build_ms);
        }
    }
}

fn dump_frame(gpu: &Gpu, tex: &wgpu::Texture, path: &str) {
    let (w, h) = (gpu.config.width, gpu.config.height);
    let bpr = (w * 4).div_ceil(256) * 256;
    let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: (bpr * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_buffer(
        tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bpr), rows_per_image: None },
        },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    gpu.queue.submit([enc.finish()]);
    buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let data = buf.slice(..).get_mapped_range().expect("map");
    let bgr = matches!(gpu.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    for y in 0..h {
        for x in 0..w {
            let i = (y * bpr + x * 4) as usize;
            let (r, g, b) = if bgr { (data[i + 2], data[i + 1], data[i]) } else { (data[i], data[i + 1], data[i + 2]) };
            out.extend_from_slice(&[r, g, b]);
        }
    }
    std::fs::write(path, out).expect("write shot");
    eprintln!("SPIKE wrote {path} ({w}x{h})");
}

trait AppEv {
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent);
}

impl App {
    fn resumed_inner(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut attrs = Window::default_attributes().with_title("JUGGLER grid spike");
        {
            use winit::platform::wayland::WindowAttributesExtWayland;
            attrs = WindowAttributesExtWayland::with_name(attrs, "com.airadiolabs.juggler", "juggler");
        }
        if !env_flag("SPIKE_WINDOWED") {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        } else {
            attrs = attrs.with_inner_size(winit::dpi::LogicalSize::new(1100.0, 700.0));
        }
        let window = Arc::new(el.create_window(attrs).expect("window"));
        self.backend = match window.display_handle().map(|h| h.as_raw()) {
            Ok(RawDisplayHandle::Wayland(_)) => "wayland",
            Ok(RawDisplayHandle::Xlib(_)) | Ok(RawDisplayHandle::Xcb(_)) => "x11",
            _ => "other",
        };
        if let (Ok(RawDisplayHandle::Wayland(d)), Ok(RawWindowHandle::Wayland(s))) = (
            window.display_handle().map(|h| h.as_raw()),
            window.window_handle().map(|h| h.as_raw()),
        ) {
            match unsafe { wl::WlExtras::new(d.display.as_ptr(), s.surface.as_ptr()) } {
                Ok(mut x) => {
                    eprintln!(
                        "SPIKE wayland extras: shortcuts-inhibit={} presentation-time={} clock={:?}",
                        x.has_inhibit(),
                        x.has_presentation(),
                        x.state.clock_id
                    );
                    if env_flag("SPIKE_INHIBIT") {
                        x.set_inhibit(true);
                    }
                    self.wl = Some(x);
                }
                Err(e) => eprintln!("SPIKE wayland extras failed: {e}"),
            }
        }
        self.gpu = Some(Gpu::new(window.clone()));
        self.window = Some(window);
        self.relayout();
        self.update();
        eprintln!("SPIKE start: {}", self.status());
        if self.selfbench_left > 0 {
            self.next_synth = Some(Instant::now() + Duration::from_millis(500));
        }
    }
}

impl AppEv for App {
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let t_ev = mono_ns();
        self.window_event_inner(el, event, t_ev);
        // Spike only: keep the log usable when the process is killed.
        let _ = self.keylog.flush();
    }
}

impl App {
    fn window_event_inner(&mut self, el: &ActiveEventLoop, event: WindowEvent, t_ev: u64) {
        match event {
            WindowEvent::KeyboardInput { event, .. } => self.on_key(el, &event, t_ev),
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                let _ = writeln!(self.keylog, "{t_ev} modifiers {:?}", self.mods);
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let _ = writeln!(self.keylog, "{t_ev} resized {:?} scale {}", self.window.as_ref().unwrap().inner_size(), self.scale());
                self.relayout();
                self.update();
            }
            WindowEvent::RedrawRequested => self.dirty = true,
            WindowEvent::Focused(f) => {
                let _ = writeln!(self.keylog, "{t_ev} focused {f}");
                if f && std::env::var("SPIKE_INHIBIT").as_deref() == Ok("2") {
                    if let Some(wl) = self.wl.as_mut() {
                        if !wl.inhibiting() {
                            wl.set_inhibit(true);
                            let _ = writeln!(self.keylog, "{t_ev} inhibit requested after focus");
                        }
                    }
                }
            }
            WindowEvent::CloseRequested => {
                // Logged, not obeyed: in full screen this is how Alt-F4 shows up.
                let _ = writeln!(self.keylog, "{t_ev} close-requested");
                self.last_key = "CloseRequested".into();
                self.update();
            }
            _ => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.resumed_inner(el)
    }
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        AppEv::window_event(self, el, id, event)
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(t) = self.next_synth {
            if Instant::now() >= t {
                self.pending_ev.push(mono_ns());
                self.update();
                self.selfbench_left -= 1;
                self.next_synth = if self.selfbench_left > 0 { Some(Instant::now() + self.selfbench_gap) } else { None };
            }
        }
        self.present();
        self.collect_presented();
        if self.selfbench_left == 0 && self.next_synth.is_none() && std::env::var("SPIKE_SELFBENCH").is_ok() && self.started.elapsed() > Duration::from_secs(1) {
            self.finish();
            el.exit();
            return;
        }
        match self.next_synth {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(100))),
        }
    }
}

fn main() {
    let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default()).expect("font");
    let keylog = std::env::var("SPIKE_KEYLOG").unwrap_or_else(|_| "spike-keys.log".into());
    let selfbench: u64 = std::env::var("SPIKE_SELFBENCH").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let gap: u64 = std::env::var("SPIKE_SELFBENCH_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(50);
    let mut app = App {
        font,
        font_px: std::env::var("SPIKE_FONT_PX").ok().and_then(|v| v.parse().ok()).unwrap_or(16.0),
        window: None,
        gpu: None,
        wl: None,
        atlas: None,
        grid: Grid::new(1, 1),
        packed: vec![],
        prev: vec![],
        origin: (0, 0),
        n: 0,
        dirty: false,
        pending_ev: vec![],
        frame_id: 0,
        lat: vec![],
        keylog: BufWriter::new(File::create(keylog).expect("keylog")),
        mods: ModifiersState::empty(),
        last_key: String::new(),
        backend: "",
        selfbench_left: selfbench,
        selfbench_gap: Duration::from_millis(gap),
        next_synth: None,
        shot: std::env::var("SPIKE_SHOT").ok(),
        started: Instant::now(),
    };
    let el = EventLoop::new().expect("event loop");
    el.set_control_flow(ControlFlow::Wait);
    el.run_app(&mut app).expect("run");
}
