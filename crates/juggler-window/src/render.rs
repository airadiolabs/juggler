//! The GPU grid renderer: one full-screen triangle; the fragment shader finds its cell in a
//! cell texture (glyph tile, foreground, background) and the glyph coverage in an atlas built
//! from the bundled font at startup. Only rows that changed are uploaded.

use std::collections::HashMap;
use std::sync::Arc;

use juggler_ui::grid::Grid;
use winit::window::Window;

use crate::boxdraw;

pub const FONT: &[u8] =
    include_bytes!("../../../assets/fonts/ibm-plex-mono/IBMPlexMono-Regular.ttf");

pub struct Atlas {
    pub cell_w: u32,
    pub cell_h: u32,
    cols: u32,
    rows: u32,
    pixels: Vec<u8>,
    ascii: [u32; 128],
    other: HashMap<char, u32>,
    fallback: u32,
}

impl Atlas {
    pub fn tile(&self, c: char) -> u32 {
        let u = c as u32;
        if u < 128 {
            return self.ascii[u as usize];
        }
        *self.other.get(&c).unwrap_or(&self.fallback)
    }
}

fn glyph_set() -> Vec<char> {
    let mut v: Vec<char> = (0x20u8..=0x7E).map(|b| b as char).collect();
    v.extend((0xA0u32..=0xFF).filter_map(char::from_u32));
    v.extend((0x2500u32..=0x259F).filter_map(char::from_u32));
    v.extend("·•■▲►▼◄←↑→↓↔↕⇧♪√∞≡±≥≤÷≈°✓…–—‘’“”×»«♦−★⚠".chars());
    v
}

/// Build the atlas for a cell of `cell_w` × `cell_h` pixels. The cell size comes from the screen
/// (text mode: a fixed grid fills it), so glyphs are drawn to the cell, not the cell to the font:
/// sized by height, stretched or narrowed to the width, and thickened toward the weight of a
/// VGA text screen.
pub fn build_atlas(font: &fontdue::Font, cell_w: u32, cell_h: u32) -> Atlas {
    let (cell_w, cell_h) = (cell_w.max(1), cell_h.max(2));
    // The font's line is 1.3 em; text mode letters fill more of the cell than that allows,
    // with the baseline about three quarters down.
    let px = cell_h as f32 / 1.15;
    let baseline = (cell_h as f32 * 0.77).round() as i32;
    let advance = font.metrics('M', px).advance_width.max(1.0);
    let sx = cell_w as f32 / advance;
    let bold = ((cell_w as f32 / 14.0).round() as usize).max(1);
    // Thickening grows strokes to the right; start half of it to the left to stay centred.
    let shift = bold as f32 / 2.0;
    let chars = glyph_set();
    let cols = 32u32;
    let rows = (chars.len() as u32).div_ceil(cols);
    let aw = (cols * cell_w) as usize;
    let (w, h) = (cell_w as usize, cell_h as usize);
    let mut pixels = vec![0u8; aw * (rows * cell_h) as usize];
    let mut ascii = [0u32; 128];
    let mut other = HashMap::new();
    let mut tile = vec![0u8; w * h];
    for (i, &c) in chars.iter().enumerate() {
        if (c as u32) < 128 {
            ascii[c as usize] = i as u32;
        } else {
            other.insert(c, i as u32);
        }
        if !boxdraw::draw(c, w, h, &mut tile) {
            tile.iter_mut().for_each(|p| *p = 0);
            if c != ' ' {
                let (m, bmp) = font.rasterize(c, px);
                let y0 = baseline - (m.height as i32 + m.ymin);
                for gy in 0..m.height {
                    let y = y0 + gy as i32;
                    if y < 0 || y as usize >= h {
                        continue;
                    }
                    let src = &bmp[gy * m.width..(gy + 1) * m.width];
                    for (x, out) in tile[y as usize * w..(y as usize + 1) * w]
                        .iter_mut()
                        .enumerate()
                    {
                        *out = sample(src, (x as f32 + 0.5 + shift) / sx - 0.5 - m.xmin as f32);
                    }
                }
                thicken(&mut tile, w, bold);
            }
        }
        let (tx, ty) = (
            (i as u32 % cols) as usize * w,
            (i as u32 / cols) as usize * h,
        );
        for y in 0..h {
            pixels[(ty + y) * aw + tx..(ty + y) * aw + tx + w]
                .copy_from_slice(&tile[y * w..y * w + w]);
        }
    }
    let fallback = ascii[b'?' as usize];
    Atlas {
        cell_w,
        cell_h,
        cols,
        rows,
        pixels,
        ascii,
        other,
        fallback,
    }
}

/// The frame drawn on the CPU, as RGB rows: what the GPU shows, for previews and tests.
pub fn cpu_frame(grid: &Grid, atlas: &Atlas) -> (u32, u32, Vec<u8>) {
    let (cw, ch) = (atlas.cell_w as usize, atlas.cell_h as usize);
    let (w, h) = (grid.cols() * cw, grid.rows() * ch);
    let aw = (atlas.cols * atlas.cell_w) as usize;
    let mut out = vec![0u8; w * h * 3];
    for (i, c) in grid.cells().iter().enumerate() {
        let (cx, cy) = (i % grid.cols(), i / grid.cols());
        let t = atlas.tile(c.ch);
        let (tx, ty) = (
            (t % atlas.cols) as usize * cw,
            (t / atlas.cols) as usize * ch,
        );
        for y in 0..ch {
            for x in 0..cw {
                let a = atlas.pixels[(ty + y) * aw + tx + x] as u32;
                let o = ((cy * ch + y) * w + cx * cw + x) * 3;
                for (k, (f, b)) in [(c.fg.0, c.bg.0), (c.fg.1, c.bg.1), (c.fg.2, c.bg.2)]
                    .into_iter()
                    .enumerate()
                {
                    out[o + k] = ((f as u32 * a + b as u32 * (255 - a)) / 255) as u8;
                }
            }
        }
    }
    (w as u32, h as u32, out)
}

/// Linear sample of one glyph row at fractional column `x`.
fn sample(row: &[u8], x: f32) -> u8 {
    let x0 = x.floor();
    let t = x - x0;
    let at = |i: f32| -> f32 {
        if i < 0.0 || i as usize >= row.len() {
            0.0
        } else {
            row[i as usize] as f32
        }
    };
    (at(x0) * (1.0 - t) + at(x0 + 1.0) * t).round() as u8
}

/// Widen every stroke by `n` pixels to the right: each pixel takes the strongest of itself and
/// the `n` to its left.
fn thicken(tile: &mut [u8], w: usize, n: usize) {
    for row in tile.chunks_mut(w) {
        for x in (0..w).rev() {
            let m = row[x.saturating_sub(n)..=x]
                .iter()
                .copied()
                .max()
                .unwrap_or(0);
            row[x] = m;
        }
    }
}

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

pub struct Gpu {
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
    packed: Vec<[u32; 4]>,
    prev: Vec<[u32; 4]>,
    grid_size: (u32, u32),
    cell: (u32, u32),
    atlas_cols: u32,
    pub origin: (u32, u32),
    pub info: String,
}

impl Gpu {
    pub fn new(window: Arc<Window>) -> Result<Gpu, String> {
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(window.clone())),
        );
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| format!("GPU surface: {e}"))?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no usable GPU adapter: {e}"))?;
        let ai = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_limits:
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|e| format!("GPU device: {e}"))?;
        let caps = surface.get_capabilities(&adapter);
        // A non-sRGB target, so theme colors reach the screen exactly as written.
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let present_mode = match std::env::var("JUGGLER_PRESENT").as_deref() {
            Ok("fifo") => wgpu::PresentMode::Fifo,
            _ if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) => {
                wgpu::PresentMode::Mailbox
            }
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
            label: Some("grid"),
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
            label: Some("grid"),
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
        let info = format!("{} / {:?} / {:?}", ai.name, ai.backend, present_mode);
        Ok(Gpu {
            surface,
            device,
            queue,
            config,
            pipeline,
            layout,
            ubuf,
            cells_tex: None,
            atlas_tex: None,
            bind: None,
            packed: Vec::new(),
            prev: Vec::new(),
            grid_size: (0, 0),
            cell: (1, 1),
            atlas_cols: 1,
            origin: (0, 0),
            info,
        })
    }

    /// Lay out for a window size and atlas: returns the grid size that fits.
    pub fn layout(&mut self, width: u32, height: u32, atlas: &Atlas) -> (u32, u32) {
        self.config.width = width.max(1);
        self.config.height = height.max(1);
        self.surface.configure(&self.device, &self.config);
        let cols = (width / atlas.cell_w).max(1);
        let rows = (height / atlas.cell_h).max(1);
        self.origin = (
            (width - cols * atlas.cell_w) / 2,
            (height - rows * atlas.cell_h) / 2,
        );
        self.cell = (atlas.cell_w, atlas.cell_h);
        self.atlas_cols = atlas.cols;

        let size = wgpu::Extent3d {
            width: atlas.cols * atlas.cell_w,
            height: atlas.rows * atlas.cell_h,
            depth_or_array_layers: 1,
        };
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
            &atlas.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width),
                rows_per_image: None,
            },
            size,
        );
        self.atlas_tex = Some(tex);
        self.cells_tex = Some(self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("cells"),
            size: wgpu::Extent3d {
                width: cols,
                height: rows,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Uint,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        }));
        let n = (cols * rows) as usize;
        self.packed = vec![[0; 4]; n];
        self.prev = vec![[u32::MAX; 4]; n];
        self.grid_size = (cols, rows);
        let cv = self
            .cells_tex
            .as_ref()
            .unwrap()
            .create_view(&Default::default());
        let av = self
            .atlas_tex
            .as_ref()
            .unwrap()
            .create_view(&Default::default());
        self.bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&cv),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&av),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: self.ubuf.as_entire_binding(),
                },
            ],
        }));
        (cols, rows)
    }

    /// Draw `grid` and present it. `before_present` runs between submit and present (the
    /// Wayland presentation-feedback request goes there). Returns false if no frame was shown.
    pub fn present(&mut self, grid: &Grid, atlas: &Atlas, before_present: impl FnOnce()) -> bool {
        let (cols, rows) = self.grid_size;
        if grid.cols() != cols as usize || grid.rows() != rows as usize {
            return false;
        }
        let (mut r0, mut r1) = (usize::MAX, 0);
        for (i, c) in grid.cells().iter().enumerate() {
            let p = [atlas.tile(c.ch), c.fg.packed(), c.bg.packed(), 0];
            self.packed[i] = p;
            if self.prev[i] != p {
                let r = i / cols as usize;
                r0 = r0.min(r);
                r1 = r1.max(r + 1);
            }
        }
        if r0 < r1 {
            let (start, end) = (r0 * cols as usize, r1 * cols as usize);
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: self.cells_tex.as_ref().unwrap(),
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: 0,
                        y: r0 as u32,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&self.packed[start..end]),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(cols * 16),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width: cols,
                    height: (r1 - r0) as u32,
                    depth_or_array_layers: 1,
                },
            );
            self.prev[start..end].copy_from_slice(&self.packed[start..end]);
        }
        let u = Uniforms {
            a: [self.cell.0, self.cell.1, self.origin.0, self.origin.1],
            b: [cols, rows, self.atlas_cols, 0],
            clear: [0.0, 0.0, 0.0, 1.0],
        };
        self.queue
            .write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&u));
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                self.surface.configure(&self.device, &self.config);
                // Everything must be re-uploaded on the next frame.
                self.prev.iter_mut().for_each(|p| *p = [u32::MAX; 4]);
                return false;
            }
            _ => return false,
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
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            rp.set_pipeline(&self.pipeline);
            rp.set_bind_group(0, self.bind.as_ref(), &[]);
            rp.draw(0..3, 0..1);
        }
        self.queue.submit([enc.finish()]);
        before_present();
        self.queue.present(frame);
        true
    }

    /// Debug aid: render the last uploaded grid offscreen and save it as a binary PPM.
    pub fn screenshot(&self, path: &std::path::Path) -> Result<(), String> {
        let (w, h) = (self.config.width, self.config.height);
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("screenshot"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        let bpr = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut rp = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            rp.set_pipeline(&self.pipeline);
            rp.set_bind_group(0, self.bind.as_ref(), &[]);
            rp.draw(0..3, 0..1);
        }
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| e.to_string())?;
        let data = buf
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let bgr = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm);
        let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
        for y in 0..h {
            for x in 0..w {
                let i = (y * bpr + x * 4) as usize;
                let px = if bgr {
                    [data[i + 2], data[i + 1], data[i]]
                } else {
                    [data[i], data[i + 1], data[i + 2]]
                };
                out.extend_from_slice(&px);
            }
        }
        std::fs::write(path, out).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod glyph_tests {
    use super::*;

    /// Every character the atlas holds is drawn by the bundled font or as geometry, so nothing
    /// the screens use falls back to `?`.
    #[test]
    fn every_atlas_character_has_a_glyph() {
        let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default()).unwrap();
        let missing: String = glyph_set()
            .into_iter()
            .filter(|c| !boxdraw::is_geometric(*c) && *c != ' ' && font.lookup_glyph_index(*c) == 0)
            .collect();
        assert!(missing.is_empty(), "no glyph for: {missing}");
    }

    /// Every character outside ASCII that the screens' or the engine's source holds is in the
    /// atlas: a message never shows a `?` for a dash or a symbol.
    #[test]
    fn every_character_the_screens_use_is_in_the_atlas() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut used = std::collections::BTreeSet::new();
        let mut dirs = vec![root.join("juggler-ui/src"), root.join("juggler-core/src")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    used.extend(
                        std::fs::read_to_string(&p)
                            .unwrap()
                            .chars()
                            .filter(|c| !c.is_ascii()),
                    );
                }
            }
        }
        let have: std::collections::BTreeSet<char> = glyph_set().into_iter().collect();
        let missing: String = used.difference(&have).collect();
        assert!(missing.is_empty(), "not in the atlas: {missing}");
    }
}
