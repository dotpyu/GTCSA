use crate::RenderContext;
use crate::text::{EM_PER_TEXT_UNIT, MIN_EM_PX, TextAtlas};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// Design-space reference resolution every HUD/menu panel is authored against.
pub const UI_REF_WIDTH: f32 = 1920.0;
pub const UI_REF_HEIGHT: f32 = 1080.0;
/// Clamp for the resolution-derived factor: below 0.6 text stops being legible,
/// above 2.0 a 4K/8K window would push panels off-screen.
pub const UI_MIN_SCALE: f32 = 0.6;
pub const UI_MAX_SCALE: f32 = 2.0;
/// Safe-area inset in reference units (~1.5% of the 1080p height). Every
/// anchor is placed on the safe rectangle, so no panel can touch the bezel.
pub const UI_SAFE_INSET: f32 = 16.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct HudVertex {
    pub pos: [f32; 2],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct HudUniform {
    screen_size: [f32; 2],
    _pad: [f32; 2],
}

/// Screen anchors used by every panel. Offsets passed to [`UiLayout::rect`] are
/// relative to the anchor, in reference units (positive = right/down).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAnchor {
    TopLeft,
    TopCenter,
    TopRight,
    CenterLeft,
    Center,
    CenterRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

/// A physical-pixel rectangle after snapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    /// True when `self` fully contains `other` (0.5 px tolerance for snapping).
    pub fn contains_rect(&self, other: &UiRect) -> bool {
        other.x >= self.x - 0.5
            && other.y >= self.y - 0.5
            && other.right() <= self.right() + 0.5
            && other.bottom() <= self.bottom() + 0.5
    }

    /// True when the two rectangles share more than a snapped edge.
    pub fn intersects(&self, other: &UiRect) -> bool {
        self.x + 0.5 < other.right()
            && other.x + 0.5 < self.right()
            && self.y + 0.5 < other.bottom()
            && other.y + 0.5 < self.bottom()
    }
}

/// Resolution-derived UI scale plus DPI accounting.
///
/// `scale = clamp(min(logical_width / 1920, logical_height / 1080), 0.6, 2.0)`
///
/// `logical = physical / dpi`, so a 3840x2160 window at 200% DPI resolves to
/// 1920x1080 logical and scales 1.0 instead of 2.0 — the compositor already
/// doubled the pixels. Geometry is authored in reference units and multiplied
/// by `unit = scale * dpi` exactly once when it becomes physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiLayout {
    pub physical: (f32, f32),
    pub dpi: f32,
    /// Resolution-derived (or user-forced) UI factor, 0.6..=2.0.
    pub scale: f32,
    /// Physical pixels per reference unit: `scale * dpi`.
    pub unit: f32,
    /// Visible size in reference units: `physical / unit`.
    pub design: (f32, f32),
}

impl UiLayout {
    pub fn new(width: u32, height: u32, dpi: f32, ui_scale: Option<f32>) -> Self {
        let dpi = if dpi.is_finite() && dpi > 0.05 {
            dpi
        } else {
            1.0
        };
        let pw = width.max(1) as f32;
        let ph = height.max(1) as f32;
        let logical_w = pw / dpi;
        let logical_h = ph / dpi;
        let auto = (logical_w / UI_REF_WIDTH)
            .min(logical_h / UI_REF_HEIGHT)
            .clamp(UI_MIN_SCALE, UI_MAX_SCALE);
        let scale = ui_scale.unwrap_or(auto).clamp(UI_MIN_SCALE, UI_MAX_SCALE);
        let unit = scale * dpi;
        Self {
            physical: (pw, ph),
            dpi,
            scale,
            unit,
            design: (pw / unit, ph / unit),
        }
    }

    /// The resolution-derived factor before any `--ui-scale` override.
    pub fn auto_scale(width: u32, height: u32, dpi: f32) -> f32 {
        Self::new(width, height, dpi, None).scale
    }

    /// Safe rectangle in physical pixels.
    pub fn safe(&self) -> UiRect {
        let inset = UI_SAFE_INSET * self.unit;
        UiRect {
            x: inset.round(),
            y: inset.round(),
            w: (self.physical.0 - inset * 2.0).max(1.0).round(),
            h: (self.physical.1 - inset * 2.0).max(1.0).round(),
        }
    }

    /// Anchor point in physical pixels, placed on the safe rectangle.
    pub fn anchor(&self, anchor: UiAnchor) -> (f32, f32) {
        let safe = self.safe();
        let cx = safe.x + safe.w * 0.5;
        let cy = safe.y + safe.h * 0.5;
        match anchor {
            UiAnchor::TopLeft => (safe.x, safe.y),
            UiAnchor::TopCenter => (cx, safe.y),
            UiAnchor::TopRight => (safe.right(), safe.y),
            UiAnchor::CenterLeft => (safe.x, cy),
            UiAnchor::Center => (cx, cy),
            UiAnchor::CenterRight => (safe.right(), cy),
            UiAnchor::BottomLeft => (safe.x, safe.bottom()),
            UiAnchor::BottomCenter => (cx, safe.bottom()),
            UiAnchor::BottomRight => (safe.right(), safe.bottom()),
        }
    }

    /// Anchor-relative rectangle in physical pixels. Offsets/sizes are in
    /// reference units; the result is snapped to whole physical pixels so the
    /// rasterised glyph atlas and panel borders stay crisp. For centre anchors
    /// `dx` moves the rectangle's centre; for right/bottom anchors it moves the
    /// right/bottom edge.
    pub fn rect(&self, anchor: UiAnchor, dx: f32, dy: f32, w: f32, h: f32) -> UiRect {
        let (ax, ay) = self.anchor(anchor);
        let width = (w * self.unit).round().max(1.0);
        let height = (h * self.unit).round().max(1.0);
        let mut x = ax + dx * self.unit;
        let mut y = ay + dy * self.unit;
        match anchor {
            UiAnchor::TopLeft | UiAnchor::CenterLeft | UiAnchor::BottomLeft => {}
            UiAnchor::TopCenter | UiAnchor::Center | UiAnchor::BottomCenter => x -= width * 0.5,
            UiAnchor::TopRight | UiAnchor::CenterRight | UiAnchor::BottomRight => x -= width,
        }
        match anchor {
            UiAnchor::TopLeft | UiAnchor::TopCenter | UiAnchor::TopRight => {}
            UiAnchor::CenterLeft | UiAnchor::Center | UiAnchor::CenterRight => y -= height * 0.5,
            UiAnchor::BottomLeft | UiAnchor::BottomCenter | UiAnchor::BottomRight => y -= height,
        }
        // Keep right/bottom anchored panels fully inside the safe area after
        // rounding (a half-pixel can otherwise spill past the inset).
        let safe = self.safe();
        let x = x.round().min(safe.right() - width).max(safe.x);
        let y = y.round().min(safe.bottom() - height).max(safe.y);
        UiRect {
            x,
            y,
            w: width,
            h: height,
        }
    }

    /// Em size in physical pixels for a design-space text scale. One design
    /// text unit is 1/10 em, matching the 5x7 font this replaced.
    pub fn text_em(&self, design_scale: f32) -> f32 {
        (design_scale * EM_PER_TEXT_UNIT * self.unit)
            .round()
            .max(MIN_EM_PX)
    }

    /// Convert a reference-unit length to physical pixels.
    pub fn px(&self, units: f32) -> f32 {
        (units * self.unit).round()
    }
}

/// Lightweight 2D batching HUD renderer with a scalable glyph atlas.
pub struct Hud2d {
    pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    vertex_buf: wgpu::Buffer,
    max_verts: usize,
    pub vertices: Vec<HudVertex>,
    text: TextAtlas,
}

impl Hud2d {
    pub fn new(ctx: &RenderContext) -> Self {
        // Text now costs six vertices per glyph instead of up to 210 for the
        // 5x7 bitmap (35 lit cells), so the documented 65,536-vertex pool is
        // enough for the splash menu, six-card lobby, journal and full HUD.
        // The v0.2.2 Phase 2b bundle had raised it to 131,072 for bitmap text.
        let max_verts = 65_536;
        let text = TextAtlas::new(ctx);
        let uniform_buf = ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("hud_u"),
                contents: bytemuck::bytes_of(&HudUniform {
                    screen_size: [ctx.size.0 as f32, ctx.size.1 as f32],
                    _pad: [0.0; 2],
                }),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let vertex_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hud_vb"),
            size: (max_verts * std::mem::size_of::<HudVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bgl = ctx
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("hud_bgl"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::VERTEX,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("hud_bg"),
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&text.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&text.sampler),
                },
            ],
        });

        let shader = ctx.load_shader_standalone(
            "hud_2d",
            include_str!("../../../assets/shaders/hud_2d.wgsl"),
        );
        let pl = ctx
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("hud_pl"),
                bind_group_layouts: &[Some(&bgl)],
                immediate_size: 0,
            });
        let pipeline = ctx
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("hud_pipeline"),
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<HudVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &[
                            wgpu::VertexAttribute {
                                offset: 0,
                                shader_location: 0,
                                format: wgpu::VertexFormat::Float32x2,
                            },
                            wgpu::VertexAttribute {
                                offset: 8,
                                shader_location: 1,
                                format: wgpu::VertexFormat::Float32x2,
                            },
                            wgpu::VertexAttribute {
                                offset: 16,
                                shader_location: 2,
                                format: wgpu::VertexFormat::Float32x4,
                            },
                        ],
                    })],
                    compilation_options: Default::default(),
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: ctx.config.format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                multiview_mask: None,
                cache: None,
            });

        Self {
            pipeline,
            uniform_buf,
            bind_group,
            vertex_buf,
            max_verts,
            vertices: Vec::with_capacity(4096),
            text,
        }
    }

    pub fn clear(&mut self) {
        self.vertices.clear();
    }

    pub fn max_verts(&self) -> usize {
        self.max_verts
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    /// Diagnostic string for `--font-diag` / logs.
    pub fn font_report(&self) -> String {
        self.text.report()
    }

    pub fn font_missing_count(&self) -> u32 {
        self.text.font.missing_glyphs()
    }

    pub fn font_has_cjk(&self) -> bool {
        self.text.font.has_cjk_fallback()
    }

    fn push_quad(&mut self, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], color: [f32; 4]) {
        if self.vertices.len() + 6 > self.max_verts {
            return;
        }
        let x0 = x.round();
        let y0 = y.round();
        let x1 = x0 + w.max(1.0).round();
        let y1 = y0 + h.max(1.0).round();
        let [u0, v0, u1, v1] = uv;
        self.vertices.extend_from_slice(&[
            HudVertex {
                pos: [x0, y0],
                uv: [u0, v0],
                color,
            },
            HudVertex {
                pos: [x1, y0],
                uv: [u1, v0],
                color,
            },
            HudVertex {
                pos: [x1, y1],
                uv: [u1, v1],
                color,
            },
            HudVertex {
                pos: [x0, y0],
                uv: [u0, v0],
                color,
            },
            HudVertex {
                pos: [x1, y1],
                uv: [u1, v1],
                color,
            },
            HudVertex {
                pos: [x0, y1],
                uv: [u0, v1],
                color,
            },
        ]);
    }

    pub fn push_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let uv = self.text.white_uv();
        self.push_quad(x, y, w, h, uv, color);
    }

    pub fn push_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        thickness: f32,
        color: [f32; 4],
    ) {
        if self.vertices.len() + 6 > self.max_verts {
            return;
        }
        let dx = x1 - x0;
        let dy = y1 - y0;
        let len = (dx * dx + dy * dy).sqrt().max(0.001);
        let nx = -dy / len * (thickness * 0.5);
        let ny = dx / len * (thickness * 0.5);
        let [u0, v0, _, _] = self.text.white_uv();
        let uv = [u0, v0];
        self.vertices.extend_from_slice(&[
            HudVertex {
                pos: [x0 + nx, y0 + ny],
                uv,
                color,
            },
            HudVertex {
                pos: [x1 + nx, y1 + ny],
                uv,
                color,
            },
            HudVertex {
                pos: [x1 - nx, y1 - ny],
                uv,
                color,
            },
            HudVertex {
                pos: [x0 + nx, y0 + ny],
                uv,
                color,
            },
            HudVertex {
                pos: [x1 - nx, y1 - ny],
                uv,
                color,
            },
            HudVertex {
                pos: [x0 - nx, y0 - ny],
                uv,
                color,
            },
        ]);
    }

    /// Draws `text` with its top-left at `(x, y)` and an em size of `px`.
    /// ASCII is upper-cased to keep the pre-font HUD look; uncovered codepoints
    /// are reported once, then drawn as `?` (or the 5x7 bitmap if no face
    /// loaded at all) so a missing CJK font is visible in the log, not silent.
    pub fn push_text(&mut self, x: f32, y: f32, px: f32, text: &str, color: [f32; 4]) {
        let px = px.max(MIN_EM_PX).round();
        let ascent = self.text.ascent(px, 0);
        let mut cx = x.round();
        let baseline = (y + ascent).round();
        for ch in text.chars() {
            let c = ch.to_ascii_uppercase();
            if let Some(q) = self.text.glyph(c, px) {
                if q.width > 0.0 && q.height > 0.0 {
                    self.push_quad(
                        cx + q.left,
                        baseline + q.top,
                        q.width,
                        q.height,
                        q.uv,
                        color,
                    );
                }
                cx += q.advance;
            } else if let Some(q) = self.text.replacement_glyph(c, px) {
                if q.width > 0.0 && q.height > 0.0 {
                    self.push_quad(
                        cx + q.left,
                        baseline + q.top,
                        q.width,
                        q.height,
                        q.uv,
                        color,
                    );
                }
                cx += q.advance;
            } else {
                self.push_bitmap_text(cx, y, px / EM_PER_TEXT_UNIT, &c.to_string(), color);
                cx += 6.0 * (px / EM_PER_TEXT_UNIT);
            }
        }
    }

    /// Width of `text` in physical pixels at em size `px`; mirrors `push_text`
    /// (upper-cased ASCII, `?` advance for uncovered codepoints).
    pub fn measure_text(&mut self, text: &str, px: f32) -> f32 {
        let px = px.max(MIN_EM_PX).round();
        let upper: String = text.chars().map(|c| c.to_ascii_uppercase()).collect();
        self.text.measure(&upper, px)
    }

    fn push_bitmap_text(&mut self, x: f32, y: f32, scale: f32, text: &str, color: [f32; 4]) {
        let mut cx = x;
        for ch in text.chars() {
            if let Some(rows) = glyph_5x7(ch) {
                for (ry, row) in rows.iter().enumerate() {
                    for rx in 0..5 {
                        if (row >> (4 - rx)) & 1 == 1 {
                            self.push_rect(
                                cx + rx as f32 * scale,
                                y + ry as f32 * scale,
                                scale,
                                scale,
                                color,
                            );
                        }
                    }
                }
            }
            cx += 6.0 * scale;
        }
    }

    /// Uploads glyphs rasterised since the last frame. Must run before the
    /// render pass samples the atlas.
    pub fn flush_text(&mut self, queue: &wgpu::Queue) {
        self.text.flush(queue);
    }

    pub fn render<'a>(
        &'a self,
        queue: &wgpu::Queue,
        pass: &mut wgpu::RenderPass<'a>,
        size: (u32, u32),
    ) {
        if self.vertices.is_empty() {
            return;
        }
        queue.write_buffer(
            &self.uniform_buf,
            0,
            bytemuck::bytes_of(&HudUniform {
                screen_size: [size.0 as f32, size.1 as f32],
                _pad: [0.0; 2],
            }),
        );
        let count = self.vertices.len().min(self.max_verts);
        queue.write_buffer(
            &self.vertex_buf,
            0,
            bytemuck::cast_slice(&self.vertices[..count]),
        );
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buf.slice(..));
        pass.draw(0..count as u32, 0..1);
    }
}

/// Last-resort bitmap fallback, kept only for the case where no font face in
/// the stack could be loaded. The scalable atlas path is the normal renderer.
fn glyph_5x7(ch: char) -> Option<[u8; 7]> {
    Some(match ch {
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110,
        ],
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        ':' => [
            0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b00000,
        ],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100,
        ],
        '[' => [
            0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110,
        ],
        ']' => [
            0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110,
        ],
        '$' => [
            0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100,
        ],
        '%' => [
            0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011,
        ],
        '!' => [
            0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100,
        ],
        '?' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0b00000, 0b00100,
        ],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 0.001;

    #[test]
    fn scale_formula_uses_logical_pixels_and_clamps() {
        assert!((UiLayout::auto_scale(1920, 1080, 1.0) - 1.0).abs() < EPS);
        assert!((UiLayout::auto_scale(1280, 720, 1.0) - 2.0 / 3.0).abs() < EPS);
        assert!((UiLayout::auto_scale(2560, 1440, 1.0) - 4.0 / 3.0).abs() < EPS);
        assert!((UiLayout::auto_scale(3440, 1440, 1.0) - 4.0 / 3.0).abs() < EPS);
        assert!((UiLayout::auto_scale(3840, 2160, 1.0) - 2.0).abs() < EPS);

        // 4K at 200% is 1920x1080 logical: the compositor already scaled.
        assert!((UiLayout::auto_scale(3840, 2160, 2.0) - 1.0).abs() < EPS);
        // 4K at 150% is 2560x1440 logical.
        assert!((UiLayout::auto_scale(3840, 2160, 1.5) - 4.0 / 3.0).abs() < EPS);
        // Tiny windows clamp up so text stays legible.
        assert!((UiLayout::auto_scale(800, 600, 1.0) - UI_MIN_SCALE).abs() < EPS);
        assert!((UiLayout::auto_scale(7680, 4320, 1.0) - UI_MAX_SCALE).abs() < EPS);
    }

    #[test]
    fn ui_scale_override_replaces_the_auto_factor() {
        let layout = UiLayout::new(1920, 1080, 1.0, Some(1.25));
        assert!((layout.scale - 1.25).abs() < EPS);
        assert!((layout.unit - 1.25).abs() < EPS);
        // 4K at 200% with a 1.5 override: unit is in physical pixels, and the
        // design space is the logical window, never double-scaled.
        let layout = UiLayout::new(3840, 2160, 2.0, Some(1.5));
        assert!((layout.unit - 3.0).abs() < EPS);
        assert!((layout.design.0 - 1280.0).abs() < EPS);
        assert!((layout.design.1 - 720.0).abs() < EPS);
    }

    #[test]
    fn design_space_is_reference_sized_at_every_15x9_resolution() {
        for (w, h) in [(1280u32, 720u32), (1920, 1080), (2560, 1440), (3840, 2160)] {
            let layout = UiLayout::new(w, h, 1.0, None);
            assert!((layout.design.0 - 1920.0).abs() < 1.0);
            assert!((layout.design.1 - 1080.0).abs() < 1.0);
        }
        // Ultrawide keeps the reference height and widens the design space.
        let ultrawide = UiLayout::new(3440, 1440, 1.0, None);
        assert!((ultrawide.design.1 - 1080.0).abs() < 1.0);
        assert!(ultrawide.design.0 > 2500.0);
    }

    #[test]
    fn anchors_are_placed_on_the_safe_rectangle() {
        for (w, h, dpi) in [
            (1280u32, 720u32, 1.0f32),
            (1920, 1080, 1.0),
            (2560, 1440, 1.5),
            (3440, 1440, 1.0),
            (3840, 2160, 2.0),
        ] {
            let layout = UiLayout::new(w, h, dpi, None);
            let safe = layout.safe();
            for anchor in [
                UiAnchor::TopLeft,
                UiAnchor::TopCenter,
                UiAnchor::TopRight,
                UiAnchor::CenterLeft,
                UiAnchor::Center,
                UiAnchor::CenterRight,
                UiAnchor::BottomLeft,
                UiAnchor::BottomCenter,
                UiAnchor::BottomRight,
            ] {
                let r = layout.rect(anchor, 0.0, 0.0, 120.0, 40.0);
                assert!(
                    safe.contains_rect(&r),
                    "{anchor:?} rect {r:?} escapes safe {safe:?} at {w}x{h}@{dpi}"
                );
                assert!((r.x - r.x.round()).abs() < EPS, "x must be a whole pixel");
                assert!((r.y - r.y.round()).abs() < EPS, "y must be a whole pixel");
            }
        }
    }

    #[test]
    fn right_and_bottom_panels_stay_inside_the_safe_area() {
        let layout = UiLayout::new(1920, 1080, 1.0, None);
        let safe = layout.safe();
        let weapon = layout.rect(UiAnchor::BottomRight, -244.0, 0.0, 244.0, 100.0);
        assert!(safe.contains_rect(&weapon));
        let telemetry = layout.rect(UiAnchor::TopRight, -294.0, 0.0, 294.0, 44.0);
        assert!(safe.contains_rect(&telemetry));
        let health = layout.rect(UiAnchor::BottomLeft, 2.0, 0.0, 270.0, 54.0);
        assert!(safe.contains_rect(&health));
    }

    #[test]
    fn text_em_has_a_readable_physical_minimum() {
        let layout = UiLayout::new(1280, 720, 1.0, None);
        assert!(layout.text_em(1.0) >= MIN_EM_PX);
        assert!(layout.text_em(1.4) >= MIN_EM_PX);
        let hd = UiLayout::new(1920, 1080, 1.0, None);
        assert!((hd.text_em(1.6) - 16.0).abs() < EPS);
        let uhd = UiLayout::new(3840, 2160, 1.0, None);
        assert!((uhd.text_em(1.6) - 32.0).abs() < EPS);
    }

    #[test]
    fn rects_and_quads_snap_to_physical_pixels() {
        let layout = UiLayout::new(2560, 1440, 1.25, None);
        let r = layout.rect(UiAnchor::TopLeft, 13.7, 21.3, 133.3, 44.9);
        assert!((r.x - r.x.round()).abs() < EPS);
        assert!((r.y - r.y.round()).abs() < EPS);
        assert!((r.w - r.w.round()).abs() < EPS);
        assert!((r.h - r.h.round()).abs() < EPS);
    }
}
