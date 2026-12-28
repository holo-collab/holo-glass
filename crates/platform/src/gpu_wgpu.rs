//! The graphics calls the renderer and the page drawing need, on wgpu: Vulkan on Linux,
//! DirectX 12 or Vulkan on Windows, Metal on Mac (the desktop app). Same functions as
//! `gpu_gl.rs`. wgpu sends work to the chip in batches, so drawing is collected here in
//! order and played back once a frame by [Gl::finish] (or [Gl::capture]).

use crate::tier::GlassTier;
use holo_glass_draw::Rect;
use holo_glass_draw::batch::Instance;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering};


#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Rgba8,
    /// One byte a pixel (letter shapes).
    R8,
}

impl Format {
    fn wgpu(self) -> wgpu::TextureFormat {
        match self {
            Format::Rgba8 => wgpu::TextureFormat::Rgba8Unorm,
            Format::R8 => wgpu::TextureFormat::R8Unorm,
        }
    }

    fn bytes(self) -> u32 {
        match self {
            Format::Rgba8 => 4,
            Format::R8 => 1,
        }
    }
}

/// One page piece drawn into a rectangle: x, y, w, h, then alpha and padding.
type PageInstance = [f32; 8];

enum Op {
    /// Ultra-lean path for flat rects, square images, and glyphs: zero SDF math, zero `textureDimensions`,
    /// only 7 scalar varyings to the fragment stage.
    UiFast { bind: wgpu::BindGroup, first: u32, count: u32 },
    /// Rounded cover images (`kind == 1`, `extra.x > 0`): 8 scalar varyings, corner-only `sqrt`.
    UiRoundImg { bind: wgpu::BindGroup, first: u32, count: u32 },
    /// Rounded rects, stroked borders, and soft shadows: textureless, corner-only `sqrt`.
    UiShape { first: u32, count: u32 },
    /// Frosted glass washes (`kind == 3`): reads `frost.slots[slot].out`, no liquid-glass register overhead.
    UiFrost { slot: usize, first: u32, count: u32 },
    /// Flat / solid-backed glass (`kind == 4`, `extra.z > 0.5`, non-lens): textureless bevel + rim + press.
    UiGlassFlat { first: u32, count: u32 },
    /// Ultra-lite frosted glass (`GlassTier::Lite`): single blurred backdrop tap + specular rim + press, no HalfGrab.
    UiGlassLite { slot: usize, first: u32, count: u32 },
    /// Real liquid glass (`kind == 4`): reads `frost.slots[slot].(out, grab)`.
    Ui { slot: usize, first: u32, count: u32 },
    /// Lifted overlay droplet (`kind == 4`, `params.z > 2.5`): reads 1:1 native-res `frost.overlay`.
    UiOverlay { first: u32, count: u32 },
    /// GPU-resident retained UI buffer drawn with its own offset uniform (zero CPU copy/upload per frame).
    Retained {
        buf: wgpu::Buffer,
        ranges: std::sync::Arc<[(UiBucket, u32, u32)]>,
        offset: (f32, f32),
        screen_bind: wgpu::BindGroup,
        fast_bind: wgpu::BindGroup,
        round_img_bind: wgpu::BindGroup,
    },
    Page { bind: wgpu::BindGroup, index: u32, opaque: bool },
    /// Clears a rectangle (whole pixels) to see-through: where the HDR video goes.
    Hole(Rect),
    /// Restricts subsequent draws to `Some(rect)` in screen pixels, or full target when `None`.
    Scissor(Option<Rect>),
    /// Frosted glass: blur the regions of what is drawn so far into `frost.slots[slot]`.
    Capture(Capture),
    /// 1:1 native-res local capture for a lifted Liquid Glass overlay droplet (zero blur passes).
    CaptureOverlay { region: [f32; 4] },
}

const RING_SLOTS: usize = 3;

/// The most strips one capture blurs.
/// Captures a frame keeps: header wash, top segmented lens, bar/menu glass, and navbar overlay lens.
const CAPTURES: usize = 6;
pub const MAX_REGIONS: usize = 4;

/// One backdrop capture: the padded strips (screen pixels, at most `MAX_REGIONS`) and how far apart
/// the blur's taps are. Small and `Copy`: the pictures it draws to live in `Gl::frost`.
#[derive(Clone, Copy)]
struct Capture {
    regions: [[f32; 4]; MAX_REGIONS],
    count: usize,
    step: f32,
}

/// How a capture layer replays the scene before blurring.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureMode {
    /// Frost-only (`UiFrost`): replay directly into quarter-res `out`.
    FrostOnly,
    /// Real glass (`Ui`): replay into half-res `grab` so thin strokes anti-alias cleanly
    /// and lifted lenses/droplets stay crisp.
    HalfGrab,
}

/// Half-res sharp capture target allocated lazily only when real glass (`Op::Ui`) uses a slot.
struct HalfGrab {
    view: wgpu::TextureView,
    grab_bind: wgpu::BindGroup,
    glass_bind: wgpu::BindGroup,
}

/// One capture layer's quarter-res blurred backdrop (`out`) and optional lazily-allocated
/// half-res sharp grab (`half`), so every capture can bake up front before a single unbroken
/// `LoadOp::Clear` pass draws the entire screen.
struct FrostSlot {
    out: wgpu::TextureView,
    frost_bind: wgpu::BindGroup,
    half: Option<HalfGrab>,
}

/// Lazily allocated 1:1 native-resolution local capture target for lifted Liquid Glass droplets.
struct OverlayGrab {
    size: (u32, u32),
    view: wgpu::TextureView,
    xform_buf: wgpu::Buffer,
    replay_screen_buf: wgpu::Buffer,
    replay_screen_bind: wgpu::BindGroup,
    retained_screen_buf: wgpu::Buffer,
    retained_screen_bind: wgpu::BindGroup,
    glass_bind: wgpu::BindGroup,
}

/// The pictures frosted/real glass are made in: a shared quarter-size blur scratch target `tmp`
/// and lazily grown per-capture `slots`, plus an optional lazy 1:1 `overlay` target.
struct FrostTargets {
    /// Quarter-size blurred backdrop size; `screen` is half-size sharp grab.
    size: (u32, u32),
    screen: (u32, u32),
    tmp: wgpu::TextureView,
    tmp_bind: wgpu::BindGroup,
    slots: Vec<FrostSlot>,
    overlay: Option<OverlayGrab>,
}

fn make_frost_tex(device: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32)) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn make_half_grab(
    device: &wgpu::Device,
    page_layout: &wgpu::BindGroupLayout,
    glass_layout: &wgpu::BindGroupLayout,
    samp: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    screen: (u32, u32),
    out: &wgpu::TextureView,
    full_grab_xform_buf: &wgpu::Buffer,
) -> HalfGrab {
    let view = make_frost_tex(device, format, screen);
    let grab_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: page_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(samp) },
        ],
    });
    let glass_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: glass_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(out) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(samp) },
            wgpu::BindGroupEntry { binding: 3, resource: full_grab_xform_buf.as_entire_binding() },
        ],
    });
    HalfGrab { view, grab_bind, glass_bind }
}

#[allow(clippy::too_many_arguments)]
fn make_overlay_grab(
    device: &wgpu::Device,
    screen_layout: &wgpu::BindGroupLayout,
    glass_layout: &wgpu::BindGroupLayout,
    samp: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    dummy_out: &wgpu::TextureView,
) -> OverlayGrab {
    let view = make_frost_tex(device, format, size);
    let xform_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("overlay grab xform"),
        size: 16,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let replay_screen_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("overlay replay screen"),
        size: 48,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let replay_screen_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: screen_layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: replay_screen_buf.as_entire_binding() }],
    });
    let retained_screen_buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("overlay retained screen"),
        size: 48,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let retained_screen_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: screen_layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: retained_screen_buf.as_entire_binding() }],
    });
    let glass_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: glass_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(dummy_out) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(samp) },
            wgpu::BindGroupEntry { binding: 3, resource: xform_buf.as_entire_binding() },
        ],
    });
    OverlayGrab {
        size,
        view,
        xform_buf,
        replay_screen_buf,
        replay_screen_bind,
        retained_screen_buf,
        retained_screen_bind,
        glass_bind,
    }
}

fn make_frost_slot(
    device: &wgpu::Device,
    page_layout: &wgpu::BindGroupLayout,
    samp: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    size: (u32, u32),
) -> FrostSlot {
    let out = make_frost_tex(device, format, size);
    let frost_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: page_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&out) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(samp) },
        ],
    });
    FrostSlot { out, frost_bind, half: None }
}

#[allow(clippy::too_many_arguments)]
fn frost_targets(
    device: &wgpu::Device,
    page_layout: &wgpu::BindGroupLayout,
    glass_layout: &wgpu::BindGroupLayout,
    samp: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    size: (u32, u32),
    screen: (u32, u32),
    full_grab_xform_buf: &wgpu::Buffer,
) -> FrostTargets {
    let tmp = make_frost_tex(device, format, size);
    let tmp_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: page_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&tmp) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(samp) },
        ],
    });
    let mut first = make_frost_slot(device, page_layout, samp, format, size);
    // Slot 0 is the fallback dummy slot; give it a 1x1 HalfGrab so Op::Ui always has a bind group.
    first.half = Some(make_half_grab(device, page_layout, glass_layout, samp, format, (1, 1), &first.out, full_grab_xform_buf));
    FrostTargets { size, screen, tmp, tmp_bind, slots: vec![first], overlay: None }
}

/// A blur quad: the padded region (x, y, w, h), then the step (x, y) and the size of the
/// picture drawn to, in texels.
type BlurInstance = [f32; 8];

#[derive(Default)]
struct Frame {
    ops: Vec<Op>,
    ui: Vec<Instance>,
    pages: Vec<PageInstance>,
    /// Current glyph atlas dimensions (in texels) so the vertex shader pre-normalizes glyph UVs.
    glyph_size: (u32, u32),
    /// Optional explicit clear color for `LoadOp::Clear` (e.g. from `RetainedUi::draw_retained`).
    clear_color: Option<wgpu::Color>,
    /// True when the caller guarantees opaque geometry covers the whole target (`LoadOp::DontCare`).
    discard_color: bool,
    /// How many captures were queued this frame (a header wash and the glass over it take one
    /// each; no more are kept).
    captures: usize,
}

/// What the drawing code is handed to reach the graphics chip.
pub struct Gl {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// The colour format of what is drawn to (the window, or a test picture).
    pub format: wgpu::TextureFormat,
    screen_layout: wgpu::BindGroupLayout,
    screen_buf: wgpu::Buffer,
    screen_bind: wgpu::BindGroup,
    full_grab_xform_buf: wgpu::Buffer,
    last_screen: Cell<(u32, u32, u32, u32)>,
    ui_basic_layout: wgpu::BindGroupLayout,
    ui_glass_layout: wgpu::BindGroupLayout,
    page_layout: wgpu::BindGroupLayout,
    mip_layout: wgpu::BindGroupLayout,
    ui_fast_pipeline: wgpu::RenderPipeline,
    ui_round_img_pipeline: wgpu::RenderPipeline,
    ui_shape_pipeline: wgpu::RenderPipeline,
    ui_frost_pipeline: wgpu::RenderPipeline,
    ui_glass_flat_pipeline: wgpu::RenderPipeline,
    ui_glass_lite_pipeline: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    page_pipeline: wgpu::RenderPipeline,
    page_opaque_pipeline: wgpu::RenderPipeline,
    mip_pipeline: wgpu::RenderPipeline,
    hole_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    blur_lite_pipeline: wgpu::RenderPipeline,
    glass_tier: Cell<GlassTier>,
    frost: RefCell<FrostTargets>,
    /// Ring-buffered blur quads so writing the next frame never collides with an in-flight GPU draw.
    blur_bufs: [wgpu::Buffer; RING_SLOTS],
    smooth: wgpu::Sampler,
    bilinear_mip: wgpu::Sampler,
    max_tex: u32,
    frame: RefCell<Frame>,
    /// Reusable scratch storage for glass capture replay culling (avoids per-frame heap allocs at 120 Hz).
    scratch_ui: RefCell<Vec<Instance>>,
    scratch_replays: RefCell<Vec<Vec<Vec<Op>>>>,
    scratch_overlay_replay: RefCell<Vec<Op>>,
    ring: Cell<usize>,
    ui_bufs: [RefCell<Option<wgpu::Buffer>>; RING_SLOTS],
    page_bufs: [RefCell<Option<wgpu::Buffer>>; RING_SLOTS],
}

/// Ultra-lean fast-path UI shader for flat rects, square images, and text glyphs.
/// Zero SDF math, zero `textureDimensions`, zero `gl_FragCoord`, and only 7 scalar varyings
/// so mobile TBDR GPUs (Adreno/Mali/Apple) maintain full wave occupancy at 120 Hz.
const UI_FAST_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var icons: texture_2d<f32>;
@group(1) @binding(1) var glyphs: texture_2d<f32>;
@group(1) @binding(2) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: f32,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let _unused = extra.x;
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = rect.xy + screen.offset + c * rect.zw;
    let vp = (p - screen.vp_origin) / screen.vp_size;
    let uv = mix(uvr.xy, uvr.zw, c);
    let shape_uv = vec2<f32>(uvr.x, select(c.y, 1.0 - c.y, uvr.y < 0.0));
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.uv = select(select(shape_uv, uv, params.w > 0.5), uv * screen.inv_glyph, params.w > 1.5);
    o.color = color;
    o.kind = params.w;
    return o;
}

@fragment
fn fs(
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: f32,
) -> @location(0) vec4<f32> {
    if (kind > 1.5) {
        return color * textureSampleLevel(glyphs, samp, uv, 0.0).r;
    }
    if (kind > 0.5) {
        return textureSampleLevel(icons, samp, uv, 0.0) * color.a;
    }
    if (uv.x > 0.5) {
        let t = uv.y;
        return color * (1.0 - t * t * (3.0 - 2.0 * t));
    }
    return color;
}
"#;

/// Rounded cover images (`kind == 1`, `extra.x > 0`): only 8 scalar varyings and `sqrt` runs
/// strictly on the 4 tiny corner quadrants (~3% of pixels), keeping cover grids at 120 Hz.
const UI_ROUND_IMG_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var icons: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) p: vec2<f32>,
    @location(2) @interpolate(flat) inner: vec2<f32>,
    @location(3) @interpolate(flat) rad_alpha: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let _unused = params.x;
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let pos = rect.xy + screen.offset + c * rect.zw;
    let vp = (pos - screen.vp_origin) / screen.vp_size;
    let half_size = rect.zw * 0.5;
    let rad = min(extra.x, min(half_size.x, half_size.y));
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.uv = mix(uvr.xy, uvr.zw, c);
    o.p = c * rect.zw - half_size;
    o.inner = half_size - vec2<f32>(rad);
    o.rad_alpha = vec2<f32>(rad, color.a);
    return o;
}

@fragment
fn fs(
    @location(0) uv: vec2<f32>,
    @location(1) p: vec2<f32>,
    @location(2) @interpolate(flat) inner: vec2<f32>,
    @location(3) @interpolate(flat) rad_alpha: vec2<f32>,
) -> @location(0) vec4<f32> {
    let q = abs(p) - inner;
    var d = max(q.x, q.y) - rad_alpha.x;
    if (q.x > 0.0 && q.y > 0.0) {
        d = length(q) - rad_alpha.x;
    }
    return textureSampleLevel(icons, samp, uv, 0.0) * (rad_alpha.y * clamp(0.5 - d, 0.0, 1.0));
}
"#;

/// Rounded rects, stroked borders, and soft shadows: textureless and corner-only `sqrt`.
const UI_SHAPE_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) params: vec4<f32>,
    @location(3) @interpolate(flat) extra_zw: vec2<f32>,
    @location(4) @interpolate(flat) half_size: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let _unused = uvr.x;
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let pos = rect.xy + screen.offset + c * rect.zw;
    let vp = (pos - screen.vp_origin) / screen.vp_size;
    let half_size = rect.zw * 0.5;
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.p = c * rect.zw - half_size;
    o.color = color;
    o.params = params;
    o.extra_zw = extra.zw;
    o.half_size = half_size;
    return o;
}

fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r0: f32) -> f32 {
    let r = min(r0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}

@fragment
fn fs(
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) params: vec4<f32>,
    @location(3) @interpolate(flat) extra_zw: vec2<f32>,
    @location(4) @interpolate(flat) half_size: vec2<f32>,
) -> @location(0) vec4<f32> {
    let rad = select(params.x, select(params.x, extra_zw.x, p.y > 0.0), extra_zw.y > 0.5);
    let d = sd_round_rect(p, half_size, rad);
    let soft = params.z;
    var a = clamp(0.5 - d, 0.0, 1.0);
    if (soft > 0.0) {
        a = 1.0 - smoothstep(-soft, 0.0, d);
    }
    if (params.y > 0.0) {
        a = a * clamp(0.5 + d + params.y, 0.0, 1.0);
    }
    return color * a;
}
"#;

/// Frosted glass (`kind == 3`): single backdrop sample without reserving registers for the
/// multi-tap refractive liquid-glass shader.
const UI_FROST_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var backdrop: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) scr_uv: vec2<f32>,
    @location(2) local_y: f32,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) rad_fade: vec2<f32>,
    @location(5) @interpolate(flat) half_size: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let _unused = uvr.x;
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let pos = rect.xy + screen.offset + c * rect.zw;
    let vp = (pos - screen.vp_origin) / screen.vp_size;
    let half_size = rect.zw * 0.5;
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.p = c * rect.zw - half_size;
    o.scr_uv = pos / screen.size;
    o.local_y = c.y;
    o.color = color;
    o.rad_fade = vec2<f32>(params.x, extra.y);
    o.half_size = half_size;
    return o;
}

fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r0: f32) -> f32 {
    let r = min(r0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}

@fragment
fn fs(
    @location(0) p: vec2<f32>,
    @location(1) scr_uv: vec2<f32>,
    @location(2) local_y: f32,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) rad_fade: vec2<f32>,
    @location(5) @interpolate(flat) half_size: vec2<f32>,
) -> @location(0) vec4<f32> {
    var m = 1.0;
    if (rad_fade.x > 0.0) {
        m = clamp(0.5 - sd_round_rect(p, half_size, rad_fade.x), 0.0, 1.0);
    }
    let wash = color.a;
    let page = color.rgb / max(wash, 0.0001);
    let fade = rad_fade.y;
    let modern = fade > 0.0 && wash > 0.01;
    if (fade > 0.0) {
        if (wash > 0.01) {
            m = m * G_FADE_STRENGTH * wash * (1.0 - smoothstep(fade, 1.0, local_y));
        } else {
            m = m * clamp((1.0 - local_y) / (1.0 - fade), 0.0, 1.0);
        }
    }
    let back = textureSampleLevel(backdrop, samp, scr_uv, 0.0);
    if (modern) {
        return vec4<f32>(mix(back.rgb, page, G_FADE_PAGE_MIX), 1.0) * m;
    }
    return vec4<f32>(page * wash + back.rgb * (1.0 - wash), 1.0) * m;
}
"#;

const HOLE_WGSL: &str = r#"
@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let c = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(c.x * 2.0 - 1.0, 1.0 - c.y * 2.0, 0.0, 1.0);
}

@fragment
fn fs() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
"#;

/// The computer's drawing shader with the glass table written in.
fn ui_source() -> String {
    format!("{}{}", holo_glass_draw::glass::consts_wgsl(), UI_WGSL)
}

fn ui_frost_source() -> String {
    format!("{}{}", holo_glass_draw::glass::consts_wgsl(), UI_FROST_WGSL)
}

fn ui_glass_flat_source() -> String {
    format!("{}{}", holo_glass_draw::glass::consts_wgsl(), UI_GLASS_FLAT_WGSL)
}

fn ui_glass_lite_source() -> String {
    format!("{}{}", holo_glass_draw::glass::consts_wgsl(), UI_GLASS_LITE_WGSL)
}

/// Textureless flat / solid-backed glass (`kind == 4`, `extra.z > 0.5`, non-lens): zero texture
/// bindings, guarded rim `pow()`, and minimal register footprint for full TBDR wave occupancy.
const UI_GLASS_FLAT_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) params: vec4<f32>,
    @location(3) @interpolate(flat) extra: vec4<f32>,
    @location(4) @interpolate(flat) size: vec2<f32>,
    @location(5) @interpolate(flat) live: vec4<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let pos = rect.xy + screen.offset + c * rect.zw;
    let vp = (pos - screen.vp_origin) / screen.vp_size;
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.p = c * rect.zw - rect.zw * 0.5;
    o.color = color;
    o.params = params;
    o.extra = extra;
    o.size = rect.zw;
    o.live = uvr;
    return o;
}

fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r0: f32) -> f32 {
    let r = min(r0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}

fn sd_round_rect_grad(p: vec2<f32>, half_size: vec2<f32>, rad: f32) -> vec2<f32> {
    let q = abs(p) - half_size + rad;
    let s = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    if (q.x > 0.0 && q.y > 0.0) {
        return s * normalize(q + vec2<f32>(0.00001));
    }
    return select(vec2<f32>(0.0, s.y), vec2<f32>(s.x, 0.0), q.x > q.y);
}

@fragment
fn fs(
    @location(0) p: vec2<f32>,
    @location(1) @interpolate(flat) color: vec4<f32>,
    @location(2) @interpolate(flat) params: vec4<f32>,
    @location(3) @interpolate(flat) extra: vec4<f32>,
    @location(4) @interpolate(flat) size: vec2<f32>,
    @location(5) @interpolate(flat) live: vec4<f32>,
) -> @location(0) vec4<f32> {
    let body = 1.0 - clamp(params.y, 0.0, 1.0);
    let half_size = size * 0.5;
    let rad = min(params.x, min(half_size.x, half_size.y));
    let d = sd_round_rect(p, half_size, rad);
    let inside = 1.0 - smoothstep(-0.75, 0.75, d);
    if (inside < 0.003) { return vec4<f32>(0.0); }
    let dens = max(extra.w, 0.01);
    let thick = live.x;
    let mat = live.y;
    let press = live.z;
    let dark = live.w > 0.5;
    let rim_u = 1.0 - clamp(-d / (G_RIM_REACH * dens), 0.0, 1.0);
    var t = 1.0;
    if (!dark) {
        let bevel = clamp(G_BEVEL_FRAC * min(size.x, size.y) / dens, G_BEVEL_MIN, G_BEVEL_MAX) * thick * dens;
        t = clamp(-d / bevel, 0.0, 1.0);
    }
    var light = 0.0;
    if (rim_u > 0.0001 || (!dark && t < 1.0)) {
        let n = sd_round_rect_grad(p, half_size, rad);
        let lit = dot(n, normalize(vec2<f32>(G_LIGHT_X, G_LIGHT_Y)));
        if (rim_u > 0.0001) {
            let rim = pow(rim_u, G_RIM_POW) * G_RIM_REST;
            let theme = select(G_RIM_LIGHT_THEME, 1.0, dark);
            light = rim * (G_RIM_BASE + (G_RIM_NEAR + G_RIM_TOWARD * max(lit, 0.0) + G_RIM_AWAY * max(-lit, 0.0)) * G_K) * theme * mat;
        }
        if (!dark && t < 1.0) {
            light = light - G_DARK_EDGE * pow(1.0 - t, G_DARK_EDGE_POW) * max(-lit, 0.0) * mat;
        }
    }
    if (press > 0.0001) {
        let glow = exp(-length(p + half_size - extra.xy) / ((G_PRESS_REACH + G_PRESS_REACH_THICK * thick) * dens));
        light = light + press * (G_PRESS_BASE + G_PRESS_GLOW * glow * G_K);
    }
    // Fake zero-pass translucent specular glass (`extra.z > 1.5`): add a subtle top-to-bottom
    // curved glass sheen while leaving solid-promoted Full glass (`extra.z == 1.0`) bit-exact.
    let fake_glass = extra.z > 1.5;
    if (fake_glass) {
        let v_pos = clamp(0.5 - p.y / max(size.y, 1.0), 0.0, 1.0);
        light = light + select(0.032, 0.068, dark) * v_pos * v_pos * mat;
    }
    let a_out = color.a;
    if (a_out >= 0.999) {
        return vec4<f32>(clamp(color.rgb + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0)) * (inside * body), inside * body);
    }
    let add = max(light, 0.0);
    if (fake_glass) {
        let rgb = clamp(color.rgb * a_out + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0));
        return vec4<f32>(rgb, clamp(a_out + add, 0.0, 1.0)) * (inside * body);
    }
    return vec4<f32>(clamp(color.rgb * a_out + vec3<f32>(add), vec3<f32>(0.0), vec3<f32>(1.0)), clamp(a_out + add, 0.0, 1.0)) * (inside * body);
}
"#;

/// Ultra-lite frosted glass (`GlassTier::Lite`): reads a single 1/8-res blurred backdrop sample
/// (no HalfGrab, no 8-tap Vogel disc, no refraction) and layers the exact Liquid Glass directional
/// specular rim, light-theme return edge, and touch-press glow on top.
const UI_GLASS_LITE_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var backdrop: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) scr_uv: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) extra: vec4<f32>,
    @location(5) @interpolate(flat) size: vec2<f32>,
    @location(6) @interpolate(flat) live: vec4<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let pos = rect.xy + screen.offset + c * rect.zw;
    let vp = (pos - screen.vp_origin) / screen.vp_size;
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.p = c * rect.zw - rect.zw * 0.5;
    o.scr_uv = pos / screen.size;
    o.color = color;
    o.params = params;
    o.extra = extra;
    o.size = rect.zw;
    o.live = uvr;
    return o;
}

fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r0: f32) -> f32 {
    let r = min(r0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}

fn sd_round_rect_grad(p: vec2<f32>, half_size: vec2<f32>, rad: f32) -> vec2<f32> {
    let q = abs(p) - half_size + rad;
    let s = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    if (q.x > 0.0 && q.y > 0.0) {
        return s * normalize(q + vec2<f32>(0.00001));
    }
    return select(vec2<f32>(0.0, s.y), vec2<f32>(s.x, 0.0), q.x > q.y);
}

fn sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    return mix(vec3<f32>(l), c, s);
}

@fragment
fn fs(
    @location(0) p: vec2<f32>,
    @location(1) scr_uv: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) extra: vec4<f32>,
    @location(5) @interpolate(flat) size: vec2<f32>,
    @location(6) @interpolate(flat) live: vec4<f32>,
) -> @location(0) vec4<f32> {
    let body = select(1.0 - clamp(params.y, 0.0, 1.0), 1.0, params.z > 0.5);
    let half_size = size * 0.5;
    let dens = max(extra.w, 0.01);
    let thick = live.x;
    let mat = live.y;
    let overlay = params.z > 2.5;
    let mark = params.z > 1.5 && !overlay;
    let press = select(select(live.z, 0.0, overlay), G_MARK_PRESS * mat, mark);
    let dark = live.w > 0.5;
    let rad = min(params.x, min(half_size.x, half_size.y));
    let d = sd_round_rect(p, half_size, rad);
    let inside = select(1.0 - smoothstep(-0.75, 0.75, d), clamp(0.5 - d, 0.0, 1.0), mark);
    if (inside < 0.003) { return vec4<f32>(0.0); }
    let h_dp = size.y / dens;
    let big = clamp(h_dp / G_BIG_H, 0.0, 1.0);
    let bigx = smoothstep(G_BIG_FROM, G_BIG_FULL, h_dp) * select(1.0, 0.0, params.z > 0.5);
    let fx = max(bigx, select(max(-extra.z, 0.0), 0.0, params.z > 0.5));
    let lens = params.z > 0.5;
    let bevel = clamp(G_BEVEL_FRAC * min(size.x, size.y) / dens, G_BEVEL_MIN, G_BEVEL_MAX) * thick * dens;
    let t = clamp(-d / bevel, 0.0, 1.0);
    let rim_u = select(1.0 - clamp(-d / (G_RIM_REACH * dens), 0.0, 1.0), 1.0 - t, lens);
    if (overlay) {
        let m_amt = clamp(mat, 0.0, 1.0);
        let vis = smoothstep(0.0, 0.12, m_amt) * live.z;
        let n = sd_round_rect_grad(p, half_size, rad);
        let lit = dot(n, normalize(vec2<f32>(G_LIGHT_X, G_LIGHT_Y)));
        let outer_rim = pow(1.0 - clamp(-d / (2.4 * dens), 0.0, 1.0), 3.0);
        let spec = outer_rim * (0.14 + 0.56 * max(lit, 0.0) + 0.34 * max(-lit, 0.0));
        let rim_mul = select(0.78, 0.96, dark) * m_amt;
        let v_pos = clamp(0.5 - p.y / max(size.y, 1.0), 0.0, 1.0);
        let sheen = select(0.028, 0.050, dark) * v_pos * v_pos * m_amt;
        let fill_a = clamp(max(color.a, 0.08) * m_amt, 0.0, 0.14);
        let add = clamp(spec * rim_mul + sheen, 0.0, 1.0);
        let rgb = clamp(color.rgb * fill_a + vec3<f32>(add), vec3<f32>(0.0), vec3<f32>(1.0));
        let a_out = clamp(fill_a + add, 0.0, 1.0);
        return vec4<f32>(rgb, a_out) * (inside * vis * body);
    }
    var g = textureSampleLevel(backdrop, samp, scr_uv, 0.0).rgb;
    let page_c = g;
    g = sat(g, G_SAT);
    let tint_k = mix(min(color.a * (1.0 + G_TINT_BIG * big), G_TINT_CAP), G_BIG_TINT, max(bigx, G_LIGHT_TINT_SHARE * fx));
    if (mark) {
        let rest_c = mix(page_c, color.rgb * (1.0 - extra.x), extra.y);
        g = mix(rest_c, mix(g, color.rgb, tint_k), mat);
    } else {
        g = mix(g, color.rgb, tint_k * mat);
    }
    var light = 0.0;
    if (rim_u > 0.0001 || (!dark && t < 1.0)) {
        let n = sd_round_rect_grad(p, half_size, rad);
        let lit = dot(n, normalize(vec2<f32>(G_LIGHT_X, G_LIGHT_Y)));
        if (rim_u > 0.0001) {
            let rim = pow(rim_u, G_RIM_POW) * select(G_RIM_REST, 1.0, lens);
            let theme = select(G_RIM_LIGHT_THEME, 1.0, dark);
            light = rim * (G_RIM_BASE + (G_RIM_NEAR + G_RIM_TOWARD * max(lit, 0.0) + G_RIM_AWAY * max(-lit, 0.0)) * G_K) * theme * mat;
        }
        if (!dark && t < 1.0) {
            light = light - G_DARK_EDGE * pow(1.0 - t, G_DARK_EDGE_POW) * max(-lit, 0.0) * mat;
        }
    }
    if (press > 0.0001) {
        let touch = select(extra.xy, half_size, mark);
        let glow = exp(-length(p + half_size - touch) / ((G_PRESS_REACH + G_PRESS_REACH_THICK * thick) * dens));
        light = light + press * (G_PRESS_BASE + G_PRESS_GLOW * glow * G_K);
    }
    if (mark) {
        let lens_amount = clamp(mat, 0.0, 1.0);
        let lens_pm = vec4<f32>(clamp(g + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        let rest_pm = vec4<f32>(color.rgb * (1.0 - extra.x) * extra.y, extra.y);
        return mix(rest_pm, lens_pm, lens_amount) * (inside * live.z * body);
    }
    return vec4<f32>(clamp(g + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0)) * (inside * body), inside * body);
}
"#;

#[cfg(test)]
mod glass_source_tests {
    #[test]
    fn the_computers_shader_takes_its_glass_numbers_from_the_shared_table() {
        let src = format!("{}{}", super::ui_source(), super::ui_frost_source());
        assert!(src.contains(&holo_glass_draw::glass::consts_wgsl()));
        for (name, _) in holo_glass_draw::glass::TABLE {
            assert!(src.matches(name).count() >= 3, "{name} is declared but never used");
        }
    }

    /// Both engines read the same constants by the same names: a number cannot differ.
    #[test]
    fn the_two_engines_use_the_same_constant_names() {
        let (w, g) = (holo_glass_draw::glass::consts_wgsl(), holo_glass_draw::glass::consts_glsl());
        let names = |s: &str, sep: &str| s.lines().map(|l| l.split(sep).next().unwrap().rsplit(' ').next().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(names(&w, ":"), names(&g, " ="));
    }
}

const UI_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var backdrop: texture_2d<f32>;
@group(1) @binding(1) var grab: texture_2d<f32>;
@group(1) @binding(2) var samp: sampler;
@group(1) @binding(3) var<uniform> grab_xform: vec4<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
    @location(1) scr: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) extra: vec4<f32>,
    @location(5) @interpolate(flat) size: vec2<f32>,
    @location(6) @interpolate(flat) live: vec4<f32>,
};

// Precomputed 8-tap Vogel disc offsets (cos(an)*sqrt(fk/8), sin(an)*sqrt(fk/8)), avoiding
// runtime sin/cos/sqrt inside the fragment shader while sampling the already-blurred backdrop.
const VOGEL8 = array<vec2<f32>, 8>(
    vec2<f32>( 0.0906,  0.2330),
    vec2<f32>(-0.3885, -0.1912),
    vec2<f32>( 0.5446, -0.1257),
    vec2<f32>(-0.4272,  0.5050),
    vec2<f32>( 0.0504, -0.7483),
    vec2<f32>( 0.4408,  0.7023),
    vec2<f32>(-0.8442, -0.3160),
    vec2<f32>( 0.8920, -0.3765),
);

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let pos = rect.xy + screen.offset + c * rect.zw;
    let vp = (pos - screen.vp_origin) / screen.vp_size;
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.p = c * rect.zw - rect.zw * 0.5;
    o.scr = pos;
    o.color = color;
    o.params = params;
    o.extra = extra;
    o.size = rect.zw;
    o.live = uvr;
    return o;
}

// Signed distance to a rounded rectangle centred on 0 (negative inside), in px.
fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r0: f32) -> f32 {
    let r = min(r0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}

fn sd_round_rect_grad(p: vec2<f32>, half_size: vec2<f32>, rad: f32) -> vec2<f32> {
    let q = abs(p) - half_size + rad;
    let s = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
    if (q.x > 0.0 && q.y > 0.0) {
        return s * normalize(q + vec2<f32>(0.00001));
    }
    return select(vec2<f32>(0.0, s.y), vec2<f32>(s.x, 0.0), q.x > q.y);
}

fn sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    return mix(vec3<f32>(l), c, s);
}

// Real glass. params.x radius, color the tint (alpha its strength), uv = (thickness,
// materialise, press, dark) kept flat in `live`, extra = (touch x, touch y, -, density).
@fragment
fn fs(
    @location(0) p: vec2<f32>,
    @location(1) scr: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) extra: vec4<f32>,
    @location(5) @interpolate(flat) size: vec2<f32>,
    @location(6) @interpolate(flat) live: vec4<f32>,
) -> @location(0) vec4<f32> {
    let body = select(1.0 - clamp(params.y, 0.0, 1.0), 1.0, params.z > 0.5);
    let half_size = size * 0.5;
    let dens = max(extra.w, 0.01);
    let thick = live.x;
    let mat = live.y;
    let overlay = params.z > 2.5;
    let mark = params.z > 1.5 && !overlay;
    let press = select(select(live.z, 0.0, overlay), G_MARK_PRESS * mat, mark);
    let dark = live.w > 0.5;
    let rad = min(params.x, min(half_size.x, half_size.y));
    let d = sd_round_rect(p, half_size, rad);
    let inside = select(1.0 - smoothstep(-0.75, 0.75, d), clamp(0.5 - d, 0.0, 1.0), mark);
    if (inside < 0.003) { return vec4<f32>(0.0); }
    let h_dp = size.y / dens;
    let big = clamp(h_dp / G_BIG_H, 0.0, 1.0);
    let bigx = smoothstep(G_BIG_FROM, G_BIG_FULL, h_dp) * select(1.0, 0.0, params.z > 0.5);
    let fx = max(bigx, select(max(-extra.z, 0.0), 0.0, params.z > 0.5));
    let bevel = clamp(G_BEVEL_FRAC * min(size.x, size.y) / dens, G_BEVEL_MIN, G_BEVEL_MAX) * thick * dens;
    let t = clamp(-d / bevel, 0.0, 1.0);
    var bend = 0.0;
    if (t < 1.0) {
        let hh = sqrt(2.0 * t - t * t);
        bend = (1.0 - hh) * (1.0 - hh);
    }
    let lens = params.z > 0.5;
    let rim_u = select(1.0 - clamp(-d / (G_RIM_REACH * dens), 0.0, 1.0), 1.0 - t, lens);
    var rim = 0.0;
    if (rim_u > 0.0001) {
        rim = pow(rim_u, G_RIM_POW) * select(G_RIM_REST, 1.0, lens);
    }
    // Analytical rounded-rect normal along the bevel/rim (eliminates 4 extra SDF evaluations).
    var n = vec2<f32>(0.0, 1.0);
    if (overlay || t < 1.0 || rim > 0.0001) {
        n = sd_round_rect_grad(p, half_size, rad);
    }
    if (overlay) {
        let m_amt = clamp(mat, 0.0, 1.0);
        let ov_bevel = min(15.5 * dens, min(half_size.x, half_size.y) * 0.56);
        let ov_t = clamp(-d / ov_bevel, 0.0, 1.0);
        let ov_hh = sqrt(max(2.0 * ov_t - ov_t * ov_t, 0.0));
        let ov_edge = 1.0 - ov_hh;
        let ov_bend = ov_edge * ov_edge;
        let ov_steep = ov_bend * (0.55 + 0.45 * (1.0 - ov_t));
        let mag = p * (0.115 * m_amt * (1.0 - 0.35 * ov_bend));
        let refr = n * (ov_steep * 17.5 * thick * m_amt * dens);
        let sample_px = scr - mag - refr;
        let at = (sample_px - grab_xform.xy) * grab_xform.zw;
        let disp = (n * (ov_steep * 4.5 * thick * m_amt * dens)) * grab_xform.zw;
        var og = vec3<f32>(
            textureSampleLevel(grab, samp, at + disp * 0.85, 0.0).r,
            textureSampleLevel(grab, samp, at, 0.0).g,
            textureSampleLevel(grab, samp, at - disp * 1.15, 0.0).b
        );
        og = sat(og, 1.16);
        og = mix(og, color.rgb, color.a * m_amt);
        og = og * (1.0 - select(0.06, 0.14, dark) * ov_bend * (1.0 - ov_t) * m_amt);
        let lit = dot(n, normalize(vec2<f32>(G_LIGHT_X, G_LIGHT_Y)));
        let outer_rim = pow(1.0 - clamp(-d / (2.4 * dens), 0.0, 1.0), 3.0);
        let shoulder = pow(1.0 - ov_t, 4.2);
        let spec = outer_rim * (0.14 + 0.56 * max(lit, 0.0) + 0.34 * max(-lit, 0.0))
                 + shoulder * (0.04 + 0.11 * max(lit, 0.0) + 0.05 * max(-lit, 0.0));
        let v_pos = clamp(0.5 - p.y / max(size.y, 1.0), 0.0, 1.0);
        let dome = select(0.025, 0.045, dark) * v_pos * v_pos * (1.0 - 0.5 * ov_bend);
        let rim_mul = select(0.78, 0.96, dark) * m_amt;
        og = clamp(og + vec3<f32>(spec * rim_mul + dome * m_amt), vec3<f32>(0.0), vec3<f32>(1.0));
        let vis = smoothstep(0.0, 0.12, m_amt) * live.z;
        return vec4<f32>(og, 1.0) * (inside * vis * body);
    }
    let flat = extra.z > 0.5;
    var g = color.rgb;
    var a_out = color.a;
    if (!flat) {
        let at = (scr - n * bend * G_BEND * thick * mat * dens) / screen.size;
        var soft = textureSampleLevel(backdrop, samp, at, 0.0).rgb;
        if (fx > 0.003) {
            var wide = soft;
            let reach = G_BIG_FROST * dens;
            for (var k = 0; k < 8; k++) {
                let q = clamp(p + VOGEL8[k] * reach, -half_size, half_size) - p;
                wide += textureSampleLevel(backdrop, samp, at + q / screen.size, 0.0).rgb;
            }
            soft = mix(soft, wide * (1.0 / 9.0), fx);
        }
        let blur_share = mix((G_BLUR_MIX - G_BLUR_RIM * bend) * select(1.0, params.y, params.z > 0.5), 1.0, fx);
        if (blur_share < 0.999) {
            let sharp = textureSampleLevel(grab, samp, at, 0.0).rgb;
            g = mix(sharp, soft, blur_share);
        } else {
            g = soft;
        }
        let page_c = g;
        g = sat(g, G_SAT);
        let tint_k = mix(min(color.a * (1.0 + G_TINT_BIG * big), G_TINT_CAP), G_BIG_TINT, max(bigx, G_LIGHT_TINT_SHARE * fx)) * (1.0 - G_TINT_RIM * bend);
        if (mark) {
            let rest_c = mix(page_c, color.rgb * (1.0 - extra.x), extra.y);
            g = mix(rest_c, mix(g, color.rgb, tint_k), mat);
        } else {
            g = mix(g, color.rgb, tint_k * mat);
        }
        a_out = 1.0;
    }
    var light = 0.0;
    if (rim > 0.0001 || (!dark && t < 1.0)) {
        let lit = dot(n, normalize(vec2<f32>(G_LIGHT_X, G_LIGHT_Y)));
        let theme = select(G_RIM_LIGHT_THEME, 1.0, dark);
        light = rim * (G_RIM_BASE + (G_RIM_NEAR + G_RIM_TOWARD * max(lit, 0.0) + G_RIM_AWAY * max(-lit, 0.0)) * G_K) * theme * mat;
        if (!dark && t < 1.0) {
            light = light - G_DARK_EDGE * pow(1.0 - t, G_DARK_EDGE_POW) * max(-lit, 0.0) * mat;
        }
    }
    if (press > 0.0001) {
        let touch = select(extra.xy, half_size, mark);
        let glow = exp(-length(p + half_size - touch) / ((G_PRESS_REACH + G_PRESS_REACH_THICK * thick) * dens));
        light = light + press * (G_PRESS_BASE + G_PRESS_GLOW * glow * G_K);
    }
    if (mark) {
        let lens_amount = clamp(mat, 0.0, 1.0);
        let lens_pm = vec4<f32>(clamp(g + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        let rest_pm = vec4<f32>(color.rgb * (1.0 - extra.x) * extra.y, extra.y);
        return mix(rest_pm, lens_pm, lens_amount) * (inside * live.z * body);
    }
    if (flat) {
        let add = max(light, 0.0);
        return vec4<f32>(clamp(g * a_out + vec3<f32>(add), vec3<f32>(0.0), vec3<f32>(1.0)), clamp(a_out + add, 0.0, 1.0)) * (inside * body);
    }
    return vec4<f32>(clamp(g + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0)) * (inside * body), inside * body);
}
"#;

const PAGE_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) alpha: f32,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) params: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = rect.xy + c * rect.zw;
    let vp = (p - screen.vp_origin) / screen.vp_size;
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.uv = c;
    o.alpha = params.x;
    return o;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, v.uv);
    let a = c.a * v.alpha;
    return vec4<f32>(c.rgb * a, a);
}
"#;

const PAGE_OPAQUE_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32>, offset: vec2<f32>, vp_origin: vec2<f32>, vp_size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) params: vec4<f32>) -> VOut {
    let _unused = params.x;
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = rect.xy + c * rect.zw;
    let vp = (p - screen.vp_origin) / screen.vp_size;
    var o: VOut;
    o.pos = vec4<f32>(vp.x * 2.0 - 1.0, 1.0 - vp.y * 2.0, 0.0, 1.0);
    o.uv = c;
    return o;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, v.uv);
    return vec4<f32>(c.rgb * c.a, 1.0);
}
"#;

/// One direction of the frosted glass blur: 9-tap Gaussian clamped inside the region.
/// Bounds and tap step are precomputed per quad in VS.
const BLUR_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var src: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) lo_hi: vec4<f32>,
    @location(2) @interpolate(flat) step_uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) step: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = rect.xy + c * rect.zw;
    let texel = 1.0 / step.zw;
    let lo = rect.xy / screen.size + 0.5 * texel;
    let hi = max(lo, (rect.xy + rect.zw) / screen.size - 0.5 * texel);
    var o: VOut;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = p / screen.size;
    o.lo_hi = vec4<f32>(lo, hi);
    o.step_uv = step.xy * texel;
    return o;
}

@fragment
fn fs(
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) lo_hi: vec4<f32>,
    @location(2) @interpolate(flat) step_uv: vec2<f32>,
) -> @location(0) vec4<f32> {
    let lo = lo_hi.xy;
    let hi = lo_hi.zw;
    let o1 = step_uv;
    let o2 = step_uv * 2.0;
    let o3 = step_uv * 3.0;
    let o4 = step_uv * 4.0;
    return textureSampleLevel(src, samp, clamp(uv, lo, hi), 0.0) * 0.2042
        + (textureSampleLevel(src, samp, clamp(uv + o1, lo, hi), 0.0)
         + textureSampleLevel(src, samp, clamp(uv - o1, lo, hi), 0.0)) * 0.1802
        + (textureSampleLevel(src, samp, clamp(uv + o2, lo, hi), 0.0)
         + textureSampleLevel(src, samp, clamp(uv - o2, lo, hi), 0.0)) * 0.1238
        + (textureSampleLevel(src, samp, clamp(uv + o3, lo, hi), 0.0)
         + textureSampleLevel(src, samp, clamp(uv - o3, lo, hi), 0.0)) * 0.0663
        + (textureSampleLevel(src, samp, clamp(uv + o4, lo, hi), 0.0)
         + textureSampleLevel(src, samp, clamp(uv - o4, lo, hi), 0.0)) * 0.0276;
}
"#;

/// Ultra-lite 5-tap separable Gaussian blur used on 1/8-res targets in `GlassTier::Lite`.
const BLUR_LITE_WGSL: &str = r#"
struct Screen { size: vec2<f32>, inv_glyph: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var src: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) lo_hi: vec4<f32>,
    @location(2) @interpolate(flat) step_uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) step: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = rect.xy + c * rect.zw;
    let texel = 1.0 / step.zw;
    let lo = rect.xy / screen.size + 0.5 * texel;
    let hi = max(lo, (rect.xy + rect.zw) / screen.size - 0.5 * texel);
    var o: VOut;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.uv = p / screen.size;
    o.lo_hi = vec4<f32>(lo, hi);
    o.step_uv = step.xy * texel;
    return o;
}

@fragment
fn fs(
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) lo_hi: vec4<f32>,
    @location(2) @interpolate(flat) step_uv: vec2<f32>,
) -> @location(0) vec4<f32> {
    let lo = lo_hi.xy;
    let hi = lo_hi.zw;
    let o1 = step_uv;
    let o2 = step_uv * 2.0;
    return textureSampleLevel(src, samp, clamp(uv, lo, hi), 0.0) * 0.2941
        + (textureSampleLevel(src, samp, clamp(uv + o1, lo, hi), 0.0)
         + textureSampleLevel(src, samp, clamp(uv - o1, lo, hi), 0.0)) * 0.2353
        + (textureSampleLevel(src, samp, clamp(uv + o2, lo, hi), 0.0)
         + textureSampleLevel(src, samp, clamp(uv - o2, lo, hi), 0.0)) * 0.1176;
}
"#;

/// Each smaller copy of a page is the one before it, smoothed down to half size.
const MIP_WGSL: &str = r#"
@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct VOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: VOut;
    o.pos = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    return textureSample(src, samp, v.uv);
}
"#;

pub fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn vec4_attrs(n: u32) -> Vec<wgpu::VertexAttribute> {
    (0..n).map(|i| wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x4, offset: i as u64 * 16, shader_location: i }).collect()
}

#[allow(clippy::too_many_arguments)]
pub fn pipeline(
    device: &wgpu::Device,
    src: &str,
    layouts: &[Option<&wgpu::BindGroupLayout>],
    instance_attrs: &[wgpu::VertexAttribute],
    stride: u64,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
    strip: bool,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(src.into()) });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: layouts, immediate_size: 0 });
    let buffers = [Some(wgpu::VertexBufferLayout { array_stride: stride, step_mode: wgpu::VertexStepMode::Instance, attributes: instance_attrs })];
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: None,
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs"),
            compilation_options: Default::default(),
            buffers: if instance_attrs.is_empty() { &[] } else { &buffers },
        },
        primitive: wgpu::PrimitiveState {
            topology: if strip { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList },
            ..Default::default()
        },
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// A graphics chip to draw with: the low-power one when there are two, as this app
/// draws flat pictures and should spare battery and memory.
pub async fn adapter(instance: &wgpu::Instance, surface: Option<&wgpu::Surface<'_>>) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: surface,
            apply_limit_buckets: false,
        })
        .await
        .map_err(|e| format!("no graphics chip found: {e}"))?;
    // Request optional 16-bit normalized texture formats (R16Unorm / Rg16Unorm) when supported so
    // 10-bit P010 HDR/anime video uses single-tap hardware bilinear filtering instead of 4-tap u16 shader math.
    let required_features = adapter.features() & wgpu::Features::TEXTURE_FORMAT_16BIT_NORM;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features,
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            experimental_features: Default::default(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: Default::default(),
        })
        .await
        .map_err(|e| format!("the graphics chip wouldn't start: {e}"))?;
    Ok((adapter, device, queue))
}

impl Gl {
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Gl {
        let screen_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let ui_basic_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[texture_entry(0), texture_entry(1), sampler_entry(2)],
        });
        let ui_glass_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                texture_entry(0),
                texture_entry(1),
                sampler_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                    count: None,
                },
            ],
        });
        let page_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[texture_entry(0), sampler_entry(1)] });
        let screen_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let full_grab_xform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("full grab xform"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &screen_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: screen_buf.as_entire_binding() }],
        });
        let blend = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let ui_attrs = vec4_attrs(5);
        let ui_fast_pipeline = pipeline(
            &device, UI_FAST_WGSL, &[Some(&screen_layout), Some(&ui_basic_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let ui_round_img_pipeline = pipeline(
            &device, UI_ROUND_IMG_WGSL, &[Some(&screen_layout), Some(&page_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let ui_shape_pipeline = pipeline(
            &device, UI_SHAPE_WGSL, &[Some(&screen_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let ui_frost_src = ui_frost_source();
        let ui_frost_pipeline = pipeline(
            &device, &ui_frost_src, &[Some(&screen_layout), Some(&page_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let ui_glass_flat_src = ui_glass_flat_source();
        let ui_glass_flat_pipeline = pipeline(
            &device, &ui_glass_flat_src, &[Some(&screen_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let ui_glass_lite_src = ui_glass_lite_source();
        let ui_glass_lite_pipeline = pipeline(
            &device, &ui_glass_lite_src, &[Some(&screen_layout), Some(&page_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let ui_src = ui_source();
        let ui_pipeline = pipeline(
            &device, &ui_src, &[Some(&screen_layout), Some(&ui_glass_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let page_pipeline = pipeline(
            &device, PAGE_WGSL, &[Some(&screen_layout), Some(&page_layout)], &vec4_attrs(2),
            std::mem::size_of::<PageInstance>() as u64, format, blend, true,
        );
        let page_opaque_pipeline = pipeline(
            &device, PAGE_OPAQUE_WGSL, &[Some(&screen_layout), Some(&page_layout)], &vec4_attrs(2),
            std::mem::size_of::<PageInstance>() as u64, format, None, true,
        );
        let hole_pipeline = pipeline(&device, HOLE_WGSL, &[], &[], 0, format, None, false);
        let mip_pipeline = pipeline(&device, MIP_WGSL, &[Some(&page_layout)], &[], 0, wgpu::TextureFormat::Rgba8Unorm, None, false);
        let blur_pipeline = pipeline(
            &device, BLUR_WGSL, &[Some(&screen_layout), Some(&page_layout)], &vec4_attrs(2),
            std::mem::size_of::<BlurInstance>() as u64, format, None, true,
        );
        let blur_lite_pipeline = pipeline(
            &device, BLUR_LITE_WGSL, &[Some(&screen_layout), Some(&page_layout)], &vec4_attrs(2),
            std::mem::size_of::<BlurInstance>() as u64, format, None, true,
        );
        let clamp = wgpu::AddressMode::ClampToEdge;
        let smooth = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: clamp,
            address_mode_v: clamp,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let bilinear_mip = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: clamp,
            address_mode_v: clamp,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let frost = frost_targets(&device, &page_layout, &ui_glass_layout, &smooth, format, (1, 1), (1, 1), &full_grab_xform_buf);
        let blur_bufs = std::array::from_fn(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (2 * CAPTURES * MAX_REGIONS * std::mem::size_of::<BlurInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let max_tex = device.limits().max_texture_dimension_2d.max(2048);
        Gl {
            device,
            queue,
            format,
            screen_layout,
            screen_buf,
            screen_bind,
            full_grab_xform_buf,
            last_screen: Cell::new((0, 0, 0, 0)),
            mip_layout: page_layout.clone(),
            ui_basic_layout,
            ui_glass_layout,
            page_layout,
            ui_fast_pipeline,
            ui_round_img_pipeline,
            ui_shape_pipeline,
            ui_frost_pipeline,
            ui_glass_flat_pipeline,
            ui_glass_lite_pipeline,
            ui_pipeline,
            page_pipeline,
            page_opaque_pipeline,
            mip_pipeline,
            hole_pipeline,
            blur_pipeline,
            blur_lite_pipeline,
            glass_tier: Cell::new(GlassTier::Full),
            frost: RefCell::new(frost),
            blur_bufs,
            smooth,
            bilinear_mip,
            max_tex,
            frame: RefCell::default(),
            scratch_ui: RefCell::default(),
            scratch_replays: RefCell::default(),
            scratch_overlay_replay: RefCell::default(),
            ring: Cell::new(0),
            ui_bufs: std::array::from_fn(|_| RefCell::new(None)),
            page_bufs: std::array::from_fn(|_| RefCell::new(None)),
        }
    }

    /// A chip with no window, drawing RGBA pictures (tests, screenshots); None without one.
    pub fn headless() -> Option<Gl> {
        // One at a time: this machine's Vulkan loader and its two drivers (Mesa and NVIDIA) crash or
        // hang when several threads open an instance and a device together, as the test suite does.
        static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        // No debug names on objects: with many headless devices made at once (the test suite runs a
        // dozen threads), the Vulkan loader's vkSetDebugUtilsObjectNameEXT crashed inside
        // create_device (SIGSEGV in libvulkan.so.1, seen under gdb). Nothing here reads the names.
        desc.flags.remove(wgpu::InstanceFlags::DEBUG);
        desc.flags |= wgpu::InstanceFlags::DISCARD_HAL_LABELS;
        desc.backend_options.gl.debug_fns = wgpu::GlDebugFns::Disabled;
        let instance = wgpu::Instance::new(desc);
        let (_, device, queue) = pollster::block_on(adapter(&instance, None)).ok()?;
        Some(Gl::new(device, queue, wgpu::TextureFormat::Rgba8Unorm))
    }

    /// Linear-filtering sampler shared by page/video/HDR passes.
    pub fn smooth_sampler(&self) -> &wgpu::Sampler {
        &self.smooth
    }

    /// Active glass quality tier used by offscreen captures, blur passes, and reader mipmaps.
    pub fn set_glass_tier(&self, tier: GlassTier) {
        self.glass_tier.set(tier);
    }

    pub fn glass_tier(&self) -> GlassTier {
        self.glass_tier.get()
    }

    /// Always returns `Some(self)` on the pure wgpu backend; matches `gpu_hybrid::Gl::as_wgpu`.
    #[inline]
    pub fn as_wgpu(&self) -> Option<&Self> {
        Some(self)
    }

    /// Shrinks offscreen glass/blur scratch targets back to 1×1 to release GPU memory when backgrounded.
    pub fn clear_frost_targets(&self) {
        let mut f = self.frost.borrow_mut();
        if f.size != (1, 1) || f.screen != (1, 1) || f.slots.len() > 1 || f.overlay.is_some() {
            *f = frost_targets(&self.device, &self.page_layout, &self.ui_glass_layout, &self.smooth, self.format, (1, 1), (1, 1), &self.full_grab_xform_buf);
        }
    }

    /// Forget what was drawn last frame while keeping Vec capacities hot across 120 Hz frames.
    pub fn begin_frame(&self) {
        let mut f = self.frame.borrow_mut();
        f.ops.clear();
        f.ui.clear();
        f.pages.clear();
        f.glyph_size = (0, 0);
        f.clear_color = None;
        f.discard_color = false;
        f.captures = 0;
    }

    /// A vertex buffer holding [bytes], reused while it is big enough.
    fn vertices(&self, slot: &RefCell<Option<wgpu::Buffer>>, bytes: &[u8]) -> Option<wgpu::Buffer> {
        if bytes.is_empty() {
            return None;
        }
        let mut slot = slot.borrow_mut();
        if slot.as_ref().is_none_or(|b| b.size() < bytes.len() as u64) {
            *slot = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (bytes.len() as u64).next_power_of_two().max(4096),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let buf = slot.clone()?;
        self.queue.write_buffer(&buf, 0, bytes);
        Some(buf)
    }

    fn encode(&self, target: &wgpu::TextureView, size: (u32, u32)) -> wgpu::CommandBuffer {
        let frame = self.frame.borrow();
        let ring = self.ring.get();
        self.ring.set((ring + 1) % RING_SLOTS);
        let (gw, gh) = (frame.glyph_size.0.max(1), frame.glyph_size.1.max(1));
        let screen_key = (size.0, size.1, gw, gh);
        if self.last_screen.get() != screen_key {
            self.last_screen.set(screen_key);
            let swf = size.0.max(1) as f32;
            let shf = size.1.max(1) as f32;
            self.queue.write_buffer(
                &self.screen_buf,
                0,
                bytemuck::cast_slice(&[swf, shf, 1.0 / gw as f32, 1.0 / gh as f32, 0.0, 0.0, 0.0, 0.0, swf, shf, 0.0, 0.0]),
            );
            self.queue.write_buffer(
                &self.full_grab_xform_buf,
                0,
                bytemuck::cast_slice(&[0.0f32, 0.0, 1.0 / swf, 1.0 / shf]),
            );
        }

        // Absorb an initial opaque full-screen solid background rect into LoadOp::Clear to avoid
        // a full-screen alpha-blended fill pass on every frame.
        let mut clear_color = frame.clear_color.unwrap_or(wgpu::Color::BLACK);
        let mut skip_bg_inst: Option<u32> = None;
        if let Some(Op::UiFast { first, count, .. }) = frame.ops.first() {
            if *count > 0 {
                if let Some(inst) = frame.ui.get(*first as usize) {
                    let [x, y, w, h] = inst.rect;
                    let [r, g, b, a] = inst.color;
                    if inst.params[3] <= 0.5
                        && a >= 0.999
                        && x <= 0.0
                        && y <= 0.0
                        && x + w >= size.0 as f32
                        && y + h >= size.1 as f32
                    {
                        clear_color = wgpu::Color { r: r as f64, g: g as f64, b: b as f64, a: 1.0 };
                        skip_bg_inst = Some(*first);
                    }
                }
            }
        }

        // When frosted/real glass captures are active, pre-cull replay instances per capture region
        // and batch all blur quads into a single buffer upload per frame (reusing scratch Vecs).
        let mut all_ui = self.scratch_ui.borrow_mut();
        all_ui.clear();
        let mut capture_replays = self.scratch_replays.borrow_mut();
        for per in capture_replays.iter_mut() {
            for ops in per.iter_mut() {
                ops.clear();
            }
        }
        let mut overlay_replay = self.scratch_overlay_replay.borrow_mut();
        overlay_replay.clear();
        let mut overlay_region: Option<[f32; 4]> = None;
        let mut overlay_at: Option<usize> = None;
        for (at, op) in frame.ops.iter().enumerate() {
            if let Op::CaptureOverlay { region } = op {
                overlay_region = Some(*region);
                overlay_at = Some(at);
            }
        }
        let cull_ops = |ops_slice: &[Op], single: &[[f32; 4]], ui_in: &[Instance], all_ui_out: &mut Vec<Instance>, dst: &mut Vec<Op>| {
            dst.clear();
            for (op_i, bop) in ops_slice.iter().enumerate() {
                match bop {
                    Op::UiFast { bind, first, count } => {
                        let mut f = *first;
                        let mut cnt = *count;
                        if op_i == 0 && skip_bg_inst == Some(f) && cnt > 0 {
                            f += 1;
                            cnt -= 1;
                        }
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[f as usize..(f + cnt) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::UiFast { bind: bind.clone(), first: start_i, count: n });
                        }
                    }
                    Op::UiRoundImg { bind, first, count } => {
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[*first as usize..(*first + *count) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::UiRoundImg { bind: bind.clone(), first: start_i, count: n });
                        }
                    }
                    Op::UiShape { first, count } => {
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[*first as usize..(*first + *count) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::UiShape { first: start_i, count: n });
                        }
                    }
                    Op::UiFrost { slot: s, first, count } => {
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[*first as usize..(*first + *count) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::UiFrost { slot: *s, first: start_i, count: n });
                        }
                    }
                    Op::UiGlassFlat { first, count } => {
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[*first as usize..(*first + *count) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::UiGlassFlat { first: start_i, count: n });
                        }
                    }
                    Op::UiGlassLite { slot: s, first, count } => {
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[*first as usize..(*first + *count) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::UiGlassLite { slot: *s, first: start_i, count: n });
                        }
                    }
                    Op::Ui { slot: s, first, count } => {
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[*first as usize..(*first + *count) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::Ui { slot: *s, first: start_i, count: n });
                        }
                    }
                    Op::UiOverlay { first, count } => {
                        let start_i = all_ui_out.len() as u32;
                        for inst in &ui_in[*first as usize..(*first + *count) as usize] {
                            if inst_hits_any(inst, single) {
                                all_ui_out.push(*inst);
                            }
                        }
                        let n = all_ui_out.len() as u32 - start_i;
                        if n > 0 {
                            dst.push(Op::UiOverlay { first: start_i, count: n });
                        }
                    }
                    Op::Page { bind, index, opaque } => dst.push(Op::Page { bind: bind.clone(), index: *index, opaque: *opaque }),
                    Op::Retained { buf, ranges, offset, screen_bind, fast_bind, round_img_bind } => {
                        dst.push(Op::Retained {
                            buf: buf.clone(),
                            ranges: ranges.clone(),
                            offset: *offset,
                            screen_bind: screen_bind.clone(),
                            fast_bind: fast_bind.clone(),
                            round_img_bind: round_img_bind.clone(),
                        });
                    }
                    Op::Scissor(rect) => dst.push(Op::Scissor(*rect)),
                    Op::Hole(_) | Op::Capture(_) | Op::CaptureOverlay { .. } => {}
                }
            }
        };
        if frame.captures > 0 || overlay_at.is_some() {
            all_ui.reserve(frame.ui.len() + frame.ui.len() / 4);
            all_ui.extend_from_slice(&frame.ui);
        }
        if frame.captures > 0 {
            let mut quads = [[0.0f32; 8]; CAPTURES * 2 * MAX_REGIONS];
            let (qw, qh) = self.frost.borrow().size;
            let dims = (qw as f32, qh as f32);
            let mut slot = 0usize;
            for (at, op) in frame.ops.iter().enumerate() {
                let Op::Capture(c) = op else { continue };
                let regions = &c.regions[..c.count];
                let base_q = slot * 2 * MAX_REGIONS;
                if capture_replays.len() <= slot {
                    capture_replays.resize_with(slot + 1, Vec::new);
                }
                let per_region = &mut capture_replays[slot];
                if per_region.len() < regions.len() {
                    per_region.resize_with(regions.len(), Vec::new);
                }
                for (i, r) in regions.iter().enumerate() {
                    quads[base_q + i] = [r[0], r[1], r[2], r[3], c.step, 0.0, dims.0, dims.1];
                    quads[base_q + MAX_REGIONS + i] = [r[0], r[1], r[2], r[3], 0.0, c.step, dims.0, dims.1];
                    cull_ops(&frame.ops[..at], &regions[i..i + 1], &frame.ui, &mut all_ui, &mut per_region[i]);
                }
                slot += 1;
            }
            if slot > 0 {
                let used = slot * 2 * MAX_REGIONS;
                self.queue.write_buffer(&self.blur_bufs[ring], 0, bytemuck::cast_slice(&quads[..used]));
            }
        }
        if let (Some(at), Some(region)) = (overlay_at, overlay_region) {
            cull_ops(&frame.ops[..at], &[region], &frame.ui, &mut all_ui, &mut overlay_replay);
        }

        let ui_slice = if all_ui.is_empty() { frame.ui.as_slice() } else { all_ui.as_slice() };
        let ui = self.vertices(&self.ui_bufs[ring], bytemuck::cast_slice(ui_slice));
        let pages = self.vertices(&self.page_bufs[ring], bytemuck::cast_slice(&frame.pages));
        let mut enc = self.device.create_command_encoder(&Default::default());
        // Bake every backdrop capture into its own offscreen slot first so the main screen render
        // runs as ONE unbroken LoadOp::Clear pass (zero full-screen GMEM Load/Store roundtrips).
        let mut slot = 0;
        for op in &frame.ops {
            if let Op::Capture(c) = op {
                let target_slot_idx = slot + 1;
                let has_glass = frame.ops.iter().any(|o| matches!(o, Op::Ui { slot: s, .. } if *s == target_slot_idx));
                let mode = if has_glass { CaptureMode::HalfGrab } else { CaptureMode::FrostOnly };
                let replay_ops = capture_replays.get(slot).map(Vec::as_slice).unwrap_or(&[]);
                self.blur_regions(&mut enc, c, slot, ring, replay_ops, ui.as_ref(), pages.as_ref(), size, clear_color, mode);
                slot += 1;
            }
        }
        // Bake the 1:1 local droplet capture after frost slots (so frosted bars inside the droplet
        // replay with their baked blurred backdrops), with zero blur passes.
        if let Some(region) = overlay_region {
            if !overlay_replay.is_empty() {
                self.capture_overlay_pass(&mut enc, region, &overlay_replay, ui.as_ref(), pages.as_ref(), size, (gw, gh), clear_color);
            }
        }
        {
            let load_op = if frame.discard_color && skip_bg_inst.is_none() && frame.clear_color.is_none() {
                wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() })
            } else {
                wgpu::LoadOp::Clear(clear_color)
            };
            let mut pass = begin_pass(&mut enc, target, load_op);
            pass.set_bind_group(0, &self.screen_bind, &[]);
            self.play(&mut pass, &frame.ops, ui.as_ref(), pages.as_ref(), size, false, None, skip_bg_inst);
        }
        enc.finish()
    }

    /// Plays drawing ops into a pass. `replay` is the frosted glass drawing the screen again
    /// into its small copy: it leaves out the see-through holes.
    #[allow(clippy::too_many_arguments)]
    fn play(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        ops: &[Op],
        ui: Option<&wgpu::Buffer>,
        pages: Option<&wgpu::Buffer>,
        size: (u32, u32),
        replay: bool,
        overlay_ctx: Option<(&wgpu::BindGroup, &wgpu::BindGroup, [f32; 4])>,
        skip_bg_inst: Option<u32>,
    ) {
        let frost = self.frost.borrow();
        let mut ui_bound = false;
        let mut page_bound: Option<bool> = None;
        for (idx, op) in ops.iter().enumerate() {
            match (op, ui, pages) {
                (Op::UiFast { bind, first, count }, Some(buf), _) => {
                    let mut f = *first;
                    let mut cnt = *count;
                    if idx == 0 && skip_bg_inst == Some(f) && cnt > 0 {
                        f += 1;
                        cnt -= 1;
                    }
                    if cnt == 0 {
                        continue;
                    }
                    pass.set_pipeline(&self.ui_fast_pipeline);
                    pass.set_bind_group(1, bind, &[]);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, f..f + cnt);
                }
                (Op::UiRoundImg { bind, first, count }, Some(buf), _) => {
                    pass.set_pipeline(&self.ui_round_img_pipeline);
                    pass.set_bind_group(1, bind, &[]);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, *first..first + count);
                }
                (Op::UiShape { first, count }, Some(buf), _) => {
                    pass.set_pipeline(&self.ui_shape_pipeline);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, *first..first + count);
                }
                (Op::UiFrost { slot, first, count }, Some(buf), _) => {
                    let s = &frost.slots[(*slot).min(frost.slots.len() - 1)];
                    pass.set_pipeline(&self.ui_frost_pipeline);
                    pass.set_bind_group(1, &s.frost_bind, &[]);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, *first..first + count);
                }
                (Op::UiGlassFlat { first, count }, Some(buf), _) => {
                    pass.set_pipeline(&self.ui_glass_flat_pipeline);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, *first..first + count);
                }
                (Op::UiGlassLite { slot, first, count }, Some(buf), _) => {
                    let s = &frost.slots[(*slot).min(frost.slots.len() - 1)];
                    pass.set_pipeline(&self.ui_glass_lite_pipeline);
                    pass.set_bind_group(1, &s.frost_bind, &[]);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, *first..first + count);
                }
                (Op::Ui { slot, first, count }, Some(buf), _) => {
                    let s_idx = (*slot).min(frost.slots.len() - 1);
                    let s = &frost.slots[s_idx];
                    let bind = s.half.as_ref().or(frost.slots[0].half.as_ref()).map(|h| &h.glass_bind).expect("slot 0 half grab");
                    pass.set_pipeline(&self.ui_pipeline);
                    pass.set_bind_group(1, bind, &[]);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, *first..first + count);
                }
                (Op::UiOverlay { first, count }, Some(buf), _) => {
                    let bind = frost
                        .overlay
                        .as_ref()
                        .map(|o| &o.glass_bind)
                        .or_else(|| frost.slots[0].half.as_ref().map(|h| &h.glass_bind))
                        .expect("slot 0 half grab");
                    pass.set_pipeline(&self.ui_pipeline);
                    pass.set_bind_group(1, bind, &[]);
                    if !ui_bound {
                        pass.set_vertex_buffer(0, buf.slice(..));
                        ui_bound = true;
                        page_bound = None;
                    }
                    pass.draw(0..4, *first..*first + *count);
                }
                (Op::Retained { buf, ranges, screen_bind, fast_bind, round_img_bind, .. }, _, _) => {
                    let sb = overlay_ctx.map(|(_, ret, _)| ret).unwrap_or(screen_bind);
                    pass.set_bind_group(0, sb, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    for &(bucket, first, end) in ranges.iter() {
                        match bucket {
                            UiBucket::Fast => {
                                pass.set_pipeline(&self.ui_fast_pipeline);
                                pass.set_bind_group(1, fast_bind, &[]);
                            }
                            UiBucket::RoundImg => {
                                pass.set_pipeline(&self.ui_round_img_pipeline);
                                pass.set_bind_group(1, round_img_bind, &[]);
                            }
                            UiBucket::Shape => {
                                pass.set_pipeline(&self.ui_shape_pipeline);
                            }
                            UiBucket::GlassFlat => {
                                pass.set_pipeline(&self.ui_glass_flat_pipeline);
                            }
                            UiBucket::Frost | UiBucket::Glass | UiBucket::GlassOverlay => continue,
                        }
                        pass.draw(0..4, first..end);
                    }
                    pass.set_bind_group(0, overlay_ctx.map(|(rep, _, _)| rep).unwrap_or(&self.screen_bind), &[]);
                    ui_bound = false;
                    page_bound = None;
                }
                (Op::Page { bind, index, opaque }, _, Some(buf)) => {
                    if page_bound != Some(*opaque) {
                        pass.set_pipeline(if *opaque { &self.page_opaque_pipeline } else { &self.page_pipeline });
                        if page_bound.is_none() {
                            pass.set_vertex_buffer(0, buf.slice(..));
                        }
                        ui_bound = false;
                        page_bound = Some(*opaque);
                    }
                    pass.set_bind_group(1, bind, &[]);
                    pass.draw(0..4, *index..index + 1);
                }
                (Op::Scissor(rect), _, _) if !replay => {
                    match rect {
                        Some(r) => {
                            let x0 = r.x.max(0.0).floor() as u32;
                            let y0 = r.y.max(0.0).floor() as u32;
                            let x1 = ((r.x + r.w).ceil().max(0.0) as u32).min(size.0);
                            let y1 = ((r.y + r.h).ceil().max(0.0) as u32).min(size.1);
                            pass.set_scissor_rect(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
                        }
                        None => pass.set_scissor_rect(0, 0, size.0, size.1),
                    }
                }
                (Op::Scissor(rect), _, _) if overlay_ctx.is_some() => {
                    let [ox, oy, ow, oh] = overlay_ctx.unwrap().2;
                    let (owu, ohu) = (ow as u32, oh as u32);
                    match rect {
                        Some(r) => {
                            let x0 = (r.x - ox).max(0.0).floor() as u32;
                            let y0 = (r.y - oy).max(0.0).floor() as u32;
                            let x1 = ((r.x + r.w - ox).ceil().max(0.0) as u32).min(owu);
                            let y1 = ((r.y + r.h - oy).ceil().max(0.0) as u32).min(ohu);
                            pass.set_scissor_rect(x0, y0, x1.saturating_sub(x0), y1.saturating_sub(y0));
                        }
                        None => pass.set_scissor_rect(0, 0, owu, ohu),
                    }
                }
                (Op::Hole(r), _, _) if !replay => {
                    let x0 = r.x.max(0.0).floor() as u32;
                    let y0 = r.y.max(0.0).floor() as u32;
                    let x1 = ((r.x + r.w).ceil().max(0.0) as u32).min(size.0);
                    let y1 = ((r.y + r.h).ceil().max(0.0) as u32).min(size.1);
                    if x1 > x0 && y1 > y0 {
                        pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                        pass.set_pipeline(&self.hole_pipeline);
                        pass.draw(0..3, 0..1);
                        pass.set_scissor_rect(0, 0, size.0, size.1);
                        pass.set_bind_group(0, &self.screen_bind, &[]);
                        ui_bound = false;
                        page_bound = None;
                    }
                }
                _ => {}
            }
        }
    }

    /// Draws what was drawn so far into `frost.slots[slot + 1]` (scaled sharp `grab` for real glass,
    /// or blur-res `out` for frost-only), then blurs the regions across and down into `out`.
    #[allow(clippy::too_many_arguments)]
    fn blur_regions(&self, enc: &mut wgpu::CommandEncoder, c: &Capture, slot: usize, ring: usize, before: &[Vec<Op>], ui: Option<&wgpu::Buffer>, pages: Option<&wgpu::Buffer>, size: (u32, u32), clear_color: wgpu::Color, mode: CaptureMode) {
        if mode == CaptureMode::HalfGrab {
            let mut f = self.frost.borrow_mut();
            let screen = f.screen;
            let idx = (slot + 1).min(f.slots.len() - 1);
            let s = &mut f.slots[idx];
            if s.half.is_none() {
                s.half = Some(make_half_grab(&self.device, &self.page_layout, &self.ui_glass_layout, &self.smooth, self.format, screen, &s.out, &self.full_grab_xform_buf));
            }
        }
        let f = self.frost.borrow();
        let target_slot = &f.slots[(slot + 1).min(f.slots.len() - 1)];
        let ((gw, gh), replay_view, blur_src_bind) = match mode {
            CaptureMode::HalfGrab => {
                let h = target_slot.half.as_ref().expect("allocated above");
                (f.screen, &h.view, &h.grab_bind)
            }
            CaptureMode::FrostOnly => (f.size, &target_slot.out, &target_slot.frost_bind),
        };
        let sx = gw as f32 / size.0.max(1) as f32;
        let sy = gh as f32 / size.1.max(1) as f32;
        {
            let mut pass = begin_pass(enc, replay_view, wgpu::LoadOp::Clear(clear_color));
            pass.set_viewport(0.0, 0.0, gw as f32, gh as f32, 0.0, 1.0);
            pass.set_bind_group(0, &self.screen_bind, &[]);
            for (ri, r) in c.regions[..c.count].iter().enumerate() {
                let Some(ops) = before.get(ri) else { continue };
                if ops.is_empty() {
                    continue;
                }
                let x0 = ((r[0] * sx).floor().max(0.0) as u32).min(gw);
                let y0 = ((r[1] * sy).floor().max(0.0) as u32).min(gh);
                let x1 = (((r[0] + r[2]) * sx).ceil().max(0.0) as u32).min(gw);
                let y1 = (((r[1] + r[3]) * sy).ceil().max(0.0) as u32).min(gh);
                if x1 > x0 && y1 > y0 {
                    pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                    self.play(&mut pass, ops, ui, pages, size, true, None, None);
                }
            }
        }
        let base = (slot * 2 * MAX_REGIONS) as u32;
        let blur_buf = &self.blur_bufs[ring];
        let n = c.count as u32;
        let blur_pipe = if self.glass_tier.get() == GlassTier::Lite { &self.blur_lite_pipeline } else { &self.blur_pipeline };
        for (view, bind, from, to) in [(&f.tmp, blur_src_bind, base, base + n), (&target_slot.out, &f.tmp_bind, base + MAX_REGIONS as u32, base + MAX_REGIONS as u32 + n)] {
            let mut pass = begin_pass(enc, view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(blur_pipe);
            pass.set_bind_group(0, &self.screen_bind, &[]);
            pass.set_bind_group(1, bind, &[]);
            pass.set_vertex_buffer(0, blur_buf.slice(..));
            pass.draw(0..4, from..to);
        }
    }

    /// Replays ops overlapping the lifted droplet region directly into `frost.overlay` at 1:1
    /// native resolution (zero blur passes).
    #[allow(clippy::too_many_arguments)]
    fn capture_overlay_pass(
        &self,
        enc: &mut wgpu::CommandEncoder,
        region: [f32; 4],
        ops: &[Op],
        ui: Option<&wgpu::Buffer>,
        pages: Option<&wgpu::Buffer>,
        size: (u32, u32),
        glyph_size: (u32, u32),
        clear_color: wgpu::Color,
    ) {
        let f = self.frost.borrow();
        let Some(ov) = f.overlay.as_ref() else { return };
        let (x0, y0, ow, oh) = (region[0], region[1], region[2], region[3]);
        let swf = size.0.max(1) as f32;
        let shf = size.1.max(1) as f32;
        let inv_gw = 1.0 / glyph_size.0.max(1) as f32;
        let inv_gh = 1.0 / glyph_size.1.max(1) as f32;
        let tw = ov.size.0 as f32;
        let th = ov.size.1 as f32;
        self.queue.write_buffer(&ov.xform_buf, 0, bytemuck::cast_slice(&[x0, y0, 1.0 / tw, 1.0 / th]));
        self.queue.write_buffer(
            &ov.replay_screen_buf,
            0,
            bytemuck::cast_slice(&[swf, shf, inv_gw, inv_gh, 0.0, 0.0, x0, y0, tw, th, 0.0, 0.0]),
        );
        let (ox, oy) = ops
            .iter()
            .find_map(|o| if let Op::Retained { offset, .. } = o { Some(*offset) } else { None })
            .unwrap_or((0.0, 0.0));
        self.queue.write_buffer(
            &ov.retained_screen_buf,
            0,
            bytemuck::cast_slice(&[swf, shf, inv_gw, inv_gh, ox, oy, x0, y0, tw, th, 0.0, 0.0]),
        );
        let mut pass = begin_pass(enc, &ov.view, wgpu::LoadOp::Clear(clear_color));
        pass.set_viewport(0.0, 0.0, tw, th, 0.0, 1.0);
        pass.set_scissor_rect(0, 0, (ow as u32).min(ov.size.0), (oh as u32).min(ov.size.1));
        pass.set_bind_group(0, &ov.replay_screen_bind, &[]);
        self.play(
            &mut pass,
            ops,
            ui,
            pages,
            size,
            true,
            Some((&ov.replay_screen_bind, &ov.retained_screen_bind, region)),
            None,
        );
    }

    /// Leaves `r` see-through in this frame's picture: the HDR video shows there (see
    /// `HdrOut`). Drawn in order, so what's drawn after it covers it.
    pub fn hole(&self, r: Rect) {
        self.frame.borrow_mut().ops.push(Op::Hole(r));
    }

    /// Draws this frame's work onto [target] (the window's picture).
    pub fn finish(&self, target: &wgpu::TextureView, size: (u32, u32)) {
        let work = self.encode(target, size);
        self.queue.submit([work]);
    }

    /// Draws this frame's work into a picture of its own and reads it back: RGBA, top row
    /// first (tests and screenshots).
    pub fn capture(&self, size: (u32, u32)) -> Vec<u8> {
        match self.capture_checked(size) {
            Ok(px) => px,
            Err(why) => {
                eprintln!("capture failed: {why}");
                vec![0; (size.0 * size.1 * 4) as usize]
            }
        }
    }

    /// `capture`, but a render whose picture could not be read back says so instead of coming back
    /// as a black picture: it is tried once more, then the reason is returned.
    pub fn capture_checked(&self, size: (u32, u32)) -> Result<Vec<u8>, String> {
        self.try_capture(size).or_else(|first| self.try_capture(size).map_err(|second| format!("{first}; again: {second}")))
    }

    fn try_capture(&self, (w, h): (u32, u32)) -> Result<Vec<u8>, String> {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let draw = self.encode(&tex.create_view(&Default::default()), (w, h));
        // Rows are copied out at a multiple of 256 bytes.
        let row = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([draw, enc.finish()]);
        let mapped = std::sync::Arc::new(std::sync::Mutex::new(None));
        let tell = mapped.clone();
        buf.slice(..).map_async(wgpu::MapMode::Read, move |r| *tell.lock().unwrap() = Some(r.map_err(|e| e.to_string())));
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        match mapped.lock().unwrap().take() {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(format!("{w}x{h}: the picture could not be read back ({e})")),
            None => return Err(format!("{w}x{h}: the read-back never finished")),
        }
        let data = buf.slice(..).get_mapped_range().map(|v| v.to_vec()).map_err(|e| format!("{w}x{h}: {e}"))?;
        if data.len() < (row * h) as usize {
            return Err(format!("{w}x{h}: the read-back was short ({} of {} bytes)", data.len(), row * h));
        }
        let bgra = matches!(self.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            for px in data[y * row as usize..][..(w * 4) as usize].chunks(4) {
                out.extend_from_slice(&if bgra { [px[2], px[1], px[0], px[3]] } else { [px[0], px[1], px[2], px[3]] });
            }
        }
        Ok(out)
    }
}

fn inst_hits_any(inst: &Instance, regions: &[[f32; 4]]) -> bool {
    let [x, y, w, h] = inst.rect;
    let x1 = x + w;
    let y1 = y + h;
    regions.iter().any(|r| x < r[0] + r[2] && x1 > r[0] && y < r[1] + r[3] && y1 > r[1])
}

fn begin_pass<'a>(enc: &'a mut wgpu::CommandEncoder, view: &'a wgpu::TextureView, load: wgpu::LoadOp<wgpu::Color>) -> wgpu::RenderPass<'a> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub struct Texture {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    /// Changes when the texture is replaced, so drawing knows to point at the new one.
    id: u64,
}

/// An empty texture, smoothed when scaled, edges clamped.
pub fn texture(gl: &Gl, format: Format, (w, h): (u32, u32)) -> Texture {
    let tex = gl.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: format.wgpu(),
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&Default::default());
    Texture { tex, view, size: (w, h), id: NEXT_ID.fetch_add(1, Ordering::Relaxed) }
}

/// Copies tightly packed pixels into a rectangle of the texture.
#[allow(clippy::too_many_arguments)]
pub fn write(gl: &Gl, t: &Texture, format: Format, x: u32, y: u32, w: u32, h: u32, pixels: &[u8]) {
    if w == 0 || h == 0 {
        return;
    }
    gl.queue.write_texture(
        wgpu::TexelCopyTextureInfo { texture: &t.tex, mip_level: 0, origin: wgpu::Origin3d { x, y, z: 0 }, aspect: wgpu::TextureAspect::All },
        pixels,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * format.bytes()), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
}

/// Makes the texture `new_h` tall, keeping its top `old_h` rows.
pub fn grow(gl: &Gl, t: &mut Texture, format: Format, w: u32, old_h: u32, new_h: u32) -> Result<(), String> {
    let new = texture(gl, format, (w, new_h));
    let mut enc = gl.device.create_command_encoder(&Default::default());
    enc.copy_texture_to_texture(t.tex.as_image_copy(), new.tex.as_image_copy(), wgpu::Extent3d { width: w, height: old_h.min(new_h), depth_or_array_layers: 1 });
    gl.queue.submit([enc.finish()]);
    *t = new;
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UiBucket {
    Fast,
    RoundImg,
    Shape,
    Frost,
    GlassFlat,
    Glass,
    GlassOverlay,
}

#[inline]
fn ui_bucket(inst: &Instance) -> UiBucket {
    let kind = inst.params[3];
    if kind > 3.5 {
        if inst.extra[2] > 0.5 && inst.params[2] <= 0.5 {
            UiBucket::GlassFlat
        } else if inst.params[2] > 2.5 {
            UiBucket::GlassOverlay
        } else {
            UiBucket::Glass
        }
    } else if kind > 2.5 {
        UiBucket::Frost
    } else if kind > 1.5 {
        UiBucket::Fast
    } else if kind > 0.5 {
        if inst.extra[0] > 0.0 { UiBucket::RoundImg } else { UiBucket::Fast }
    } else if inst.params[0] > 0.0 || inst.params[1] > 0.0 || inst.params[2] > 0.0 || inst.extra[3] > 0.5 {
        UiBucket::Shape
    } else {
        UiBucket::Fast
    }
}

struct UiBound {
    icons_id: u64,
    glyphs_id: u64,
    fast: wgpu::BindGroup,
    round_img: wgpu::BindGroup,
}

/// GPU-resident cached UI instances for zero-copy scroll-offset drawing on `wgpu` backends.
pub struct RetainedUi {
    buf: Option<wgpu::Buffer>,
    cap: u64,
    ranges: std::sync::Arc<[(UiBucket, u32, u32)]>,
    scratch: Vec<Instance>,
    screen_buf: wgpu::Buffer,
    screen_bind: wgpu::BindGroup,
}

/// Every shape, icon and letter, in one instanced draw per contiguous shader-bucket run.
pub struct UiPass {
    bound: Option<UiBound>,
}

impl UiPass {
    pub fn new(_gl: &Gl) -> UiPass {
        UiPass { bound: None }
    }

    pub fn new_retained(gl: &Gl) -> RetainedUi {
        let screen_buf = gl.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("retained screen"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_bind = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &gl.screen_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: screen_buf.as_entire_binding() }],
        });
        RetainedUi {
            buf: None,
            cap: 0,
            ranges: std::sync::Arc::from([]),
            scratch: Vec::new(),
            screen_buf,
            screen_bind,
        }
    }

    pub fn destroy_retained(_gl: &Gl, _r: RetainedUi) {}

    pub fn upload_retained(&mut self, gl: &Gl, r: &mut RetainedUi, items: &[Instance]) {
        r.scratch.clear();
        r.scratch.reserve(items.len());
        for inst in items {
            if let Some((edges, n)) = crate::outline::expand_square_outline(inst) {
                r.scratch.extend_from_slice(&edges[..n]);
            } else {
                r.scratch.push(*inst);
            }
        }
        let mut ranges = Vec::new();
        let mut pos = 0usize;
        while pos < r.scratch.len() {
            let bucket = ui_bucket(&r.scratch[pos]);
            let mut end = pos + 1;
            while end < r.scratch.len() && ui_bucket(&r.scratch[end]) == bucket {
                end += 1;
            }
            ranges.push((bucket, pos as u32, end as u32));
            pos = end;
        }
        r.ranges = std::sync::Arc::from(ranges);
        let bytes: &[u8] = bytemuck::cast_slice(&r.scratch);
        if bytes.is_empty() {
            return;
        }
        let need = bytes.len() as u64;
        if r.buf.is_none() || r.cap < need {
            let cap = need.next_power_of_two().max(16 * 1024);
            r.buf = Some(gl.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("retained ui"),
                size: cap,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            r.cap = cap;
        }
        if let Some(buf) = r.buf.as_ref() {
            gl.queue.write_buffer(buf, 0, bytes);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_retained(
        &mut self,
        gl: &Gl,
        icons: &Texture,
        glyphs: &Texture,
        r: &mut RetainedUi,
        screen: (i32, i32),
        offset: (f32, f32),
        scissor: Option<Rect>,
        clear_rgba: Option<[f32; 4]>,
    ) {
        if clear_rgba.is_some() {
            gl.begin_frame();
        }
        let Some(buf) = r.buf.as_ref() else { return };
        if r.ranges.is_empty() {
            return;
        }
        let (fast_bind, round_img_bind) = match &self.bound {
            Some(b) if b.icons_id == icons.id && b.glyphs_id == glyphs.id => {
                (b.fast.clone(), b.round_img.clone())
            }
            _ => {
                let fast = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &gl.ui_basic_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&icons.view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glyphs.view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
                    ],
                });
                let round_img = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &gl.page_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&icons.view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
                    ],
                });
                self.bound = Some(UiBound {
                    icons_id: icons.id,
                    glyphs_id: glyphs.id,
                    fast: fast.clone(),
                    round_img: round_img.clone(),
                });
                (fast, round_img)
            }
        };
        let (gw, gh) = (glyphs.size.0.max(1), glyphs.size.1.max(1));
        let swf = screen.0.max(1) as f32;
        let shf = screen.1.max(1) as f32;
        gl.queue.write_buffer(
            &r.screen_buf,
            0,
            bytemuck::cast_slice(&[swf, shf, 1.0 / gw as f32, 1.0 / gh as f32, offset.0, offset.1, 0.0, 0.0, swf, shf, 0.0, 0.0]),
        );
        let mut frame = gl.frame.borrow_mut();
        if let Some([cr, cg, cb, ca]) = clear_rgba {
            frame.clear_color = Some(wgpu::Color { r: cr as f64, g: cg as f64, b: cb as f64, a: ca as f64 });
        }
        frame.glyph_size = glyphs.size;
        if let Some(sc) = scissor {
            frame.ops.push(Op::Scissor(Some(sc)));
        }
        frame.ops.push(Op::Retained {
            buf: buf.clone(),
            ranges: r.ranges.clone(),
            offset,
            screen_bind: r.screen_bind.clone(),
            fast_bind,
            round_img_bind,
        });
        if scissor.is_some() {
            frame.ops.push(Op::Scissor(None));
        }
    }

    /// `clear: true` starts the frame over first.
    pub fn draw(&mut self, gl: &Gl, icons: &Texture, glyphs: &Texture, items: &[Instance], _screen: (i32, i32), clear: bool) {
        if clear {
            gl.begin_frame();
        }
        if items.is_empty() {
            return;
        }
        let (fast_bind, round_img_bind) = match &self.bound {
            Some(b) if b.icons_id == icons.id && b.glyphs_id == glyphs.id => {
                (b.fast.clone(), b.round_img.clone())
            }
            _ => {
                let fast = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &gl.ui_basic_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&icons.view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glyphs.view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
                    ],
                });
                let round_img = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &gl.page_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&icons.view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
                    ],
                });
                self.bound = Some(UiBound {
                    icons_id: icons.id,
                    glyphs_id: glyphs.id,
                    fast: fast.clone(),
                    round_img: round_img.clone(),
                });
                (fast, round_img)
            }
        };
        let mut frame = gl.frame.borrow_mut();
        frame.glyph_size = glyphs.size;
        // Slot 0 is the 1x1 blank dummy; capture k writes into slot k + 1.
        let frost_slot = frame.captures;
        let base = frame.ui.len() as u32;
        frame.ui.reserve(items.len());
        for inst in items {
            if let Some((edges, n)) = crate::outline::expand_square_outline(inst) {
                frame.ui.extend_from_slice(&edges[..n]);
            } else {
                frame.ui.push(*inst);
            }
        }
        let total_added = frame.ui.len() - base as usize;
        let mut pos = 0usize;
        while pos < total_added {
            let bucket = ui_bucket(&frame.ui[base as usize + pos]);
            let mut end = pos + 1;
            while end < total_added && ui_bucket(&frame.ui[base as usize + end]) == bucket {
                end += 1;
            }
            let first = base + pos as u32;
            let count = (end - pos) as u32;
            match bucket {
                UiBucket::Fast => frame.ops.push(Op::UiFast { bind: fast_bind.clone(), first, count }),
                UiBucket::RoundImg => frame.ops.push(Op::UiRoundImg { bind: round_img_bind.clone(), first, count }),
                UiBucket::Shape => frame.ops.push(Op::UiShape { first, count }),
                UiBucket::Frost => frame.ops.push(Op::UiFrost { slot: frost_slot, first, count }),
                UiBucket::GlassFlat => frame.ops.push(Op::UiGlassFlat { first, count }),
                UiBucket::Glass => {
                    if gl.glass_tier.get() == GlassTier::Lite {
                        frame.ops.push(Op::UiGlassLite { slot: frost_slot, first, count });
                    } else {
                        frame.ops.push(Op::Ui { slot: frost_slot, first, count });
                    }
                }
                UiBucket::GlassOverlay => {
                    if gl.glass_tier.get() == GlassTier::Lite {
                        frame.ops.push(Op::UiGlassLite { slot: frost_slot, first, count });
                    } else {
                        frame.ops.push(Op::UiOverlay { first, count });
                    }
                }
            }
            pos = end;
        }
    }

    /// Frosted glass: keeps a quarter-size blurred copy of what is drawn so far, only in the
    /// strips `regions` (screen pixels) cover, for `Batch::frost` shapes drawn after this to
    /// show. `blur_px` is how far the blur reaches. The pictures it uses are made once and
    /// made again only when the screen size changes.
    pub fn capture_backdrop(&mut self, gl: &Gl, screen: (i32, i32), regions: &[Rect], blur_px: f32) {
        let scr = (screen.0.max(1) as u32, screen.1.max(1) as u32);
        let (sw, sh) = (scr.0 as f32, scr.1 as f32);
        let tier = gl.glass_tier.get();
        let min_dim = scr.0.min(scr.1);
        let (grab_div, blur_div) = if tier == GlassTier::Lite {
            (8u32, 8u32)
        } else if min_dim >= 1200 {
            (4u32, 8u32)
        } else if min_dim >= 900 {
            (3u32, 6u32)
        } else {
            (2u32, 4u32)
        };
        let half = (scr.0.div_ceil(grab_div), scr.1.div_ceil(grab_div));
        let size = (scr.0.div_ceil(blur_div), scr.1.div_ceil(blur_div));
        {
            let mut f = gl.frost.borrow_mut();
            if f.size != size || f.screen != half {
                *f = frost_targets(&gl.device, &gl.page_layout, &gl.ui_glass_layout, &gl.smooth, gl.format, size, half, &gl.full_grab_xform_buf);
            }
        }
        // Two passes of separable blur: step scales with `blur_div` so the physical blur radius stays constant.
        let step = if tier == GlassTier::Lite {
            (blur_px * (0.128 / blur_div as f32) * 1.45).max(0.35)
        } else {
            (blur_px * (0.128 / blur_div as f32)).max(0.25)
        };
        let pad = blur_px * 1.4;
        let mut cap = Capture { regions: [[0.0; 4]; MAX_REGIONS], count: 0, step };
        for r in regions.iter().take(MAX_REGIONS) {
            let (x0, y0) = ((r.x - pad).max(0.0), (r.y - pad).max(0.0));
            let (x1, y1) = ((r.x + r.w + pad).min(sw), (r.y + r.h + pad).min(sh));
            if x1 > x0 && y1 > y0 {
                cap.regions[cap.count] = [x0, y0, x1 - x0, y1 - y0];
                cap.count += 1;
            }
        }
        let mut frame = gl.frame.borrow_mut();
        if frame.captures < CAPTURES {
            frame.captures += 1;
            let need = frame.captures + 1;
            drop(frame);
            let mut f = gl.frost.borrow_mut();
            while f.slots.len() < need {
                let s = make_frost_slot(&gl.device, &gl.page_layout, &gl.smooth, gl.format, f.size);
                f.slots.push(s);
            }
            drop(f);
            gl.frame.borrow_mut().ops.push(Op::Capture(cap));
        }
    }

    /// 1:1 native-resolution local capture for a lifted Liquid Glass overlay droplet (zero blur
    /// passes, ~0.5 MB lazy texture on 3x phones) so icons and text stay pixel-crisp under lens
    /// magnification.
    pub fn capture_overlay(&mut self, gl: &Gl, screen: (i32, i32), region: Rect) {
        if gl.glass_tier.get() != GlassTier::Full {
            return;
        }
        let scr = (screen.0.max(1), screen.1.max(1));
        let (sw, sh) = (scr.0 as f32, scr.1 as f32);
        let pad = (region.h * 0.45).max(48.0);
        let rx0 = (region.x - pad).floor().max(0.0);
        let ry0 = (region.y - pad).floor().max(0.0);
        let rx1 = (region.x + region.w + pad).ceil().min(sw);
        let ry1 = (region.y + region.h + pad).ceil().min(sh);
        let w = (rx1 - rx0).max(1.0) as u32;
        let h = (ry1 - ry0).max(1.0) as u32;
        let tw = w.div_ceil(64).saturating_mul(64).min(scr.0 as u32).max(w.min(scr.0 as u32));
        let th = h.div_ceil(64).saturating_mul(64).min(scr.1 as u32).max(h.min(scr.1 as u32));
        let mut f = gl.frost.borrow_mut();
        if f.overlay.as_ref().is_none_or(|o| o.size.0 < tw || o.size.1 < th) {
            let dummy_out = f.slots[0].out.clone();
            f.overlay = Some(make_overlay_grab(
                &gl.device,
                &gl.screen_layout,
                &gl.ui_glass_layout,
                &gl.smooth,
                gl.format,
                (tw, th),
                &dummy_out,
            ));
        }
        let ov_size = f.overlay.as_ref().unwrap().size;
        let ow = ov_size.0.min(scr.0 as u32) as f32;
        let oh = ov_size.1.min(scr.1 as u32) as f32;
        let x0 = rx0.min((sw - ow).max(0.0)).max(0.0);
        let y0 = ry0.min((sh - oh).max(0.0)).max(0.0);
        drop(f);
        gl.frame.borrow_mut().ops.push(Op::CaptureOverlay { region: [x0, y0, ow, oh] });
    }
}

/// Sets the active glass rendering tier on this graphics device.
pub fn set_glass_tier(gl: &Gl, tier: GlassTier) {
    gl.set_glass_tier(tier);
}

/// Fills the whole screen with black: what was drawn before it this frame is gone.
pub fn clear(gl: &Gl, _screen: (i32, i32)) {
    gl.begin_frame();
}

/// Fills the whole screen with transparent black (`rgba(0,0,0,0)`) so a native hardware
/// video layer underneath (Android `SurfaceView` / iOS `AVSampleBufferDisplayLayer`) shows through.
pub fn clear_transparent(gl: &Gl, _screen: (i32, i32)) {
    gl.begin_frame();
    gl.frame.borrow_mut().clear_color = Some(wgpu::Color::TRANSPARENT);
}

/// Discards previous color-buffer contents using `LoadOp::DontCare` (`MTLLoadActionDontCare`
/// / `VK_ATTACHMENT_LOAD_OP_DONT_CARE`) when opaque geometry covers 100% of the screen.
pub fn discard_color(gl: &Gl, _screen: (i32, i32)) {
    gl.begin_frame();
    gl.frame.borrow_mut().discard_color = true;
}

/// The largest texture side the chip takes (at least 2048).
pub fn max_texture_size(gl: &Gl) -> u32 {
    gl.max_tex
}

/// One stacked piece of a manga page, with smaller copies for drawing it shrunk.
pub struct PageTile {
    bind: wgpu::BindGroup,
    /// Kept for frames, which are written again and again.
    tex: Option<wgpu::Texture>,
}

/// Uploads `rows` rows of tightly packed RGBA, `w` wide.
/// Phone/webtoon-width pages (`w <= 1440`) are displayed near 1:1 scale so they skip mipmap
/// generation completely (0 extra Vulkan render passes, 0 extra queue submits, -25% VRAM, 2x less
/// texture bandwidth via 4-tap bilinear instead of 8-tap trilinear). Oversized scans (`w > 1440`)
/// generate up to 3 mip levels with linear-mipmap-nearest (4 taps).
pub fn page_tile(gl: &Gl, w: u32, rows: u32, rgba: &[u8]) -> PageTile {
    let levels = if w <= 1440 || gl.glass_tier.get() == GlassTier::Lite {
        1
    } else {
        (32 - w.max(rows).max(1).leading_zeros()).min(3)
    };
    let usage = if levels > 1 {
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT
    } else {
        wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST
    };
    let tex = gl.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: rows, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
    });
    gl.queue.write_texture(
        tex.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(rows) },
        wgpu::Extent3d { width: w, height: rows, depth_or_array_layers: 1 },
    );
    if levels > 1 {
        let level = |n: u32| {
            tex.create_view(&wgpu::TextureViewDescriptor { base_mip_level: n, mip_level_count: Some(1), ..Default::default() })
        };
        let mut enc = gl.device.create_command_encoder(&Default::default());
        for n in 1..levels {
            let (src, dst) = (level(n - 1), level(n));
            let bind = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &gl.mip_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
                ],
            });
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dst,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::DontCare(unsafe { wgpu::LoadOpDontCare::enabled() }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&gl.mip_pipeline);
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
        gl.queue.submit([enc.finish()]);
    }
    let view = tex.create_view(&Default::default());
    let samp = if levels > 1 { &gl.bilinear_mip } else { &gl.smooth };
    let bind = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &gl.page_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(samp) },
        ],
    });
    PageTile { bind, tex: None }
}

/// A `w` x `h` picture for video frames: no smaller copies, written whole each time by
/// `write_frame`.
pub fn frame_tile(gl: &Gl, w: u32, h: u32) -> PageTile {
    let tex = gl.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("video frame"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    PageTile { bind: frame_bind(gl, &tex), tex: Some(tex) }
}

/// What drawing a whole picture with plain smoothing needs.
fn frame_bind(gl: &Gl, tex: &wgpu::Texture) -> wgpu::BindGroup {
    let view = tex.create_view(&Default::default());
    gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &gl.page_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
        ],
    })
}

/// Replaces a frame tile's picture with tightly packed RGBA of its size.
pub fn write_frame(gl: &Gl, t: &PageTile, w: u32, h: u32, rgba: &[u8]) {
    let Some(tex) = &t.tex else { return };
    gl.queue.write_texture(
        tex.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    // Send it now: frames can come faster than the window draws (or while it is hidden and
    // draws nothing), and unsent writes would pile up.
    gl.queue.submit([]);
}

impl PageTile {
    /// Wraps an externally rendered wgpu texture (e.g., an upscaled video frame) as a `PageTile`.
    pub fn from_texture(gl: &Gl, tex: wgpu::Texture) -> PageTile {
        PageTile { bind: frame_bind(gl, &tex), tex: Some(tex) }
    }

    /// Underlying wgpu texture when kept (video/upscaled frame tiles).
    pub fn texture(&self) -> Option<&wgpu::Texture> {
        self.tex.as_ref()
    }

    /// Whether this is a video frame's picture (written whole, again and again).
    pub fn is_frame(&self) -> bool {
        self.tex.is_some()
    }
}

/// Letting go of the tile frees it once the chip has finished drawing it.
pub fn delete_tile(_gl: &Gl, t: PageTile) {
    drop(t);
}

/// Draws page pieces into rectangles.
pub struct PageDraw;

impl PageDraw {
    pub fn new(_gl: &Gl) -> PageDraw {
        PageDraw
    }

    pub fn draw(&mut self, gl: &Gl, _screen: (u32, u32), tiles: &[(&PageTile, Rect)], alpha: f32) {
        let mut frame = gl.frame.borrow_mut();
        let a = alpha.clamp(0.0, 1.0);
        let opaque = a >= 0.999;
        for (tile, r) in tiles {
            let index = frame.pages.len() as u32;
            frame.pages.push([r.x, r.y, r.w, r.h, a, 0.0, 0.0, 0.0]);
            frame.ops.push(Op::Page { bind: tile.bind.clone(), index, opaque });
        }
    }
}
