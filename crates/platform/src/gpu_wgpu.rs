//! The graphics calls the renderer and the page drawing need, on wgpu: Vulkan on Linux,
//! DirectX 12 or Vulkan on Windows, Metal on Mac (the desktop app). Same functions as
//! `gpu_gl.rs`. wgpu sends work to the chip in batches, so drawing is collected here in
//! order and played back once a frame by [Gl::finish] (or [Gl::capture]).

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
    /// Non-glass UI quads (solid/rounded shapes, cover images, text glyphs): runs on the light
    /// `ui_basic_pipeline` with low register pressure and no backdrop/grab texture bindings.
    UiBasic { bind: wgpu::BindGroup, first: u32, count: u32 },
    /// Glass UI quads (`kind > 2.5`): runs on the full `ui_pipeline`.
    /// `replay_bind` is the same with a blank picture for the backdrop and the sharp copy: the
    /// capture draws the screen again into that very copy, which it may not also read.
    Ui { bind: wgpu::BindGroup, replay_bind: wgpu::BindGroup, first: u32, count: u32 },
    Page { bind: wgpu::BindGroup, index: u32 },
    /// Clears a rectangle (whole pixels) to see-through: where the HDR video goes.
    Hole(Rect),
    /// Frosted glass: blur the regions of what is drawn so far into the backdrop copy.
    Capture(Capture),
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

/// The pictures the frosted glass is made in: a half-size copy of the strips behind the glass,
/// then a half-blurred and the blurred quarter-size one. Made once, replaced only when the screen
/// size changes.
struct FrostTargets {
    /// Quarter-size picture's size; the sharp copy is full screen size.
    size: (u32, u32),
    screen: (u32, u32),
    id: u64,
    grab_tex: wgpu::Texture,
    snap_tex: wgpu::Texture,
    grab: wgpu::TextureView,
    snap: wgpu::TextureView,
    tmp: wgpu::TextureView,
    out: wgpu::TextureView,
    grab_bind: wgpu::BindGroup,
    tmp_bind: wgpu::BindGroup,
}

fn frost_targets(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, samp: &wgpu::Sampler, format: wgpu::TextureFormat, size: (u32, u32), screen: (u32, u32)) -> FrostTargets {
    let make_tex = |size: (u32, u32), extra: wgpu::TextureUsages| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | extra,
            view_formats: &[],
        })
    };
    let make = |size: (u32, u32)| make_tex(size, wgpu::TextureUsages::empty()).create_view(&Default::default());
    let bind = |view: &wgpu::TextureView| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(samp) },
            ],
        })
    };
    let grab_tex = make_tex(screen, wgpu::TextureUsages::COPY_SRC);
    let snap_tex = make_tex(screen, wgpu::TextureUsages::COPY_DST);
    let grab = grab_tex.create_view(&Default::default());
    let snap = snap_tex.create_view(&Default::default());
    let (tmp, out) = (make(size), make(size));
    let (grab_bind, tmp_bind) = (bind(&grab), bind(&tmp));
    FrostTargets { size, screen, id: NEXT_ID.fetch_add(1, Ordering::Relaxed), grab_tex, snap_tex, grab, snap, tmp, out, grab_bind, tmp_bind }
}

/// A blur quad: the padded region (x, y, w, h), then the step (x, y) and the size of the
/// picture drawn to, in texels.
type BlurInstance = [f32; 8];

#[derive(Default)]
struct Frame {
    ops: Vec<Op>,
    ui: Vec<Instance>,
    pages: Vec<PageInstance>,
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
    screen_buf: wgpu::Buffer,
    screen_bind: wgpu::BindGroup,
    last_screen: Cell<(u32, u32)>,
    ui_basic_layout: wgpu::BindGroupLayout,
    ui_layout: wgpu::BindGroupLayout,
    page_layout: wgpu::BindGroupLayout,
    mip_layout: wgpu::BindGroupLayout,
    ui_basic_pipeline: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    page_pipeline: wgpu::RenderPipeline,
    mip_pipeline: wgpu::RenderPipeline,
    hole_pipeline: wgpu::RenderPipeline,
    blur_pipeline: wgpu::RenderPipeline,
    frost: RefCell<FrostTargets>,
    /// Ring-buffered blur quads so writing the next frame never collides with an in-flight GPU draw.
    blur_bufs: [wgpu::Buffer; RING_SLOTS],
    smooth: wgpu::Sampler,
    trilinear: wgpu::Sampler,
    max_tex: u32,
    frame: RefCell<Frame>,
    ring: Cell<usize>,
    ui_bufs: [RefCell<Option<wgpu::Buffer>>; RING_SLOTS],
    page_bufs: [RefCell<Option<wgpu::Buffer>>; RING_SLOTS],
}

/// Fast-path UI shader for non-glass quads (`kind <= 2.5`: shapes, images, glyphs).
/// Kept separate from `UI_WGSL` so mobile/TBDR GPUs (Adreno, Mali, Apple) don't reserve
/// registers for the 16-tap glass shader on 95%+ of screen pixels.
const UI_BASIC_WGSL: &str = r#"
struct Screen { size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var icons: texture_2d<f32>;
@group(1) @binding(1) var glyphs: texture_2d<f32>;
@group(1) @binding(2) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) extra: vec4<f32>,
    @location(5) @interpolate(flat) size: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) color: vec4<f32>,
      @location(2) uvr: vec4<f32>, @location(3) params: vec4<f32>, @location(4) extra: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = rect.xy + c * rect.zw;
    var o: VOut;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.local = c * rect.zw;
    o.uv = mix(uvr.xy, uvr.zw, c);
    o.color = color;
    o.params = params;
    o.extra = extra;
    o.size = rect.zw;
    return o;
}

fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r0: f32) -> f32 {
    let r = min(r0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

fn sd_round_rect_tb(p: vec2<f32>, half_size: vec2<f32>, top: f32, bottom: f32) -> f32 {
    let r = min(select(top, bottom, p.y > 0.0), min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let kind = v.params.w;
    if (kind > 1.5) {
        return v.color * textureSampleLevel(glyphs, samp, v.uv / vec2<f32>(textureDimensions(glyphs)), 0.0).r;
    }
    if (kind > 0.5) {
        var c = textureSampleLevel(icons, samp, v.uv, 0.0) * v.color.a;
        if (v.extra.x > 0.0) {
            let half_size = v.size * 0.5;
            let p = v.local - half_size;
            c = c * clamp(0.5 - sd_round_rect(p, half_size, v.extra.x), 0.0, 1.0);
        }
        return c;
    }
    if (v.params.x <= 0.0 && v.params.y <= 0.0 && v.params.z <= 0.0 && v.extra.w <= 0.5) {
        return v.color;
    }
    let half_size = v.size * 0.5;
    let p = v.local - half_size;
    var d = sd_round_rect(p, half_size, v.params.x);
    if (v.extra.w > 0.5) {
        d = sd_round_rect_tb(p, half_size, v.params.x, v.extra.z);
    }
    let soft = v.params.z;
    var a = clamp(0.5 - d, 0.0, 1.0);
    if (soft > 0.0) {
        a = 1.0 - smoothstep(-soft, 0.0, d);
    }
    if (v.params.y > 0.0) {
        a = a * clamp(0.5 + d + v.params.y, 0.0, 1.0);
    }
    return v.color * a;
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

#[cfg(test)]
mod glass_source_tests {
    #[test]
    fn the_computers_shader_takes_its_glass_numbers_from_the_shared_table() {
        let src = super::ui_source();
        assert!(src.contains(&holo_glass_draw::glass::consts_wgsl()));
        for (name, _) in holo_glass_draw::glass::TABLE {
            assert!(src.matches(name).count() >= 2, "{name} is declared but never used");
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
struct Screen { size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var icons: texture_2d<f32>;
@group(1) @binding(1) var glyphs: texture_2d<f32>;
@group(1) @binding(2) var samp: sampler;
@group(1) @binding(3) var backdrop: texture_2d<f32>;
@group(1) @binding(4) var grab: texture_2d<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) params: vec4<f32>,
    @location(4) @interpolate(flat) extra: vec4<f32>,
    @location(5) @interpolate(flat) size: vec2<f32>,
    @location(6) @interpolate(flat) live: vec4<f32>,
    @location(7) scr: vec2<f32>,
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
    let p = rect.xy + c * rect.zw;
    var o: VOut;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.local = c * rect.zw;
    o.uv = mix(uvr.xy, uvr.zw, c);
    o.color = color;
    o.params = params;
    o.extra = extra;
    o.size = rect.zw;
    o.live = uvr;
    o.scr = p;
    return o;
}

// Signed distance to a rounded rectangle centred on 0 (negative inside), in px.
fn sd_round_rect(p: vec2<f32>, half_size: vec2<f32>, r0: f32) -> f32 {
    let r = min(r0, min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// The same with its own radius on the top corners and on the bottom ones (y runs down).
fn sd_round_rect_tb(p: vec2<f32>, half_size: vec2<f32>, top: f32, bottom: f32) -> f32 {
    let r = min(select(top, bottom, p.y > 0.0), min(half_size.x, half_size.y));
    let q = abs(p) - half_size + r;
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}


fn sat(c: vec3<f32>, s: f32) -> vec3<f32> {
    let l = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    return mix(vec3<f32>(l), c, s);
}

// Real glass. params.x radius, color the tint (alpha its strength), uv = (thickness,
// materialise, press, dark) kept flat in `live`, extra = (touch x, touch y, -, density). Its numbers are the table
// in holo_glass_draw::glass; the mockup's shader is the reference.
fn glass(v: VOut, p: vec2<f32>, half_size: vec2<f32>) -> vec4<f32> {
    let dens = max(v.extra.w, 0.01);
    let thick = v.live.x;
    let mat = v.live.y;
    // A tab mark (params.z of 2) is ONE shape from the flat capsule to the lens: its live
    // materialise is how much lens it is (0 the capsule, 1 the lens), its press slot carries how
    // strongly it is drawn at all, and the capsule's own look is in extra.xy (see below).
    let overlay = v.params.z > 2.5;
    let mark = v.params.z > 1.5 && !overlay;
    let press = select(select(v.live.z, 0.0, overlay), G_MARK_PRESS * mat, mark);
    let dark = v.live.w > 0.5;
    let rad = min(v.params.x, min(half_size.x, half_size.y));
    let d = sd_round_rect(p, half_size, rad);
    // The capsule's edge is a plain shape's (one pixel), the glass's a little wider.
    let inside = select(1.0 - smoothstep(-0.75, 0.75, d), clamp(0.5 - d, 0.0, 1.0), mark);
    if (inside < 0.003) { return vec4<f32>(0.0); }
    let n = normalize(vec2<f32>(
        sd_round_rect(p + vec2<f32>(1.0, 0.0), half_size, rad) - sd_round_rect(p - vec2<f32>(1.0, 0.0), half_size, rad),
        sd_round_rect(p + vec2<f32>(0.0, 1.0), half_size, rad) - sd_round_rect(p - vec2<f32>(0.0, 1.0), half_size, rad)) + vec2<f32>(0.00001));
    let h_dp = v.size.y / dens;
    let big = clamp(h_dp / G_BIG_H, 0.0, 1.0);
    // Large glass (not a lens) is near-opaque: see G_BIG_FROM in the shared table.
    let bigx = smoothstep(G_BIG_FROM, G_BIG_FULL, h_dp) * select(1.0, 0.0, v.params.z > 0.5);
    // Light bars (the tab bar) ask for the wide frost too, as a negative extra.z (see `Batch::glass_frosted`).
    let fx = max(bigx, select(max(-v.extra.z, 0.0), 0.0, v.params.z > 0.5));
    let bevel = clamp(G_BEVEL_FRAC * min(v.size.x, v.size.y) / dens, G_BEVEL_MIN, G_BEVEL_MAX) * thick * dens;
    let t = clamp(-d / bevel, 0.0, 1.0);
    let hh = sqrt(2.0 * t - t * t);
    let bend = (1.0 - hh) * (1.0 - hh);
    if (overlay) {
        let m_amt = clamp(mat, 0.0, 1.0);
        let ov_bevel = min(10.5 * dens, min(half_size.x, half_size.y) * 0.45);
        let ov_t = clamp(-d / ov_bevel, 0.0, 1.0);
        let ov_hh = sqrt(2.0 * ov_t - ov_t * ov_t);
        let ov_bend = (1.0 - ov_hh) * (1.0 - ov_hh);
        let mag = p * (0.072 * m_amt * (1.0 - 0.25 * ov_bend));
        let refr = n * (ov_bend * 10.5 * thick * m_amt * dens);
        let at = (v.scr - mag - refr) / screen.size;
        let disp = n * (ov_bend * 2.8 * thick * m_amt * dens) / screen.size;
        let sharp = vec3<f32>(
            textureSampleLevel(grab, samp, at + disp, 0.0).r,
            textureSampleLevel(grab, samp, at, 0.0).g,
            textureSampleLevel(grab, samp, at - disp, 0.0).b
        );
        let soft = textureSampleLevel(backdrop, samp, at, 0.0).rgb;
        var og = mix(sharp, soft, 0.02 + 0.04 * ov_bend);
        og = sat(og, 1.12);
        og = mix(og, v.color.rgb, v.color.a * m_amt);
        let lit = dot(n, normalize(vec2<f32>(G_LIGHT_X, G_LIGHT_Y)));
        let outer_rim = pow(1.0 - clamp(-d / (3.2 * dens), 0.0, 1.0), 2.4);
        let shoulder = pow(1.0 - ov_t, 3.5);
        let spec = outer_rim * (0.08 + 0.34 * max(lit, 0.0) + 0.14 * max(-lit, 0.0))
                 + shoulder * (0.04 + 0.08 * max(lit, 0.0));
        let rim_mul = select(0.72, 0.88, dark) * m_amt;
        og = clamp(og + vec3<f32>(spec * rim_mul), vec3<f32>(0.0), vec3<f32>(1.0));
        let vis = smoothstep(0.0, 0.12, m_amt) * v.live.z;
        return vec4<f32>(og, 1.0) * (inside * vis);
    }
    let flat = v.extra.z > 0.5;
    var g = v.color.rgb;
    var a_out = v.color.a;
    if (!flat) {
        let at = (v.scr - n * bend * G_BEND * thick * mat * dens) / screen.size;
        let sharp = textureSampleLevel(grab, samp, at, 0.0).rgb;
        var soft = textureSampleLevel(backdrop, samp, at, 0.0).rgb;
        if (fx > 0.003) {
            // Large glass: the blurred page averaged again over a precomputed wide disc.
            var wide = soft;
            let reach = G_BIG_FROST * dens;
            for (var k = 0; k < 8; k++) {
                let q = clamp(p + VOGEL8[k] * reach, -half_size, half_size) - p;
                wide += textureSampleLevel(backdrop, samp, at + q / screen.size, 0.0).rgb;
            }
            soft = mix(soft, wide / 9.0, fx);
        }
        // A lens (v.params.z) keeps what is under it readable: its own, smaller share of blur (v.params.y).
        g = mix(sharp, soft, mix((G_BLUR_MIX - G_BLUR_RIM * bend) * select(1.0, v.params.y, v.params.z > 0.5), 1.0, fx));
        let page_c = g;
        g = sat(g, G_SAT);
        let tint_k = mix(min(v.color.a * (1.0 + G_TINT_BIG * big), G_TINT_CAP), G_BIG_TINT, max(bigx, G_LIGHT_TINT_SHARE * fx)) * (1.0 - G_TINT_RIM * bend);
        if (mark) {
            // A tab mark is its resting capsule (the page under it, tinted by the capsule's own
            // colour at its own strength) where it is not a lens, and the lens as it becomes one:
            // the tint, the bend and the light edge all come in with its lens amount.
            let rest_c = mix(page_c, v.color.rgb * (1.0 - v.extra.x), v.extra.y);
            g = mix(rest_c, mix(g, v.color.rgb, tint_k), mat);
        } else {
            g = mix(g, v.color.rgb, tint_k * mat);
        }
        a_out = 1.0;
    }
    // Glass at rest is flat inside, as in Apple's kit: its edge light reaches only G_RIM_REACH
    // in and is faint. A lens (lifted under a finger) keeps the wide light of its bevel.
    let lens = v.params.z > 0.5;
    let rest = pow(1.0 - clamp(-d / (G_RIM_REACH * dens), 0.0, 1.0), G_RIM_POW) * G_RIM_REST;
    let rim = select(rest, pow(1.0 - t, G_RIM_POW), lens);
    let lit = dot(n, normalize(vec2<f32>(G_LIGHT_X, G_LIGHT_Y)));
    let theme = select(G_RIM_LIGHT_THEME, 1.0, dark);
    var light = rim * (G_RIM_BASE + (G_RIM_NEAR + G_RIM_TOWARD * max(lit, 0.0) + G_RIM_AWAY * max(-lit, 0.0)) * G_K) * theme * mat;
    if (!dark) {
        light = light - G_DARK_EDGE * pow(1.0 - t, G_DARK_EDGE_POW) * max(-lit, 0.0) * mat;
    }
    let touch = select(v.extra.xy, half_size, mark);
    let glow = exp(-length(p + half_size - touch) / ((G_PRESS_REACH + G_PRESS_REACH_THICK * thick) * dens));
    light = light + press * (G_PRESS_BASE + G_PRESS_GLOW * glow * G_K);
    if (mark) {
        // The capsule at rest: the tint, darkened by extra.x toward black, at extra.y of its
        // strength. The lens: what is above. One continuous change between them, drawn at live.z.
        let lens_amount = clamp(mat, 0.0, 1.0);
        let lens_pm = vec4<f32>(clamp(g + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0)), 1.0);
        let rest_pm = vec4<f32>(v.color.rgb * (1.0 - v.extra.x) * v.extra.y, v.extra.y);
        return mix(rest_pm, lens_pm, lens_amount) * (inside * v.live.z);
    }
    if (flat) {
        // Premultiplied: the colour at its strength, the light added on top of it.
        let add = max(light, 0.0);
        return vec4<f32>(clamp(g * a_out + vec3<f32>(add), vec3<f32>(0.0), vec3<f32>(1.0)), clamp(a_out + add, 0.0, 1.0)) * inside;
    }
    return vec4<f32>(clamp(g + vec3<f32>(light), vec3<f32>(0.0), vec3<f32>(1.0)) * inside, inside);
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    let half_size = v.size * 0.5;
    let p = v.local - half_size;
    let kind = v.params.w;
    if (kind > 3.5) {                                   // real glass
        // A pane that is still forming holds back `params.y` of its body; a lens (params.z) never does.
        let body = select(1.0 - clamp(v.params.y, 0.0, 1.0), 1.0, v.params.z > 0.5);
        return glass(v, p, half_size) * body;
    }
    if (kind > 2.5) {                                   // frosted glass
        var m = clamp(0.5 - sd_round_rect(p, half_size, v.params.x), 0.0, 1.0);
        let wash = v.color.a;
        let page = v.color.rgb / max(v.color.a, 0.0001);
        let modern = v.extra.y > 0.0 && v.color.a > 0.01;
        // A fading frost (extra.y is where it starts to fade). Modern's header fade is the
        // mockup's: full strength to there, easing to nothing at the bottom edge, and at full
        // strength G_FADE_STRENGTH of the page becomes the blurred page mixed toward the page
        // colour, so covers stay visible but soft.
        if (v.extra.y > 0.0) {
            let t = v.local.y / v.size.y;
            if (v.color.a > 0.01) {
                m = m * G_FADE_STRENGTH * v.color.a * (1.0 - smoothstep(v.extra.y, 1.0, t));
            } else {
                m = m * clamp((1.0 - t) / (1.0 - v.extra.y), 0.0, 1.0);
            }
        }
        let back = textureSampleLevel(backdrop, samp, v.scr / screen.size, 0.0);
        if (modern) {
            return vec4<f32>(mix(back.rgb, page, G_FADE_PAGE_MIX), 1.0) * m;
        }
        return vec4<f32>(page * wash + back.rgb * (1.0 - wash), 1.0) * m;
    }
    if (kind > 1.5) {                                   // glyph
        return v.color * textureSampleLevel(glyphs, samp, v.uv / vec2<f32>(textureDimensions(glyphs)), 0.0).r;
    }
    if (kind > 0.5) {                                   // image
        var c = textureSampleLevel(icons, samp, v.uv, 0.0) * v.color.a;
        if (v.extra.x > 0.0) {
            c = c * clamp(0.5 - sd_round_rect(p, half_size, v.extra.x), 0.0, 1.0);
        }
        return c;
    }
    var d = sd_round_rect(p, half_size, v.params.x);    // shape
    if (v.extra.w > 0.5) {                              // own radii: top in params.x, bottom in extra.z
        d = sd_round_rect_tb(p, half_size, v.params.x, v.extra.z);
    }
    let soft = v.params.z;
    var a = clamp(0.5 - d, 0.0, 1.0);
    if (soft > 0.0) {
        a = 1.0 - smoothstep(-soft, 0.0, d);
    }
    if (v.params.y > 0.0) {
        a = a * clamp(0.5 + d + v.params.y, 0.0, 1.0);
    }
    return v.color * a;
}
"#;

const PAGE_WGSL: &str = r#"
struct Screen { size: vec2<f32>, pad: vec2<f32> };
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
    var o: VOut;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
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

/// One direction of the frosted glass blur: nine smooth taps, only inside the region, never
/// reaching past its edge.
const BLUR_WGSL: &str = r#"
struct Screen { size: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> screen: Screen;
@group(1) @binding(0) var src: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) @interpolate(flat) rect: vec4<f32>,
    @location(1) @interpolate(flat) step: vec2<f32>,
    @location(2) @interpolate(flat) dims: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, @location(0) rect: vec4<f32>, @location(1) step: vec4<f32>) -> VOut {
    let c = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    let p = rect.xy + c * rect.zw;
    var o: VOut;
    o.pos = vec4<f32>(p.x / screen.size.x * 2.0 - 1.0, 1.0 - p.y / screen.size.y * 2.0, 0.0, 1.0);
    o.rect = rect;
    o.step = step.xy;
    o.dims = step.zw;
    return o;
}

@fragment
fn fs(v: VOut) -> @location(0) vec4<f32> {
    // Texels of the picture drawn to; the one read from may be twice as fine, and then each
    // tap averages the four of its own that it covers.
    let texel = 1.0 / v.dims;
    let lo = v.rect.xy / screen.size + 0.5 * texel;
    let hi = max(lo, (v.rect.xy + v.rect.zw) / screen.size - 0.5 * texel);
    let uv = v.pos.xy * texel;
    var w = array<f32, 5>(0.2042, 0.1802, 0.1238, 0.0663, 0.0276);
    var sum = textureSampleLevel(src, samp, clamp(uv, lo, hi), 0.0) * w[0];
    for (var k = 1; k < 5; k = k + 1) {
        let off = v.step * texel * f32(k);
        sum = sum + (textureSampleLevel(src, samp, clamp(uv + off, lo, hi), 0.0)
                   + textureSampleLevel(src, samp, clamp(uv - off, lo, hi), 0.0)) * w[k];
    }
    return sum;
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
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: wgpu::Features::empty(),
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
        let ui_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[texture_entry(0), texture_entry(1), sampler_entry(2), texture_entry(3), texture_entry(4)],
        });
        let page_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[texture_entry(0), sampler_entry(1)] });
        let screen_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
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
        let ui_basic_pipeline = pipeline(
            &device, UI_BASIC_WGSL, &[Some(&screen_layout), Some(&ui_basic_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let ui_src = ui_source();
        let ui_pipeline = pipeline(
            &device, &ui_src, &[Some(&screen_layout), Some(&ui_layout)], &ui_attrs,
            std::mem::size_of::<Instance>() as u64, format, blend, true,
        );
        let page_pipeline = pipeline(
            &device, PAGE_WGSL, &[Some(&screen_layout), Some(&page_layout)], &vec4_attrs(2),
            std::mem::size_of::<PageInstance>() as u64, format, blend, true,
        );
        let hole_pipeline = pipeline(&device, HOLE_WGSL, &[], &[], 0, format, None, false);
        let mip_pipeline = pipeline(&device, MIP_WGSL, &[Some(&page_layout)], &[], 0, wgpu::TextureFormat::Rgba8Unorm, None, false);
        let blur_pipeline = pipeline(
            &device, BLUR_WGSL, &[Some(&screen_layout), Some(&page_layout)], &vec4_attrs(2),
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
        let trilinear = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: clamp,
            address_mode_v: clamp,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let frost = frost_targets(&device, &page_layout, &smooth, format, (1, 1), (1, 1));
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
            screen_buf,
            screen_bind,
            last_screen: Cell::new((0, 0)),
            mip_layout: page_layout.clone(),
            ui_basic_layout,
            ui_layout,
            page_layout,
            ui_basic_pipeline,
            ui_pipeline,
            page_pipeline,
            mip_pipeline,
            hole_pipeline,
            blur_pipeline,
            frost: RefCell::new(frost),
            blur_bufs,
            smooth,
            trilinear,
            max_tex,
            frame: RefCell::default(),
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
        let instance = wgpu::Instance::new(desc);
        let (_, device, queue) = pollster::block_on(adapter(&instance, None)).ok()?;
        Some(Gl::new(device, queue, wgpu::TextureFormat::Rgba8Unorm))
    }

    /// Linear-filtering sampler shared by page/video/HDR passes.
    pub fn smooth_sampler(&self) -> &wgpu::Sampler {
        &self.smooth
    }

    /// Forget what was drawn last frame.
    pub fn begin_frame(&self) {
        *self.frame.borrow_mut() = Frame::default();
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
        if self.last_screen.get() != size {
            self.last_screen.set(size);
            self.queue.write_buffer(&self.screen_buf, 0, bytemuck::cast_slice(&[size.0 as f32, size.1 as f32, 0.0, 0.0]));
        }

        // When frosted/real glass captures are active, pre-cull replay instances against each
        // capture's regions and batch all blur quads into a single buffer upload per frame.
        let mut all_ui: Vec<Instance> = Vec::new();
        let mut capture_replays: Vec<Vec<Op>> = Vec::new();
        if frame.captures > 0 {
            let mut quads = [[0.0f32; 8]; CAPTURES * 2 * MAX_REGIONS];
            let (qw, qh) = self.frost.borrow().size;
            let dims = (qw as f32, qh as f32);
            all_ui.reserve(frame.ui.len() + frame.ui.len() / 4);
            all_ui.extend_from_slice(&frame.ui);
            let mut slot = 0usize;
            for (at, op) in frame.ops.iter().enumerate() {
                let Op::Capture(c) = op else { continue };
                let regions = &c.regions[..c.count];
                let base_q = slot * 2 * MAX_REGIONS;
                for (i, r) in regions.iter().enumerate() {
                    quads[base_q + i] = [r[0], r[1], r[2], r[3], c.step, 0.0, dims.0, dims.1];
                    quads[base_q + MAX_REGIONS + i] = [r[0], r[1], r[2], r[3], 0.0, c.step, dims.0, dims.1];
                }
                let mut culled = Vec::new();
                for bop in &frame.ops[..at] {
                    match bop {
                        Op::UiBasic { bind, first, count } => {
                            let start_i = all_ui.len() as u32;
                            let src = &frame.ui[*first as usize..(*first + *count) as usize];
                            for inst in src {
                                if inst_hits_any(inst, regions) {
                                    all_ui.push(*inst);
                                }
                            }
                            let n = all_ui.len() as u32 - start_i;
                            if n > 0 {
                                culled.push(Op::UiBasic { bind: bind.clone(), first: start_i, count: n });
                            }
                        }
                        Op::Ui { bind, replay_bind, first, count } => {
                            let start_i = all_ui.len() as u32;
                            let src = &frame.ui[*first as usize..(*first + *count) as usize];
                            for inst in src {
                                if inst_hits_any(inst, regions) {
                                    all_ui.push(*inst);
                                }
                            }
                            let n = all_ui.len() as u32 - start_i;
                            if n > 0 {
                                culled.push(Op::Ui { bind: bind.clone(), replay_bind: replay_bind.clone(), first: start_i, count: n });
                            }
                        }
                        Op::Page { bind, index } => culled.push(Op::Page { bind: bind.clone(), index: *index }),
                        Op::Hole(_) | Op::Capture(_) => {}
                    }
                }
                capture_replays.push(culled);
                slot += 1;
            }
            if slot > 0 {
                let used = slot * 2 * MAX_REGIONS;
                self.queue.write_buffer(&self.blur_bufs[ring], 0, bytemuck::cast_slice(&quads[..used]));
            }
        }

        let ui_slice = if all_ui.is_empty() { frame.ui.as_slice() } else { all_ui.as_slice() };
        let ui = self.vertices(&self.ui_bufs[ring], bytemuck::cast_slice(ui_slice));
        let pages = self.vertices(&self.page_bufs[ring], bytemuck::cast_slice(&frame.pages));
        let mut enc = self.device.create_command_encoder(&Default::default());
        // The frame is one pass, cut in two wherever the frosted glass takes its copy.
        let mut start = 0;
        let mut slot = 0;
        loop {
            let capture = frame.ops[start..].iter().position(|op| matches!(op, Op::Capture(_))).map(|i| start + i);
            let end = capture.unwrap_or(frame.ops.len());
            {
                let load = if start == 0 { wgpu::LoadOp::Clear(wgpu::Color::BLACK) } else { wgpu::LoadOp::Load };
                let mut pass = begin_pass(&mut enc, target, load);
                pass.set_bind_group(0, &self.screen_bind, &[]);
                self.play(&mut pass, &frame.ops[start..end], ui.as_ref(), pages.as_ref(), size, false);
            }
            let Some(at) = capture else { break };
            if let Op::Capture(c) = &frame.ops[at] {
                let replay_ops = capture_replays.get(slot).map(Vec::as_slice).unwrap_or(&frame.ops[..at]);
                self.blur_regions(&mut enc, c, slot, ring, replay_ops, ui.as_ref(), pages.as_ref(), size);
                slot += 1;
            }
            start = at + 1;
        }
        enc.finish()
    }

    /// Plays drawing ops into a pass. `replay` is the frosted glass drawing the screen again
    /// into its small copy: it leaves out the see-through holes.
    fn play(&self, pass: &mut wgpu::RenderPass<'_>, ops: &[Op], ui: Option<&wgpu::Buffer>, pages: Option<&wgpu::Buffer>, size: (u32, u32), replay: bool) {
        for op in ops {
            match (op, ui, pages) {
                (Op::UiBasic { bind, first, count }, Some(buf), _) => {
                    pass.set_pipeline(&self.ui_basic_pipeline);
                    pass.set_bind_group(1, bind, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..4, *first..first + count);
                }
                (Op::Ui { bind, replay_bind, first, count }, Some(buf), _) => {
                    pass.set_pipeline(&self.ui_pipeline);
                    pass.set_bind_group(1, if replay { replay_bind } else { bind }, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..4, *first..first + count);
                }
                (Op::Page { bind, index }, _, Some(buf)) => {
                    pass.set_pipeline(&self.page_pipeline);
                    pass.set_bind_group(1, bind, &[]);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..4, *index..index + 1);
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
                    }
                }
                _ => {}
            }
        }
    }

    /// Draws what was drawn so far into the half-size sharp copy, only inside the regions, then
    /// blurs the regions across and down into the quarter-size backdrop.
    fn blur_regions(&self, enc: &mut wgpu::CommandEncoder, c: &Capture, slot: usize, ring: usize, before: &[Op], ui: Option<&wgpu::Buffer>, pages: Option<&wgpu::Buffer>, size: (u32, u32)) {
        let f = self.frost.borrow();
        let (gw, gh) = f.screen;
        let sx = gw as f32 / size.0.max(1) as f32;
        let sy = gh as f32 / size.1.max(1) as f32;
        if slot > 0 && c.count > 0 {
            // Only copy the tight union of this capture's regions instead of the whole screen.
            let mut ux0 = gw;
            let mut uy0 = gh;
            let mut ux1 = 0u32;
            let mut uy1 = 0u32;
            for r in &c.regions[..c.count] {
                ux0 = ux0.min(((r[0] * sx).floor().max(0.0) as u32).min(gw));
                uy0 = uy0.min(((r[1] * sy).floor().max(0.0) as u32).min(gh));
                ux1 = ux1.max((((r[0] + r[2]) * sx).ceil().max(0.0) as u32).min(gw));
                uy1 = uy1.max((((r[1] + r[3]) * sy).ceil().max(0.0) as u32).min(gh));
            }
            if ux1 > ux0 && uy1 > uy0 {
                let mut src = f.grab_tex.as_image_copy();
                src.origin = wgpu::Origin3d { x: ux0, y: uy0, z: 0 };
                let mut dst = f.snap_tex.as_image_copy();
                dst.origin = wgpu::Origin3d { x: ux0, y: uy0, z: 0 };
                enc.copy_texture_to_texture(
                    src,
                    dst,
                    wgpu::Extent3d { width: ux1 - ux0, height: uy1 - uy0, depth_or_array_layers: 1 },
                );
            }
        }
        {
            let mut pass = begin_pass(enc, &f.grab, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_viewport(0.0, 0.0, gw as f32, gh as f32, 0.0, 1.0);
            pass.set_bind_group(0, &self.screen_bind, &[]);
            for r in &c.regions[..c.count] {
                let x0 = ((r[0] * sx).floor().max(0.0) as u32).min(gw);
                let y0 = ((r[1] * sy).floor().max(0.0) as u32).min(gh);
                let x1 = (((r[0] + r[2]) * sx).ceil().max(0.0) as u32).min(gw);
                let y1 = (((r[1] + r[3]) * sy).ceil().max(0.0) as u32).min(gh);
                if x1 > x0 && y1 > y0 {
                    pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
                    self.play(&mut pass, before, ui, pages, size, true);
                }
            }
        }
        let base = (slot * 2 * MAX_REGIONS) as u32;
        let blur_buf = &self.blur_bufs[ring];
        let n = c.count as u32;
        for (view, bind, from, to) in [(&f.tmp, &f.grab_bind, base, base + n), (&f.out, &f.tmp_bind, base + MAX_REGIONS as u32, base + MAX_REGIONS as u32 + n)] {
            let mut pass = begin_pass(enc, view, wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
            pass.set_pipeline(&self.blur_pipeline);
            pass.set_bind_group(0, &self.screen_bind, &[]);
            pass.set_bind_group(1, bind, &[]);
            pass.set_vertex_buffer(0, blur_buf.slice(..));
            pass.draw(0..4, from..to);
        }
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
    Texture { tex, view, id: NEXT_ID.fetch_add(1, Ordering::Relaxed) }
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

/// Every shape, icon and letter, in one instanced draw per contiguous basic/glass run.
pub struct UiPass {
    /// The textures last drawn with, and what points the drawing at them (basic, glass, glass-replay).
    bound: Option<(u64, u64, u64, wgpu::BindGroup, wgpu::BindGroup, wgpu::BindGroup)>,
}

impl UiPass {
    pub fn new(_gl: &Gl) -> UiPass {
        UiPass { bound: None }
    }

    /// `clear: true` starts the frame over first.
    pub fn draw(&mut self, gl: &Gl, icons: &Texture, glyphs: &Texture, items: &[Instance], _screen: (i32, i32), clear: bool) {
        if clear {
            gl.begin_frame();
        }
        if items.is_empty() {
            return;
        }
        let frost = gl.frost.borrow();
        let (basic_bind, bind, replay_bind) = match &self.bound {
            Some((i, g, f, basic, bind, replay)) if *i == icons.id && *g == glyphs.id && *f == frost.id => {
                (basic.clone(), bind.clone(), replay.clone())
            }
            _ => {
                let basic = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &gl.ui_basic_layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&icons.view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glyphs.view) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
                    ],
                });
                let make = |backdrop: &wgpu::TextureView, grab: &wgpu::TextureView| {
                    gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &gl.ui_layout,
                        entries: &[
                            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&icons.view) },
                            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&glyphs.view) },
                            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gl.smooth) },
                            wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(backdrop) },
                            wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(grab) },
                        ],
                    })
                };
                let (bind, replay) = (make(&frost.out, &frost.grab), make(&frost.out, &frost.snap));
                self.bound = Some((icons.id, glyphs.id, frost.id, basic.clone(), bind.clone(), replay.clone()));
                (basic, bind, replay)
            }
        };
        drop(frost);
        let mut frame = gl.frame.borrow_mut();
        let base = frame.ui.len() as u32;
        frame.ui.extend_from_slice(items);
        // Split into contiguous basic (kind <= 2.5) and glass (kind > 2.5) runs so 95%+ of
        // screen pixels run on the light `ui_basic_pipeline` instead of the heavy glass shader.
        let mut pos = 0usize;
        while pos < items.len() {
            let is_glass = items[pos].params[3] > 2.5;
            let mut end = pos + 1;
            while end < items.len() && (items[end].params[3] > 2.5) == is_glass {
                end += 1;
            }
            let first = base + pos as u32;
            let count = (end - pos) as u32;
            if is_glass {
                frame.ops.push(Op::Ui { bind: bind.clone(), replay_bind: replay_bind.clone(), first, count });
            } else {
                frame.ops.push(Op::UiBasic { bind: basic_bind.clone(), first, count });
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
        let half = (scr.0.div_ceil(2), scr.1.div_ceil(2));
        let size = (scr.0.div_ceil(4), scr.1.div_ceil(4));
        if gl.frost.borrow().size != size || gl.frost.borrow().screen != half {
            *gl.frost.borrow_mut() = frost_targets(&gl.device, &gl.page_layout, &gl.smooth, gl.format, size, half);
        }
        // Two passes of nine taps: a tap every `step` texels of the quarter-size copy.
        let step = (blur_px * 0.032).max(0.25);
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
            frame.ops.push(Op::Capture(cap));
        }
    }
}

/// Fills the whole screen with black: what was drawn before it this frame is gone.
pub fn clear(gl: &Gl, _screen: (i32, i32)) {
    gl.begin_frame();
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

/// Uploads `rows` rows of tightly packed RGBA, `w` wide, and makes its smaller copies.
pub fn page_tile(gl: &Gl, w: u32, rows: u32, rgba: &[u8]) -> PageTile {
    let levels = 32 - w.max(rows).max(1).leading_zeros();
    let tex = gl.device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: rows, depth_or_array_layers: 1 },
        mip_level_count: levels,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    gl.queue.write_texture(
        tex.as_image_copy(),
        rgba,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(rows) },
        wgpu::Extent3d { width: w, height: rows, depth_or_array_layers: 1 },
    );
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
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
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
    let view = tex.create_view(&Default::default());
    let bind = gl.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout: &gl.page_layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gl.trilinear) },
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
        for (tile, r) in tiles {
            let index = frame.pages.len() as u32;
            frame.pages.push([r.x, r.y, r.w, r.h, alpha.clamp(0.0, 1.0), 0.0, 0.0, 0.0]);
            frame.ops.push(Op::Page { bind: tile.bind.clone(), index });
        }
    }
}
