//! Direct native OpenGL ES 3.0 backend with split `mediump` shaders, triple-buffered VBO ring,
//! full-screen clear absorption, square-outline decomposition, and adaptive `GlassTier` blurs.
//!
//! Renders directly to window FBO 0 (zero offscreen swapchain, zero `glBlitFramebuffer` Y-flip,
//! zero per-frame `eglMakeCurrent`) for ultra-low-power 120 Hz scrolling on legacy mobile GPUs
//! such as Qualcomm Adreno 530.

use std::cell::Cell;
use std::ops::Deref;
use std::sync::Arc;

use crate::tier::GlassTier;
use glow::HasContext;
use holo_glass_draw::Rect;
use holo_glass_draw::batch::Instance;

const GL_RING: usize = 5;

/// Handle to a native OpenGL ES 3.0 context plus its active glass rendering tier.
pub struct Gl {
    raw: Arc<glow::Context>,
    glass_tier: Cell<GlassTier>,
}

impl Gl {
    pub fn new(raw: Arc<glow::Context>) -> Self {
        Self { raw, glass_tier: Cell::new(GlassTier::Full) }
    }

    pub fn raw(&self) -> &glow::Context {
        &self.raw
    }

    pub fn set_glass_tier(&self, tier: GlassTier) {
        self.glass_tier.set(tier);
    }

    pub fn glass_tier(&self) -> GlassTier {
        self.glass_tier.get()
    }

    pub fn renderer_name(&self) -> String {
        unsafe { self.get_parameter_string(glow::RENDERER) }
    }
}

impl Deref for Gl {
    type Target = glow::Context;

    fn deref(&self) -> &Self::Target {
        &self.raw
    }
}

/// Sets the active glass rendering tier on this graphics device.
pub fn set_glass_tier(gl: &Gl, tier: GlassTier) {
    gl.set_glass_tier(tier);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Rgba8,
    /// One byte a pixel (letter shapes).
    R8,
}

impl Format {
    fn gl(self) -> (u32, u32) {
        match self {
            Format::Rgba8 => (glow::RGBA8, glow::RGBA),
            Format::R8 => (glow::R8, glow::RED),
        }
    }
}

pub struct Texture {
    tex: glow::Texture,
    size: (u32, u32),
}

/// An empty texture, smoothed when scaled, edges clamped.
pub fn texture(gl: &Gl, format: Format, (w, h): (u32, u32)) -> Texture {
    let (internal, fmt) = format.gl();
    unsafe {
        let tex = gl.create_texture().expect("atlas texture");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        for (k, v) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, k, v as i32);
        }
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            internal as i32,
            w as i32,
            h as i32,
            0,
            fmt,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        Texture { tex, size: (w, h) }
    }
}

/// Copies tightly packed pixels into a rectangle of the texture.
#[allow(clippy::too_many_arguments)]
pub fn write(gl: &Gl, t: &Texture, format: Format, x: u32, y: u32, w: u32, h: u32, pixels: &[u8]) {
    if w == 0 || h == 0 {
        return;
    }
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(t.tex));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            0,
            x as i32,
            y as i32,
            w as i32,
            h as i32,
            format.gl().1,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(pixels)),
        );
    }
}

/// Makes the texture `new_h` tall, keeping its top `old_h` rows. When the copy cannot be made (the
/// framebuffer that reads the old texture is not complete, or the chip reports an error) the old
/// texture is left as it was and the reason comes back.
pub fn grow(gl: &Gl, t: &mut Texture, format: Format, w: u32, old_h: u32, new_h: u32) -> Result<(), String> {
    unsafe {
        while gl.get_error() != glow::NO_ERROR {}
        let old = t.tex;
        let new = texture(gl, format, (w, new_h)).tex;
        let fbo = gl.create_framebuffer().expect("framebuffer");
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(glow::READ_FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(old), 0);
        let status = gl.check_framebuffer_status(glow::READ_FRAMEBUFFER);
        let mut failed = if status != glow::FRAMEBUFFER_COMPLETE {
            Some(format!("framebuffer status {status:#x}"))
        } else {
            None
        };
        if failed.is_none() {
            gl.bind_texture(glow::TEXTURE_2D, Some(new));
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, 0, 0, w as i32, old_h as i32);
            let e = gl.get_error();
            if e != glow::NO_ERROR {
                failed = Some(format!("GL error {e:#x}"));
            }
        }
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
        gl.delete_framebuffer(fbo);
        if let Some(why) = failed {
            gl.delete_texture(new);
            while gl.get_error() != glow::NO_ERROR {}
            return Err(why);
        }
        gl.delete_texture(old);
        t.tex = new;
        t.size = (w, new_h);
        Ok(())
    }
}

/// Injects the shared glass constants table immediately after the precision header.
fn with_glass_consts(src: &str) -> String {
    let consts = holo_glass_draw::glass::consts_glsl();
    if let Some(pos) = src.find("precision highp float;\n") {
        let split = pos + "precision highp float;\n".len();
        format!("{}{}{}", &src[..split], consts, &src[split..])
    } else {
        format!("{consts}{src}")
    }
}

/// The most strips one capture blurs.
pub const MAX_REGIONS: usize = 4;

// --- Specialized GLES 3.0 Shaders ---

/// Ultra-lean 100% `mediump` path for flat rects, vertical fades, square images, and glyphs.
/// Zero SDF math, zero `sqrt`, zero `textureSize()`, zero glass register footprint.
const FAST_VS: &str = r#"#version 300 es
layout(location = 0) in vec4 a_rect;
layout(location = 1) in mediump vec4 a_color;
layout(location = 2) in vec4 a_uv;
layout(location = 3) in mediump vec4 a_params;
uniform vec2 u_screen;
uniform vec2 u_offset;
uniform vec2 u_inv_glyph;
out mediump vec2 v_uv;
flat out mediump vec4 v_color;
flat out mediump float v_kind;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    vec2 p = a_rect.xy + u_offset + c * a_rect.zw;
    vec2 uv = mix(a_uv.xy, a_uv.zw, c);
    vec2 shape_uv = vec2(a_uv.x, a_uv.y < 0.0 ? (1.0 - c.y) : c.y);
    float kind = a_params.w;
    v_uv = kind > 1.5 ? (uv * u_inv_glyph) : (kind > 0.5 ? uv : shape_uv);
    v_color = a_color;
    v_kind = kind;
    gl_Position = vec4(p.x / u_screen.x * 2.0 - 1.0, 1.0 - p.y / u_screen.y * 2.0, 0.0, 1.0);
}"#;

const FAST_FS: &str = r#"#version 300 es
precision mediump float;
in mediump vec2 v_uv;
flat in mediump vec4 v_color;
flat in mediump float v_kind;
uniform mediump sampler2D u_icons;
uniform mediump sampler2D u_glyphs;
out mediump vec4 o;
void main() {
    if (v_kind > 1.5) {
        o = v_color * texture(u_glyphs, v_uv).r;
        return;
    }
    if (v_kind > 0.5) {
        o = texture(u_icons, v_uv) * v_color.a;
        return;
    }
    if (v_uv.x > 0.5) {
        float t = v_uv.y;
        o = v_color * (1.0 - t * t * (3.0 - 2.0 * t));
        return;
    }
    o = v_color;
}"#;

/// Rounded cover images (`kind == 1`, `extra.x > 0`): `highp` local coords for crisp corners,
/// corner-only `length(q)`, `mediump` sampler/UV/color/alpha.
const ROUND_IMG_VS: &str = r#"#version 300 es
layout(location = 0) in vec4 a_rect;
layout(location = 1) in mediump vec4 a_color;
layout(location = 2) in vec4 a_uv;
layout(location = 4) in vec4 a_extra;
uniform vec2 u_screen;
uniform vec2 u_offset;
out vec2 v_p;
out mediump vec2 v_uv;
flat out mediump vec2 v_rad_alpha;
flat out vec2 v_inner;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    vec2 p = a_rect.xy + u_offset + c * a_rect.zw;
    vec2 half_size = a_rect.zw * 0.5;
    float r = min(a_extra.x, min(half_size.x, half_size.y));
    v_p = c * a_rect.zw - half_size;
    v_uv = mix(a_uv.xy, a_uv.zw, c);
    v_rad_alpha = vec2(r, a_color.a);
    v_inner = half_size - r;
    gl_Position = vec4(p.x / u_screen.x * 2.0 - 1.0, 1.0 - p.y / u_screen.y * 2.0, 0.0, 1.0);
}"#;

const ROUND_IMG_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_p;
in mediump vec2 v_uv;
flat in mediump vec2 v_rad_alpha;
flat in vec2 v_inner;
uniform mediump sampler2D u_icons;
out mediump vec4 o;
void main() {
    vec2 q = abs(v_p) - v_inner;
    float d = (q.x > 0.0 && q.y > 0.0) ? (length(q) - v_rad_alpha.x) : (max(q.x, q.y) - v_rad_alpha.x);
    mediump float mask = clamp(0.5 - d, 0.0, 1.0);
    o = texture(u_icons, v_uv) * (v_rad_alpha.y * mask);
}"#;

/// Textureless rounded rects, stroked borders, and soft shadows (`highp` SDF, `mediump` color).
const SHAPE_VS: &str = r#"#version 300 es
layout(location = 0) in vec4 a_rect;
layout(location = 1) in mediump vec4 a_color;
layout(location = 3) in vec4 a_params;
layout(location = 4) in vec4 a_extra;
uniform vec2 u_screen;
uniform vec2 u_offset;
out vec2 v_p;
flat out mediump vec4 v_color;
flat out vec4 v_params;
flat out vec2 v_extra_zw;
flat out vec2 v_half_size;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    vec2 p = a_rect.xy + u_offset + c * a_rect.zw;
    vec2 half_size = a_rect.zw * 0.5;
    v_p = c * a_rect.zw - half_size;
    v_color = a_color;
    v_params = a_params;
    v_extra_zw = a_extra.zw;
    v_half_size = half_size;
    gl_Position = vec4(p.x / u_screen.x * 2.0 - 1.0, 1.0 - p.y / u_screen.y * 2.0, 0.0, 1.0);
}"#;

const SHAPE_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_p;
flat in mediump vec4 v_color;
flat in vec4 v_params;
flat in vec2 v_extra_zw;
flat in vec2 v_half_size;
out mediump vec4 o;
float sd_round_rect(vec2 p, vec2 half_size, float r0) {
    float r = min(r0, min(half_size.x, half_size.y));
    vec2 q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}
void main() {
    float rad = v_extra_zw.y > 0.5 ? (v_p.y > 0.0 ? v_extra_zw.x : v_params.x) : v_params.x;
    float d = sd_round_rect(v_p, v_half_size, rad);
    float soft = v_params.z;
    mediump float a = soft > 0.0 ? (1.0 - smoothstep(-soft, 0.0, d)) : clamp(0.5 - d, 0.0, 1.0);
    if (v_params.y > 0.0) {
        a *= clamp(0.5 + d + v_params.y, 0.0, 1.0);
    }
    o = v_color * a;
}"#;

/// Frosted glass (`kind == 3`): single backdrop sample without liquid-glass register overhead.
const FROST_VS: &str = r#"#version 300 es
layout(location = 0) in vec4 a_rect;
layout(location = 1) in mediump vec4 a_color;
layout(location = 3) in vec4 a_params;
layout(location = 4) in vec4 a_extra;
uniform vec2 u_screen;
uniform vec2 u_offset;
out vec2 v_p;
out mediump vec2 v_scr_uv;
out mediump float v_local_y;
flat out mediump vec4 v_color;
flat out vec2 v_rad_fade;
flat out vec2 v_half_size;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    vec2 pos = a_rect.xy + u_offset + c * a_rect.zw;
    vec2 half_size = a_rect.zw * 0.5;
    v_p = c * a_rect.zw - half_size;
    v_scr_uv = vec2(pos.x / u_screen.x, 1.0 - pos.y / u_screen.y);
    v_local_y = c.y;
    v_color = a_color;
    v_rad_fade = vec2(a_params.x, a_extra.y);
    v_half_size = half_size;
    gl_Position = vec4(pos.x / u_screen.x * 2.0 - 1.0, 1.0 - pos.y / u_screen.y * 2.0, 0.0, 1.0);
}"#;

const FROST_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_p;
in mediump vec2 v_scr_uv;
in mediump float v_local_y;
flat in mediump vec4 v_color;
flat in vec2 v_rad_fade;
flat in vec2 v_half_size;
uniform mediump sampler2D u_backdrop;
out mediump vec4 o;
float sd_round_rect(vec2 p, vec2 half_size, float r0) {
    float r = min(r0, min(half_size.x, half_size.y));
    vec2 q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}
void main() {
    mediump float m = 1.0;
    if (v_rad_fade.x > 0.0) {
        m = clamp(0.5 - sd_round_rect(v_p, v_half_size, v_rad_fade.x), 0.0, 1.0);
    }
    mediump float wash = v_color.a;
    mediump vec3 page = v_color.rgb / max(wash, 0.0001);
    float fade = v_rad_fade.y;
    bool modern = fade > 0.0 && wash > 0.01;
    if (fade > 0.0) {
        if (wash > 0.01) {
            m *= G_FADE_STRENGTH * wash * (1.0 - smoothstep(fade, 1.0, v_local_y));
        } else {
            m *= clamp((1.0 - v_local_y) / (1.0 - fade), 0.0, 1.0);
        }
    }
    mediump vec3 back = texture(u_backdrop, v_scr_uv).rgb;
    if (modern) {
        o = vec4(mix(back, page, G_FADE_PAGE_MIX), 1.0) * m;
        return;
    }
    o = vec4(page * wash + back * (1.0 - wash), 1.0) * m;
}"#;

/// Shared vertex shader for glass programs (`GLASS_FLAT`, `GLASS_LITE`, `GLASS_FULL`).
const GLASS_VS: &str = r#"#version 300 es
layout(location = 0) in vec4 a_rect;
layout(location = 1) in mediump vec4 a_color;
layout(location = 2) in vec4 a_uv;
layout(location = 3) in vec4 a_params;
layout(location = 4) in vec4 a_extra;
uniform vec2 u_screen;
uniform vec2 u_offset;
out vec2 v_p;
out vec2 v_scr;
flat out mediump vec4 v_color;
flat out vec4 v_params;
flat out vec4 v_extra;
flat out vec2 v_size;
flat out vec4 v_live;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    vec2 pos = a_rect.xy + u_offset + c * a_rect.zw;
    v_p = c * a_rect.zw - a_rect.zw * 0.5;
    v_scr = pos;
    v_color = a_color;
    v_params = a_params;
    v_extra = a_extra;
    v_size = a_rect.zw;
    v_live = a_uv;
    gl_Position = vec4(pos.x / u_screen.x * 2.0 - 1.0, 1.0 - pos.y / u_screen.y * 2.0, 0.0, 1.0);
}"#;

/// Textureless flat / fake specular glass (`kind == 4`, `extra.z > 0.5`, non-lens).
const GLASS_FLAT_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_p;
flat in mediump vec4 v_color;
flat in vec4 v_params;
flat in vec4 v_extra;
flat in vec2 v_size;
flat in vec4 v_live;
out mediump vec4 o;
float sd_round_rect(vec2 p, vec2 half_size, float r0) {
    float r = min(r0, min(half_size.x, half_size.y));
    vec2 q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}
vec2 sd_round_rect_grad(vec2 p, vec2 half_size, float rad) {
    vec2 q = abs(p) - half_size + rad;
    vec2 s = vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    if (q.x > 0.0 && q.y > 0.0) {
        return s * normalize(q + vec2(0.00001));
    }
    return q.x > q.y ? vec2(s.x, 0.0) : vec2(0.0, s.y);
}
void main() {
    float body = 1.0 - clamp(v_params.y, 0.0, 1.0);
    vec2 half_size = v_size * 0.5;
    float rad = min(v_params.x, min(half_size.x, half_size.y));
    float d = sd_round_rect(v_p, half_size, rad);
    float inside = 1.0 - smoothstep(-0.75, 0.75, d);
    if (inside < 0.003) { o = vec4(0.0); return; }
    float dens = max(v_extra.w, 0.01);
    float thick = v_live.x;
    float mat_ = v_live.y;
    float press = v_live.z;
    bool dark = v_live.w > 0.5;
    float rim_u = 1.0 - clamp(-d / (G_RIM_REACH * dens), 0.0, 1.0);
    float t = 1.0;
    if (!dark) {
        float bevel = clamp(G_BEVEL_FRAC * min(v_size.x, v_size.y) / dens, G_BEVEL_MIN, G_BEVEL_MAX) * thick * dens;
        t = clamp(-d / bevel, 0.0, 1.0);
    }
    float light = 0.0;
    if (rim_u > 0.0001 || (!dark && t < 1.0)) {
        vec2 n = sd_round_rect_grad(v_p, half_size, rad);
        float lit = dot(n, normalize(vec2(G_LIGHT_X, G_LIGHT_Y)));
        if (rim_u > 0.0001) {
            float rim = pow(rim_u, G_RIM_POW) * G_RIM_REST;
            float theme = dark ? 1.0 : G_RIM_LIGHT_THEME;
            light = rim * (G_RIM_BASE + (G_RIM_NEAR + G_RIM_TOWARD * max(lit, 0.0) + G_RIM_AWAY * max(-lit, 0.0)) * G_K) * theme * mat_;
        }
        if (!dark && t < 1.0) {
            light -= G_DARK_EDGE * pow(1.0 - t, G_DARK_EDGE_POW) * max(-lit, 0.0) * mat_;
        }
    }
    if (press > 0.0001) {
        float glow = exp(-length(v_p + half_size - v_extra.xy) / ((G_PRESS_REACH + G_PRESS_REACH_THICK * thick) * dens));
        light += press * (G_PRESS_BASE + G_PRESS_GLOW * glow * G_K);
    }
    bool fake_glass = v_extra.z > 1.5;
    if (fake_glass) {
        float v_pos = clamp(0.5 - v_p.y / max(v_size.y, 1.0), 0.0, 1.0);
        light += (dark ? 0.068 : 0.032) * v_pos * v_pos * mat_;
    }
    float a_out = v_color.a;
    if (a_out >= 0.999) {
        o = vec4(clamp(v_color.rgb + vec3(light), 0.0, 1.0) * (inside * body), inside * body);
        return;
    }
    float add = max(light, 0.0);
    if (fake_glass) {
        vec3 rgb = clamp(v_color.rgb * a_out + vec3(light), 0.0, 1.0);
        o = vec4(rgb, clamp(a_out + add, 0.0, 1.0)) * (inside * body);
        return;
    }
    o = vec4(clamp(v_color.rgb * a_out + vec3(add), 0.0, 1.0), clamp(a_out + add, 0.0, 1.0)) * (inside * body);
}"#;

/// Ultra-lite frosted glass (`GlassTier::Lite`): 1-tap 1/8-res `u_backdrop`, analytical normal.
const GLASS_LITE_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_p;
in vec2 v_scr;
flat in mediump vec4 v_color;
flat in vec4 v_params;
flat in vec4 v_extra;
flat in vec2 v_size;
flat in vec4 v_live;
uniform vec2 u_inv_screen;
uniform mediump sampler2D u_backdrop;
out mediump vec4 o;
float sd_round_rect(vec2 p, vec2 half_size, float r0) {
    float r = min(r0, min(half_size.x, half_size.y));
    vec2 q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}
vec2 sd_round_rect_grad(vec2 p, vec2 half_size, float rad) {
    vec2 q = abs(p) - half_size + rad;
    vec2 s = vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    if (q.x > 0.0 && q.y > 0.0) {
        return s * normalize(q + vec2(0.00001));
    }
    return q.x > q.y ? vec2(s.x, 0.0) : vec2(0.0, s.y);
}
mediump vec3 sat(mediump vec3 c, mediump float s) {
    mediump float l = dot(c, vec3(0.299, 0.587, 0.114));
    return mix(vec3(l), c, s);
}
void main() {
    bool lens = v_params.z > 0.5;
    float body = lens ? 1.0 : (1.0 - clamp(v_params.y, 0.0, 1.0));
    vec2 half_size = v_size * 0.5;
    float dens = max(v_extra.w, 0.01);
    float thick = v_live.x;
    float mat_ = v_live.y;
    bool overlay = v_params.z > 2.5;
    bool mark = v_params.z > 1.5 && !overlay;
    float press = mark ? G_MARK_PRESS * mat_ : (overlay ? 0.0 : v_live.z);
    bool dark = v_live.w > 0.5;
    float rad = min(v_params.x, min(half_size.x, half_size.y));
    float d = sd_round_rect(v_p, half_size, rad);
    float inside = mark ? clamp(0.5 - d, 0.0, 1.0) : (1.0 - smoothstep(-0.75, 0.75, d));
    if (inside < 0.003) { o = vec4(0.0); return; }
    if (overlay) {
        float m_amt = clamp(mat_, 0.0, 1.0);
        float vis = smoothstep(0.0, 0.12, m_amt) * v_live.z;
        vec2 n = sd_round_rect_grad(v_p, half_size, rad);
        float lit = dot(n, normalize(vec2(G_LIGHT_X, G_LIGHT_Y)));
        float outer_rim = pow(1.0 - clamp(-d / (2.4 * dens), 0.0, 1.0), 3.0);
        float spec = outer_rim * (0.14 + 0.56 * max(lit, 0.0) + 0.34 * max(-lit, 0.0));
        float rim_mul = (dark ? 0.96 : 0.78) * m_amt;
        float v_pos = clamp(0.5 - v_p.y / max(v_size.y, 1.0), 0.0, 1.0);
        float sheen = (dark ? 0.050 : 0.028) * v_pos * v_pos * m_amt;
        float fill_a = clamp(max(v_color.a, 0.08) * m_amt, 0.0, 0.14);
        float add = clamp(spec * rim_mul + sheen, 0.0, 1.0);
        vec3 rgb = clamp(v_color.rgb * fill_a + vec3(add), 0.0, 1.0);
        float a_out = clamp(fill_a + add, 0.0, 1.0);
        o = vec4(rgb, a_out) * (inside * vis * body);
        return;
    }
    vec2 scr_uv = vec2(v_scr.x * u_inv_screen.x, 1.0 - v_scr.y * u_inv_screen.y);
    mediump vec3 g = texture(u_backdrop, scr_uv).rgb;
    float h_dp = v_size.y / dens;
    float big = clamp(h_dp / G_BIG_H, 0.0, 1.0);
    float bigx = smoothstep(G_BIG_FROM, G_BIG_FULL, h_dp) * (lens ? 0.0 : 1.0);
    float fx = max(bigx, lens ? 0.0 : max(-v_extra.z, 0.0));
    float bevel = clamp(G_BEVEL_FRAC * min(v_size.x, v_size.y) / dens, G_BEVEL_MIN, G_BEVEL_MAX) * thick * dens;
    float t = clamp(-d / bevel, 0.0, 1.0);
    float rim_u = lens ? (1.0 - t) : (1.0 - clamp(-d / (G_RIM_REACH * dens), 0.0, 1.0));
    mediump vec3 page_c = g;
    g = sat(g, G_SAT);
    float tint_k = mix(min(v_color.a * (1.0 + G_TINT_BIG * big), G_TINT_CAP), G_BIG_TINT, max(bigx, G_LIGHT_TINT_SHARE * fx));
    if (mark) {
        mediump vec3 rest_c = mix(page_c, v_color.rgb * (1.0 - v_extra.x), v_extra.y);
        g = mix(rest_c, mix(g, v_color.rgb, tint_k), mat_);
    } else {
        g = mix(g, v_color.rgb, tint_k * mat_);
    }
    float light = 0.0;
    if (rim_u > 0.0001 || (!dark && t < 1.0)) {
        vec2 n = sd_round_rect_grad(v_p, half_size, rad);
        float lit = dot(n, normalize(vec2(G_LIGHT_X, G_LIGHT_Y)));
        if (rim_u > 0.0001) {
            float rim = pow(rim_u, G_RIM_POW) * (lens ? 1.0 : G_RIM_REST);
            float theme = dark ? 1.0 : G_RIM_LIGHT_THEME;
            light = rim * (G_RIM_BASE + (G_RIM_NEAR + G_RIM_TOWARD * max(lit, 0.0) + G_RIM_AWAY * max(-lit, 0.0)) * G_K) * theme * mat_;
        }
        if (!dark && t < 1.0) {
            light -= G_DARK_EDGE * pow(1.0 - t, G_DARK_EDGE_POW) * max(-lit, 0.0) * mat_;
        }
    }
    if (press > 0.0001) {
        vec2 touch = mark ? half_size : v_extra.xy;
        float glow = exp(-length(v_p + half_size - touch) / ((G_PRESS_REACH + G_PRESS_REACH_THICK * thick) * dens));
        light += press * (G_PRESS_BASE + G_PRESS_GLOW * glow * G_K);
    }
    if (mark) {
        float lens_amount = clamp(mat_, 0.0, 1.0);
        mediump vec4 lens_pm = vec4(clamp(g + vec3(light), 0.0, 1.0), 1.0);
        mediump vec4 rest_pm = vec4(v_color.rgb * (1.0 - v_extra.x) * v_extra.y, v_extra.y);
        o = mix(rest_pm, lens_pm, lens_amount) * (inside * v_live.z * body);
        return;
    }
    o = vec4(clamp(g + vec3(light), 0.0, 1.0) * (inside * body), inside * body);
}"#;

/// Full Liquid Glass (`GlassTier::Full`): analytical normal, precomputed 8-tap Vogel disc,
/// half-res `u_grab` + quarter-res `u_backdrop`, overlay droplet lens with dispersion.
const GLASS_FULL_FS: &str = r#"#version 300 es
precision highp float;
in vec2 v_p;
in vec2 v_scr;
flat in mediump vec4 v_color;
flat in vec4 v_params;
flat in vec4 v_extra;
flat in vec2 v_size;
flat in vec4 v_live;
uniform vec2 u_inv_screen;
uniform vec4 u_grab_xform;
uniform mediump sampler2D u_backdrop;
uniform mediump sampler2D u_grab;
out mediump vec4 o;
const vec2 VOGEL8[8] = vec2[8](
    vec2( 0.0906,  0.2330),
    vec2(-0.3885, -0.1912),
    vec2( 0.5446, -0.1257),
    vec2(-0.4272,  0.5050),
    vec2( 0.0504, -0.7483),
    vec2( 0.4408,  0.7023),
    vec2(-0.8442, -0.3160),
    vec2( 0.8920, -0.3765)
);
float sd_round_rect(vec2 p, vec2 half_size, float r0) {
    float r = min(r0, min(half_size.x, half_size.y));
    vec2 q = abs(p) - half_size + r;
    if (q.x > 0.0 && q.y > 0.0) {
        return length(q) - r;
    }
    return max(q.x, q.y) - r;
}
vec2 sd_round_rect_grad(vec2 p, vec2 half_size, float rad) {
    vec2 q = abs(p) - half_size + rad;
    vec2 s = vec2(p.x >= 0.0 ? 1.0 : -1.0, p.y >= 0.0 ? 1.0 : -1.0);
    if (q.x > 0.0 && q.y > 0.0) {
        return s * normalize(q + vec2(0.00001));
    }
    return q.x > q.y ? vec2(s.x, 0.0) : vec2(0.0, s.y);
}
mediump vec3 sat(mediump vec3 c, mediump float s) {
    mediump float l = dot(c, vec3(0.299, 0.587, 0.114));
    return mix(vec3(l), c, s);
}
void main() {
    bool lens = v_params.z > 0.5;
    float body = lens ? 1.0 : (1.0 - clamp(v_params.y, 0.0, 1.0));
    vec2 half_size = v_size * 0.5;
    float dens = max(v_extra.w, 0.01);
    float thick = v_live.x;
    float mat_ = v_live.y;
    bool overlay = v_params.z > 2.5;
    bool mark = v_params.z > 1.5 && !overlay;
    float press = mark ? G_MARK_PRESS * mat_ : (overlay ? 0.0 : v_live.z);
    bool dark = v_live.w > 0.5;
    float rad = min(v_params.x, min(half_size.x, half_size.y));
    float d = sd_round_rect(v_p, half_size, rad);
    float inside = mark ? clamp(0.5 - d, 0.0, 1.0) : (1.0 - smoothstep(-0.75, 0.75, d));
    if (inside < 0.003) { o = vec4(0.0); return; }
    float h_dp = v_size.y / dens;
    float big = clamp(h_dp / G_BIG_H, 0.0, 1.0);
    float bigx = smoothstep(G_BIG_FROM, G_BIG_FULL, h_dp) * (lens ? 0.0 : 1.0);
    float fx = max(bigx, lens ? 0.0 : max(-v_extra.z, 0.0));
    float bevel = clamp(G_BEVEL_FRAC * min(v_size.x, v_size.y) / dens, G_BEVEL_MIN, G_BEVEL_MAX) * thick * dens;
    float t = clamp(-d / bevel, 0.0, 1.0);
    float bend = 0.0;
    if (t < 1.0) {
        float hh = sqrt(2.0 * t - t * t);
        bend = (1.0 - hh) * (1.0 - hh);
    }
    float rim_u = lens ? (1.0 - t) : (1.0 - clamp(-d / (G_RIM_REACH * dens), 0.0, 1.0));
    float rim = rim_u > 0.0001 ? pow(rim_u, G_RIM_POW) * (lens ? 1.0 : G_RIM_REST) : 0.0;
    vec2 n = (overlay || t < 1.0 || rim > 0.0001) ? sd_round_rect_grad(v_p, half_size, rad) : vec2(0.0, 1.0);
    if (overlay) {
        float m_amt = clamp(mat_, 0.0, 1.0);
        float ov_bevel = min(15.5 * dens, min(half_size.x, half_size.y) * 0.56);
        float ov_t = clamp(-d / ov_bevel, 0.0, 1.0);
        float ov_hh = sqrt(max(2.0 * ov_t - ov_t * ov_t, 0.0));
        float ov_edge = 1.0 - ov_hh;
        float ov_bend = ov_edge * ov_edge;
        float ov_steep = ov_bend * (0.55 + 0.45 * (1.0 - ov_t));
        vec2 mag = v_p * (0.115 * m_amt * (1.0 - 0.35 * ov_bend));
        vec2 refr = n * (ov_steep * 17.5 * thick * m_amt * dens);
        vec2 sample_top = v_scr - mag - refr;
        vec2 at = (sample_top - u_grab_xform.xy) * u_grab_xform.zw;
        vec2 disp_px = n * (ov_steep * 4.5 * thick * m_amt * dens);
        vec2 disp = disp_px * u_grab_xform.zw;
        mediump vec3 og = vec3(
            texture(u_grab, at + disp * 0.85).r,
            texture(u_grab, at).g,
            texture(u_grab, at - disp * 1.15).b
        );
        og = sat(og, 1.16);
        og = mix(og, v_color.rgb, v_color.a * m_amt);
        og *= 1.0 - (dark ? 0.14 : 0.06) * ov_bend * (1.0 - ov_t) * m_amt;
        float lit = dot(n, normalize(vec2(G_LIGHT_X, G_LIGHT_Y)));
        float outer_rim = pow(1.0 - clamp(-d / (2.4 * dens), 0.0, 1.0), 3.0);
        float shoulder = pow(1.0 - ov_t, 4.2);
        float spec = outer_rim * (0.14 + 0.56 * max(lit, 0.0) + 0.34 * max(-lit, 0.0))
                   + shoulder * (0.04 + 0.11 * max(lit, 0.0) + 0.05 * max(-lit, 0.0));
        float v_pos = clamp(0.5 - v_p.y / max(v_size.y, 1.0), 0.0, 1.0);
        float dome = (dark ? 0.045 : 0.025) * v_pos * v_pos * (1.0 - 0.5 * ov_bend);
        float rim_mul = (dark ? 0.96 : 0.78) * m_amt;
        og = clamp(og + vec3(spec * rim_mul + dome * m_amt), 0.0, 1.0);
        float vis = smoothstep(0.0, 0.12, m_amt) * v_live.z;
        o = vec4(og, 1.0) * (inside * vis * body);
        return;
    }
    vec2 sample_top = v_scr - n * bend * G_BEND * thick * mat_ * dens;
    vec2 at = vec2(sample_top.x * u_inv_screen.x, 1.0 - sample_top.y * u_inv_screen.y);
    mediump vec3 soft = texture(u_backdrop, at).rgb;
    if (fx > 0.003) {
        mediump vec3 wide = soft;
        float reach = G_BIG_FROST * dens;
        for (int k = 0; k < 8; k++) {
            vec2 q = clamp(v_p + VOGEL8[k] * reach, -half_size, half_size) - v_p;
            wide += texture(u_backdrop, at + vec2(q.x, -q.y) * u_inv_screen).rgb;
        }
        soft = mix(soft, wide * (1.0 / 9.0), fx);
    }
    float blur_share = mix((G_BLUR_MIX - G_BLUR_RIM * bend) * (lens ? v_params.y : 1.0), 1.0, fx);
    mediump vec3 g = blur_share < 0.999 ? mix(texture(u_grab, at).rgb, soft, blur_share) : soft;
    mediump vec3 page_c = g;
    g = sat(g, G_SAT);
    float tint_k = mix(min(v_color.a * (1.0 + G_TINT_BIG * big), G_TINT_CAP), G_BIG_TINT, max(bigx, G_LIGHT_TINT_SHARE * fx)) * (1.0 - G_TINT_RIM * bend);
    if (mark) {
        mediump vec3 rest_c = mix(page_c, v_color.rgb * (1.0 - v_extra.x), v_extra.y);
        g = mix(rest_c, mix(g, v_color.rgb, tint_k), mat_);
    } else {
        g = mix(g, v_color.rgb, tint_k * mat_);
    }
    float light = 0.0;
    if (rim > 0.0001 || (!dark && t < 1.0)) {
        float lit = dot(n, normalize(vec2(G_LIGHT_X, G_LIGHT_Y)));
        float theme = dark ? 1.0 : G_RIM_LIGHT_THEME;
        light = rim * (G_RIM_BASE + (G_RIM_NEAR + G_RIM_TOWARD * max(lit, 0.0) + G_RIM_AWAY * max(-lit, 0.0)) * G_K) * theme * mat_;
        if (!dark && t < 1.0) {
            light -= G_DARK_EDGE * pow(1.0 - t, G_DARK_EDGE_POW) * max(-lit, 0.0) * mat_;
        }
    }
    if (press > 0.0001) {
        vec2 touch = mark ? half_size : v_extra.xy;
        float glow = exp(-length(v_p + half_size - touch) / ((G_PRESS_REACH + G_PRESS_REACH_THICK * thick) * dens));
        light += press * (G_PRESS_BASE + G_PRESS_GLOW * glow * G_K);
    }
    if (mark) {
        float lens_amount = clamp(mat_, 0.0, 1.0);
        mediump vec4 lens_pm = vec4(clamp(g + vec3(light), 0.0, 1.0), 1.0);
        mediump vec4 rest_pm = vec4(v_color.rgb * (1.0 - v_extra.x) * v_extra.y, v_extra.y);
        o = mix(rest_pm, lens_pm, lens_amount) * (inside * v_live.z * body);
        return;
    }
    o = vec4(clamp(g + vec3(light), 0.0, 1.0) * (inside * body), inside * body);
}"#;

const BLUR_VS: &str = r#"#version 300 es
void main() {
    vec2 c = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    gl_Position = vec4(c * 2.0 - 1.0, 0.0, 1.0);
}"#;

/// 9-tap separable Gaussian blur for quarter-res `GlassTier::Full`.
const BLUR_FULL_FS: &str = r#"#version 300 es
precision mediump float;
uniform mediump sampler2D u_src;
uniform vec2 u_step;
uniform vec4 u_region;
uniform vec2 u_target;
out mediump vec4 o;
void main() {
    vec2 texel = 1.0 / u_target;
    vec2 lo = u_region.xy * texel + 0.5 * texel;
    vec2 hi = max(lo, u_region.zw * texel - 0.5 * texel);
    vec2 uv = gl_FragCoord.xy * texel;
    vec2 s1 = u_step * texel;
    vec2 s2 = s1 * 2.0;
    vec2 s3 = s1 * 3.0;
    vec2 s4 = s1 * 4.0;
    o = texture(u_src, clamp(uv, lo, hi)) * 0.2042
      + (texture(u_src, clamp(uv + s1, lo, hi)) + texture(u_src, clamp(uv - s1, lo, hi))) * 0.1802
      + (texture(u_src, clamp(uv + s2, lo, hi)) + texture(u_src, clamp(uv - s2, lo, hi))) * 0.1238
      + (texture(u_src, clamp(uv + s3, lo, hi)) + texture(u_src, clamp(uv - s3, lo, hi))) * 0.0663
      + (texture(u_src, clamp(uv + s4, lo, hi)) + texture(u_src, clamp(uv - s4, lo, hi))) * 0.0276;
}"#;

/// 5-tap separable Gaussian blur for 1/8-res `GlassTier::Lite`.
const BLUR_LITE_FS: &str = r#"#version 300 es
precision mediump float;
uniform mediump sampler2D u_src;
uniform vec2 u_step;
uniform vec4 u_region;
uniform vec2 u_target;
out mediump vec4 o;
void main() {
    vec2 texel = 1.0 / u_target;
    vec2 lo = u_region.xy * texel + 0.5 * texel;
    vec2 hi = max(lo, u_region.zw * texel - 0.5 * texel);
    vec2 uv = gl_FragCoord.xy * texel;
    vec2 s1 = u_step * texel;
    vec2 s2 = s1 * 2.0;
    o = texture(u_src, clamp(uv, lo, hi)) * 0.2941
      + (texture(u_src, clamp(uv + s1, lo, hi)) + texture(u_src, clamp(uv - s1, lo, hi))) * 0.2353
      + (texture(u_src, clamp(uv + s2, lo, hi)) + texture(u_src, clamp(uv - s2, lo, hi))) * 0.1176;
}"#;

#[cfg(test)]
mod glass_source_tests {
    #[test]
    fn the_phones_shader_takes_its_glass_numbers_from_the_shared_table() {
        let src = format!(
            "{}{}",
            super::with_glass_consts(super::GLASS_FULL_FS),
            super::with_glass_consts(super::FROST_FS)
        );
        assert!(src.contains(&holo_glass_draw::glass::consts_glsl()));
        for (name, _) in holo_glass_draw::glass::TABLE {
            assert!(src.matches(name).count() >= 3, "{name} is declared but never used");
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UiBucket {
    Fast,
    RoundImg,
    Shape,
    Frost,
    GlassFlat,
    GlassLite,
    GlassFull,
    GlassOverlay,
}

#[inline]
fn ui_bucket(inst: &Instance, tier: GlassTier) -> UiBucket {
    let kind = inst.params[3];
    if kind > 3.5 {
        if inst.extra[2] > 0.5 && inst.params[2] <= 0.5 {
            UiBucket::GlassFlat
        } else if tier == GlassTier::Lite {
            UiBucket::GlassLite
        } else if inst.params[2] > 2.5 {
            UiBucket::GlassOverlay
        } else {
            UiBucket::GlassFull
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

struct Target {
    tex: glow::Texture,
    fbo: glow::Framebuffer,
}

struct OverlayTarget {
    target: Target,
    size: (i32, i32),
    xform: [f32; 4],
}

struct Frost {
    tier: GlassTier,
    size: (i32, i32),
    grab_size: (i32, i32),
    screen: (i32, i32),
    grab: Option<Target>,
    tmp: Target,
    out: Target,
}

struct BlurProg {
    program: glow::Program,
    u_src: Option<glow::UniformLocation>,
    u_step: Option<glow::UniformLocation>,
    u_region: Option<glow::UniformLocation>,
    u_target: Option<glow::UniformLocation>,
}

/// Every shape, icon, letter, and glass surface rendered via specialized `mediump` GLES3 programs
/// and a triple-buffered VBO ring.
/// GPU-resident instance buffer drawn with a vertex-shader `u_offset` and optional `glScissor`
/// so 120 Hz scrolling avoids per-frame layout, text hashing, and VBO uploads.
pub struct RetainedUi {
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    vbo_cap: usize,
    vbo_base: usize,
    ranges: Vec<(UiBucket, i32, i32)>,
    len: usize,
}

pub struct UiPass {
    fast_prog: glow::Program,
    fast_u_screen: Option<glow::UniformLocation>,
    fast_u_offset: Option<glow::UniformLocation>,
    fast_u_inv_glyph: Option<glow::UniformLocation>,

    round_img_prog: glow::Program,
    round_img_u_screen: Option<glow::UniformLocation>,
    round_img_u_offset: Option<glow::UniformLocation>,

    shape_prog: glow::Program,
    shape_u_screen: Option<glow::UniformLocation>,
    shape_u_offset: Option<glow::UniformLocation>,

    frost_prog: glow::Program,
    frost_u_screen: Option<glow::UniformLocation>,
    frost_u_offset: Option<glow::UniformLocation>,

    glass_flat_prog: glow::Program,
    glass_flat_u_screen: Option<glow::UniformLocation>,
    glass_flat_u_offset: Option<glow::UniformLocation>,

    glass_lite_prog: glow::Program,
    glass_lite_u_screen: Option<glow::UniformLocation>,
    glass_lite_u_offset: Option<glow::UniformLocation>,
    glass_lite_u_inv_screen: Option<glow::UniformLocation>,

    glass_full_prog: glow::Program,
    glass_full_u_screen: Option<glow::UniformLocation>,
    glass_full_u_offset: Option<glow::UniformLocation>,
    glass_full_u_inv_screen: Option<glow::UniformLocation>,
    glass_full_u_grab_xform: Option<glow::UniformLocation>,

    blur_full: BlurProg,
    blur_lite: BlurProg,
    blur_vao: glow::VertexArray,

    vaos: [glow::VertexArray; GL_RING],
    vbos: [glow::Buffer; GL_RING],
    vbo_caps: [usize; GL_RING],
    vbo_bases: [usize; GL_RING],
    ring: usize,

    scratch: Vec<Instance>,
    frost: Option<Frost>,
    overlay: Option<OverlayTarget>,
}

impl UiPass {
    pub fn new(gl: &Gl) -> UiPass {
        unsafe {
            let fast_prog = compile_program(gl, FAST_VS, FAST_FS);
            gl.use_program(Some(fast_prog));
            gl.uniform_1_i32(gl.get_uniform_location(fast_prog, "u_icons").as_ref(), 0);
            gl.uniform_1_i32(gl.get_uniform_location(fast_prog, "u_glyphs").as_ref(), 1);

            let round_img_prog = compile_program(gl, ROUND_IMG_VS, ROUND_IMG_FS);
            gl.use_program(Some(round_img_prog));
            gl.uniform_1_i32(gl.get_uniform_location(round_img_prog, "u_icons").as_ref(), 0);

            let shape_prog = compile_program(gl, SHAPE_VS, SHAPE_FS);

            let frost_fs = with_glass_consts(FROST_FS);
            let frost_prog = compile_program(gl, FROST_VS, &frost_fs);
            gl.use_program(Some(frost_prog));
            gl.uniform_1_i32(gl.get_uniform_location(frost_prog, "u_backdrop").as_ref(), 2);

            let glass_flat_fs = with_glass_consts(GLASS_FLAT_FS);
            let glass_flat_prog = compile_program(gl, GLASS_VS, &glass_flat_fs);

            let glass_lite_fs = with_glass_consts(GLASS_LITE_FS);
            let glass_lite_prog = compile_program(gl, GLASS_VS, &glass_lite_fs);
            gl.use_program(Some(glass_lite_prog));
            gl.uniform_1_i32(gl.get_uniform_location(glass_lite_prog, "u_backdrop").as_ref(), 2);

            let glass_full_fs = with_glass_consts(GLASS_FULL_FS);
            let glass_full_prog = compile_program(gl, GLASS_VS, &glass_full_fs);
            gl.use_program(Some(glass_full_prog));
            gl.uniform_1_i32(gl.get_uniform_location(glass_full_prog, "u_backdrop").as_ref(), 2);
            gl.uniform_1_i32(gl.get_uniform_location(glass_full_prog, "u_grab").as_ref(), 3);

            let make_blur = |fs: &str| {
                let program = compile_program(gl, BLUR_VS, fs);
                gl.use_program(Some(program));
                gl.uniform_1_i32(gl.get_uniform_location(program, "u_src").as_ref(), 0);
                BlurProg {
                    u_src: gl.get_uniform_location(program, "u_src"),
                    u_step: gl.get_uniform_location(program, "u_step"),
                    u_region: gl.get_uniform_location(program, "u_region"),
                    u_target: gl.get_uniform_location(program, "u_target"),
                    program,
                }
            };
            let blur_full = make_blur(BLUR_FULL_FS);
            let blur_lite = make_blur(BLUR_LITE_FS);
            let blur_vao = gl.create_vertex_array().expect("blur vao");

            let stride = std::mem::size_of::<Instance>() as i32;
            let mut vaos = Vec::with_capacity(GL_RING);
            let mut vbos = Vec::with_capacity(GL_RING);
            for _ in 0..GL_RING {
                let vao = gl.create_vertex_array().expect("vao");
                let vbo = gl.create_buffer().expect("vbo");
                gl.bind_vertex_array(Some(vao));
                gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
                for loc in 0..5u32 {
                    gl.enable_vertex_attrib_array(loc);
                    gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, stride, (loc * 16) as i32);
                    gl.vertex_attrib_divisor(loc, 1);
                }
                vaos.push(vao);
                vbos.push(vbo);
            }
            let vaos: [glow::VertexArray; GL_RING] = vaos.try_into().expect("vaos");
            let vbos: [glow::Buffer; GL_RING] = vbos.try_into().expect("vbos");

            UiPass {
                fast_u_screen: gl.get_uniform_location(fast_prog, "u_screen"),
                fast_u_offset: gl.get_uniform_location(fast_prog, "u_offset"),
                fast_u_inv_glyph: gl.get_uniform_location(fast_prog, "u_inv_glyph"),
                fast_prog,
                round_img_u_screen: gl.get_uniform_location(round_img_prog, "u_screen"),
                round_img_u_offset: gl.get_uniform_location(round_img_prog, "u_offset"),
                round_img_prog,
                shape_u_screen: gl.get_uniform_location(shape_prog, "u_screen"),
                shape_u_offset: gl.get_uniform_location(shape_prog, "u_offset"),
                shape_prog,
                frost_u_screen: gl.get_uniform_location(frost_prog, "u_screen"),
                frost_u_offset: gl.get_uniform_location(frost_prog, "u_offset"),
                frost_prog,
                glass_flat_u_screen: gl.get_uniform_location(glass_flat_prog, "u_screen"),
                glass_flat_u_offset: gl.get_uniform_location(glass_flat_prog, "u_offset"),
                glass_flat_prog,
                glass_lite_u_screen: gl.get_uniform_location(glass_lite_prog, "u_screen"),
                glass_lite_u_offset: gl.get_uniform_location(glass_lite_prog, "u_offset"),
                glass_lite_u_inv_screen: gl.get_uniform_location(glass_lite_prog, "u_inv_screen"),
                glass_lite_prog,
                glass_full_u_screen: gl.get_uniform_location(glass_full_prog, "u_screen"),
                glass_full_u_offset: gl.get_uniform_location(glass_full_prog, "u_offset"),
                glass_full_u_inv_screen: gl.get_uniform_location(glass_full_prog, "u_inv_screen"),
                glass_full_u_grab_xform: gl.get_uniform_location(glass_full_prog, "u_grab_xform"),
                glass_full_prog,
                blur_full,
                blur_lite,
                blur_vao,
                vaos,
                vbos,
                vbo_caps: [0; GL_RING],
                vbo_bases: [0; GL_RING],
                ring: 0,
                scratch: Vec::with_capacity(512),
                frost: None,
                overlay: None,
            }
        }
    }

    fn target(gl: &Gl, (w, h): (i32, i32)) -> Target {
        unsafe {
            let tex = texture(gl, Format::Rgba8, (w as u32, h as u32)).tex;
            let fbo = gl.create_framebuffer().expect("frost framebuffer");
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            Target { tex, fbo }
        }
    }

    /// Adaptive backdrop capture:
    /// - `GlassTier::Lite`: 1/8-res `out` + `tmp` (no `grab` FBO), 5-tap separable Gaussian.
    /// - `GlassTier::Full`: 1/2-res `grab` + 1/4-res `tmp` + `out`, 9-tap separable Gaussian.
    pub fn capture_backdrop(&mut self, gl: &Gl, screen: (i32, i32), regions: &[Rect], blur_px: f32) {
        let tier = gl.glass_tier();
        if tier == GlassTier::Fake {
            return;
        }
        let (sw, sh) = (screen.0.max(1), screen.1.max(1));
        let (blur_div, grab_div, need_grab) = if tier == GlassTier::Lite {
            (8i32, 8i32, false)
        } else {
            (4i32, 2i32, true)
        };
        let size = ((sw + blur_div - 1) / blur_div, (sh + blur_div - 1) / blur_div);
        let grab_size = ((sw + grab_div - 1) / grab_div, (sh + grab_div - 1) / grab_div);
        if self.frost.as_ref().is_none_or(|f| f.tier != tier || f.size != size || f.screen != (sw, sh)) {
            if let Some(old) = self.frost.take() {
                unsafe {
                    if let Some(g) = old.grab {
                        gl.delete_framebuffer(g.fbo);
                        gl.delete_texture(g.tex);
                    }
                    for t in [old.tmp, old.out] {
                        gl.delete_framebuffer(t.fbo);
                        gl.delete_texture(t.tex);
                    }
                }
            }
            self.frost = Some(Frost {
                tier,
                size,
                grab_size,
                screen: (sw, sh),
                grab: need_grab.then(|| Self::target(gl, grab_size)),
                tmp: Self::target(gl, size),
                out: Self::target(gl, size),
            });
        }
        let Some(f) = self.frost.as_ref() else { return };
        let step = if tier == GlassTier::Lite {
            (blur_px * (0.128 / blur_div as f32) * 1.45).max(0.35)
        } else {
            (blur_px * (0.128 / blur_div as f32)).max(0.25)
        };
        let pad = blur_px * 1.4;
        let mut texels = [[0i32; 4]; MAX_REGIONS];
        let mut n = 0;
        let div_f = blur_div as f32;
        for r in regions.iter().take(MAX_REGIONS) {
            let (x0, x1) = ((r.x - pad).max(0.0), (r.x + r.w + pad).min(sw as f32));
            let (y0, y1) = ((sh as f32 - (r.y + r.h) - pad).max(0.0), (sh as f32 - r.y + pad).min(sh as f32));
            let q = [
                (x0 / div_f).floor() as i32,
                (y0 / div_f).floor() as i32,
                ((x1 / div_f).ceil() as i32).min(size.0),
                ((y1 / div_f).ceil() as i32).min(size.1),
            ];
            if q[2] > q[0] && q[3] > q[1] {
                texels[n] = q;
                n += 1;
            }
        }
        let texels = &texels[..n];
        if texels.is_empty() {
            return;
        }
        unsafe {
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            let (blit_dst, dst_sz) = match f.grab.as_ref() {
                Some(g) => (g, f.grab_size),
                None => (&f.out, f.size),
            };
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(blit_dst.fbo));
            let sx = dst_sz.0 as f32 / sw as f32;
            let sy = dst_sz.1 as f32 / sh as f32;
            for q in texels {
                let (sx0, sy0) = ((q[0] * blur_div).clamp(0, sw), (q[1] * blur_div).clamp(0, sh));
                let (sx1, sy1) = ((q[2] * blur_div).clamp(0, sw), (q[3] * blur_div).clamp(0, sh));
                let (dx0, dy0) = ((sx0 as f32 * sx).floor() as i32, (sy0 as f32 * sy).floor() as i32);
                let (dx1, dy1) = (((sx1 as f32 * sx).ceil() as i32).min(dst_sz.0), ((sy1 as f32 * sy).ceil() as i32).min(dst_sz.1));
                if sx1 > sx0 && sy1 > sy0 && dx1 > dx0 && dy1 > dy0 {
                    gl.blit_framebuffer(sx0, sy0, sx1, sy1, dx0, dy0, dx1, dy1, glow::COLOR_BUFFER_BIT, glow::LINEAR);
                }
            }
            let bp = if tier == GlassTier::Lite { &self.blur_lite } else { &self.blur_full };
            gl.use_program(Some(bp.program));
            gl.bind_vertex_array(Some(self.blur_vao));
            gl.uniform_1_i32(bp.u_src.as_ref(), 0);
            gl.uniform_2_f32(bp.u_target.as_ref(), size.0 as f32, size.1 as f32);
            gl.active_texture(glow::TEXTURE0);
            gl.enable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, size.0, size.1);
            let first_src = f.grab.as_ref().unwrap_or(&f.out);
            for (from, to, dx, dy) in [(first_src, &f.tmp, step, 0.0), (&f.tmp, &f.out, 0.0, step)] {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(to.fbo));
                gl.bind_texture(glow::TEXTURE_2D, Some(from.tex));
                gl.uniform_2_f32(bp.u_step.as_ref(), dx, dy);
                for q in texels {
                    gl.scissor(q[0], q[1], q[2] - q[0], q[3] - q[1]);
                    gl.uniform_4_f32(bp.u_region.as_ref(), q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32);
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                }
            }
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, sw, sh);
        }
    }

    /// 1:1 native-resolution local sharp capture for a lifted Liquid Glass overlay droplet:
    /// single `glBlitFramebuffer` of the tiny padded droplet strip directly from FBO 0 (zero blur
    /// passes, ~0.4 MB lazy FBO) so icons and text stay pixel-crisp under magnification.
    pub fn capture_overlay(&mut self, gl: &Gl, screen: (i32, i32), region: Rect) {
        if gl.glass_tier() != GlassTier::Full {
            return;
        }
        let (sw, sh) = (screen.0.max(1), screen.1.max(1));
        let pad = (region.h * 0.45).max(48.0);
        let x0 = (region.x - pad).floor().max(0.0) as i32;
        let y0 = (region.y - pad).floor().max(0.0) as i32;
        let x1 = (region.x + region.w + pad).ceil().min(sw as f32) as i32;
        let y1 = (region.y + region.h + pad).ceil().min(sh as f32) as i32;
        let w = (x1 - x0).max(1);
        let h = (y1 - y0).max(1);
        let tw = (((w + 63) / 64) * 64).min(sw).max(w);
        let th = (((h + 63) / 64) * 64).min(sh).max(h);
        let need_alloc = self.overlay.as_ref().is_none_or(|o| o.size.0 < tw || o.size.1 < th);
        if need_alloc {
            if let Some(old) = self.overlay.take() {
                unsafe {
                    gl.delete_framebuffer(old.target.fbo);
                    gl.delete_texture(old.target.tex);
                }
            }
            self.overlay = Some(OverlayTarget {
                target: Self::target(gl, (tw, th)),
                size: (tw, th),
                xform: [0.0, sh as f32, 1.0 / sw as f32, -1.0 / sh as f32],
            });
        }
        let Some(ov) = self.overlay.as_mut() else { return };
        let (ow, oh) = (ov.size.0.min(sw), ov.size.1.min(sh));
        let sx0 = x0.min(sw - ow).max(0);
        let sy0_top = y0.min(sh - oh).max(0);
        let sx1 = sx0 + ow;
        let sy1_top = sy0_top + oh;
        let gl_y0 = sh - sy1_top;
        let gl_y1 = sh - sy0_top;
        ov.xform = [sx0 as f32, sy1_top as f32, 1.0 / ov.size.0 as f32, -1.0 / ov.size.1 as f32];
        unsafe {
            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(ov.target.fbo));
            gl.blit_framebuffer(sx0, gl_y0, sx1, gl_y1, 0, 0, ow, oh, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, sw, sh);
        }
    }

    /// `clear: false` draws over what's already there.
    pub fn draw(&mut self, gl: &Gl, icons: &Texture, glyphs: &Texture, items: &[Instance], screen: (i32, i32), clear: bool) {
        let (sw, sh) = (screen.0.max(1), screen.1.max(1));
        let swf = sw as f32;
        let shf = sh as f32;
        let mut draw_items = items;
        let mut clear_rgba = [0.0f32, 0.0, 0.0, 0.0];
        if clear {
            // Absorb an initial opaque full-screen flat rect directly into glClearColor.
            if let Some(first) = items.first() {
                let [x, y, w, h] = first.rect;
                let [r, g, b, a] = first.color;
                if first.params[3] <= 0.5
                    && first.params[0] <= 0.0
                    && first.params[1] <= 0.0
                    && first.params[2] <= 0.0
                    && first.extra[3] <= 0.5
                    && first.uv[0] <= 0.5
                    && a >= 0.999
                    && x <= 0.0
                    && y <= 0.0
                    && x + w >= swf
                    && y + h >= shf
                {
                    clear_rgba = [r, g, b, 1.0];
                    draw_items = &items[1..];
                }
            }
        }
        unsafe {
            gl.viewport(0, 0, sw, sh);
            if clear {
                gl.clear_color(clear_rgba[0], clear_rgba[1], clear_rgba[2], clear_rgba[3]);
                gl.clear(glow::COLOR_BUFFER_BIT);
            }
            if draw_items.is_empty() {
                return;
            }
            // Expand square outlines into non-overlapping flat edge rects inside the scratch buffer.
            self.scratch.clear();
            self.scratch.reserve(draw_items.len());
            for inst in draw_items {
                if let Some((edges, n)) = crate::outline::expand_square_outline(inst) {
                    self.scratch.extend_from_slice(&edges[..n]);
                } else {
                    self.scratch.push(*inst);
                }
            }
            let upload = self.scratch.as_slice();
            let bytes = bytemuck::cast_slice(upload);

            let idx = self.ring;
            self.ring = (idx + 1) % GL_RING;
            let stride = std::mem::size_of::<Instance>() as i32;

            gl.bind_vertex_array(Some(self.vaos[idx]));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbos[idx]));
            if bytes.len() > self.vbo_caps[idx] {
                let cap = bytes.len().next_power_of_two().max(16 * 1024);
                gl.buffer_data_size(glow::ARRAY_BUFFER, cap as i32, glow::STREAM_DRAW);
                self.vbo_caps[idx] = cap;
            }
            gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, bytes);

            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(icons.tex));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(glyphs.tex));
            if let Some(f) = self.frost.as_ref() {
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, Some(f.out.tex));
                if let Some(g) = f.grab.as_ref() {
                    gl.active_texture(glow::TEXTURE3);
                    gl.bind_texture(glow::TEXTURE_2D, Some(g.tex));
                }
            }
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);

            let inv_glyph = (1.0 / glyphs.size.0.max(1) as f32, 1.0 / glyphs.size.1.max(1) as f32);
            let inv_scr = (1.0 / swf, 1.0 / shf);
            let tier = gl.glass_tier();
            let mut fast_set = false;
            let mut round_img_set = false;
            let mut shape_set = false;
            let mut frost_set = false;
            let mut glass_flat_set = false;
            let mut glass_lite_set = false;
            let mut glass_full_set = false;

            let mut pos = 0usize;
            while pos < upload.len() {
                let bucket = ui_bucket(&upload[pos], tier);
                let mut end = pos + 1;
                while end < upload.len() && ui_bucket(&upload[end], tier) == bucket {
                    end += 1;
                }
                let count = (end - pos) as i32;
                // GLES 3.0 has no glDrawArraysInstancedBaseInstance: shift attrib offsets for non-zero base.
                if self.vbo_bases[idx] != pos {
                    let base_off = (pos as i32) * stride;
                    for loc in 0..5u32 {
                        gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, stride, base_off + (loc * 16) as i32);
                    }
                    self.vbo_bases[idx] = pos;
                }
                match bucket {
                    UiBucket::Fast => {
                        gl.use_program(Some(self.fast_prog));
                        if !fast_set {
                            gl.uniform_2_f32(self.fast_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.fast_u_offset.as_ref(), 0.0, 0.0);
                            gl.uniform_2_f32(self.fast_u_inv_glyph.as_ref(), inv_glyph.0, inv_glyph.1);
                            fast_set = true;
                        }
                    }
                    UiBucket::RoundImg => {
                        gl.use_program(Some(self.round_img_prog));
                        if !round_img_set {
                            gl.uniform_2_f32(self.round_img_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.round_img_u_offset.as_ref(), 0.0, 0.0);
                            round_img_set = true;
                        }
                    }
                    UiBucket::Shape => {
                        gl.use_program(Some(self.shape_prog));
                        if !shape_set {
                            gl.uniform_2_f32(self.shape_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.shape_u_offset.as_ref(), 0.0, 0.0);
                            shape_set = true;
                        }
                    }
                    UiBucket::Frost => {
                        gl.use_program(Some(self.frost_prog));
                        if !frost_set {
                            gl.uniform_2_f32(self.frost_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.frost_u_offset.as_ref(), 0.0, 0.0);
                            frost_set = true;
                        }
                    }
                    UiBucket::GlassFlat => {
                        gl.use_program(Some(self.glass_flat_prog));
                        if !glass_flat_set {
                            gl.uniform_2_f32(self.glass_flat_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.glass_flat_u_offset.as_ref(), 0.0, 0.0);
                            glass_flat_set = true;
                        }
                    }
                    UiBucket::GlassLite => {
                        gl.use_program(Some(self.glass_lite_prog));
                        if !glass_lite_set {
                            gl.uniform_2_f32(self.glass_lite_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.glass_lite_u_offset.as_ref(), 0.0, 0.0);
                            gl.uniform_2_f32(self.glass_lite_u_inv_screen.as_ref(), inv_scr.0, inv_scr.1);
                            glass_lite_set = true;
                        }
                    }
                    UiBucket::GlassFull => {
                        gl.use_program(Some(self.glass_full_prog));
                        if let Some(g) = self.frost.as_ref().and_then(|f| f.grab.as_ref()) {
                            gl.active_texture(glow::TEXTURE3);
                            gl.bind_texture(glow::TEXTURE_2D, Some(g.tex));
                        }
                        if !glass_full_set {
                            gl.uniform_2_f32(self.glass_full_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.glass_full_u_offset.as_ref(), 0.0, 0.0);
                            gl.uniform_2_f32(self.glass_full_u_inv_screen.as_ref(), inv_scr.0, inv_scr.1);
                            glass_full_set = true;
                        }
                        gl.uniform_4_f32(self.glass_full_u_grab_xform.as_ref(), 0.0, shf, inv_scr.0, -inv_scr.1);
                    }
                    UiBucket::GlassOverlay => {
                        gl.use_program(Some(self.glass_full_prog));
                        if !glass_full_set {
                            gl.uniform_2_f32(self.glass_full_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.glass_full_u_offset.as_ref(), 0.0, 0.0);
                            gl.uniform_2_f32(self.glass_full_u_inv_screen.as_ref(), inv_scr.0, inv_scr.1);
                            glass_full_set = true;
                        }
                        if let Some(ov) = self.overlay.as_ref() {
                            gl.active_texture(glow::TEXTURE3);
                            gl.bind_texture(glow::TEXTURE_2D, Some(ov.target.tex));
                            gl.uniform_4_f32(self.glass_full_u_grab_xform.as_ref(), ov.xform[0], ov.xform[1], ov.xform[2], ov.xform[3]);
                        } else {
                            if let Some(g) = self.frost.as_ref().and_then(|f| f.grab.as_ref()) {
                                gl.active_texture(glow::TEXTURE3);
                                gl.bind_texture(glow::TEXTURE_2D, Some(g.tex));
                            }
                            gl.uniform_4_f32(self.glass_full_u_grab_xform.as_ref(), 0.0, shf, inv_scr.0, -inv_scr.1);
                        }
                    }
                }
                gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, count);
                pos = end;
            }
        }
    }

    pub fn new_retained(gl: &Gl) -> RetainedUi {
        unsafe {
            let stride = std::mem::size_of::<Instance>() as i32;
            let vao = gl.create_vertex_array().expect("retained vao");
            let vbo = gl.create_buffer().expect("retained vbo");
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            for loc in 0..5u32 {
                gl.enable_vertex_attrib_array(loc);
                gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, stride, (loc * 16) as i32);
                gl.vertex_attrib_divisor(loc, 1);
            }
            gl.bind_vertex_array(None);
            RetainedUi { vao, vbo, vbo_cap: 0, vbo_base: 0, ranges: Vec::new(), len: 0 }
        }
    }

    pub fn destroy_retained(gl: &Gl, r: RetainedUi) {
        unsafe {
            gl.delete_buffer(r.vbo);
            gl.delete_vertex_array(r.vao);
        }
    }

    pub fn upload_retained(&mut self, gl: &Gl, r: &mut RetainedUi, items: &[Instance]) {
        self.scratch.clear();
        self.scratch.reserve(items.len());
        for inst in items {
            if let Some((edges, n)) = crate::outline::expand_square_outline(inst) {
                self.scratch.extend_from_slice(&edges[..n]);
            } else {
                self.scratch.push(*inst);
            }
        }
        let upload = self.scratch.as_slice();
        let tier = gl.glass_tier();
        r.ranges.clear();
        let mut pos = 0usize;
        while pos < upload.len() {
            let bucket = ui_bucket(&upload[pos], tier);
            let mut end = pos + 1;
            while end < upload.len() && ui_bucket(&upload[end], tier) == bucket {
                end += 1;
            }
            r.ranges.push((bucket, pos as i32, (end - pos) as i32));
            pos = end;
        }
        r.len = upload.len();
        if upload.is_empty() {
            return;
        }
        let bytes = bytemuck::cast_slice(upload);
        unsafe {
            gl.bind_vertex_array(Some(r.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(r.vbo));
            if bytes.len() > r.vbo_cap {
                let cap = bytes.len().next_power_of_two().max(16 * 1024);
                gl.buffer_data_size(glow::ARRAY_BUFFER, cap as i32, glow::STATIC_DRAW);
                r.vbo_cap = cap;
            }
            gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, bytes);
            let stride = std::mem::size_of::<Instance>() as i32;
            if r.vbo_base != 0 {
                for loc in 0..5u32 {
                    gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, stride, (loc * 16) as i32);
                }
                r.vbo_base = 0;
            }
            gl.bind_vertex_array(None);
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
        let (sw, sh) = (screen.0.max(1), screen.1.max(1));
        let swf = sw as f32;
        let shf = sh as f32;
        let (ox, oy) = offset;
        unsafe {
            gl.viewport(0, 0, sw, sh);
            gl.disable(glow::SCISSOR_TEST);
            if let Some([cr, cg, cb, ca]) = clear_rgba {
                gl.clear_color(cr, cg, cb, ca);
                gl.clear(glow::COLOR_BUFFER_BIT);
            }
            if r.ranges.is_empty() {
                return;
            }
            let use_scissor = if let Some(sc) = scissor {
                let x0 = sc.x.max(0.0).floor() as i32;
                let y0_top = sc.y.max(0.0).floor() as i32;
                let x1 = ((sc.x + sc.w).ceil().max(0.0) as i32).min(sw);
                let y1_top = ((sc.y + sc.h).ceil().max(0.0) as i32).min(sh);
                if x1 <= x0 || y1_top <= y0_top {
                    return;
                }
                gl.enable(glow::SCISSOR_TEST);
                gl.scissor(x0, sh - y1_top, x1 - x0, y1_top - y0_top);
                true
            } else {
                false
            };

            let stride = std::mem::size_of::<Instance>() as i32;
            gl.bind_vertex_array(Some(r.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(r.vbo));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(icons.tex));
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(glyphs.tex));
            if let Some(f) = self.frost.as_ref() {
                gl.active_texture(glow::TEXTURE2);
                gl.bind_texture(glow::TEXTURE_2D, Some(f.out.tex));
                if let Some(g) = f.grab.as_ref() {
                    gl.active_texture(glow::TEXTURE3);
                    gl.bind_texture(glow::TEXTURE_2D, Some(g.tex));
                }
            }
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);

            let inv_glyph = (1.0 / glyphs.size.0.max(1) as f32, 1.0 / glyphs.size.1.max(1) as f32);
            let inv_scr = (1.0 / swf, 1.0 / shf);
            let mut fast_set = false;
            let mut round_img_set = false;
            let mut shape_set = false;
            let mut frost_set = false;
            let mut glass_flat_set = false;
            let mut glass_lite_set = false;
            let mut glass_full_set = false;

            for &(bucket, first, count) in &r.ranges {
                let first_u = first as usize;
                if r.vbo_base != first_u {
                    let base_off = first * stride;
                    for loc in 0..5u32 {
                        gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, stride, base_off + (loc * 16) as i32);
                    }
                    r.vbo_base = first_u;
                }
                match bucket {
                    UiBucket::Fast => {
                        gl.use_program(Some(self.fast_prog));
                        if !fast_set {
                            gl.uniform_2_f32(self.fast_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.fast_u_offset.as_ref(), ox, oy);
                            gl.uniform_2_f32(self.fast_u_inv_glyph.as_ref(), inv_glyph.0, inv_glyph.1);
                            fast_set = true;
                        }
                    }
                    UiBucket::RoundImg => {
                        gl.use_program(Some(self.round_img_prog));
                        if !round_img_set {
                            gl.uniform_2_f32(self.round_img_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.round_img_u_offset.as_ref(), ox, oy);
                            round_img_set = true;
                        }
                    }
                    UiBucket::Shape => {
                        gl.use_program(Some(self.shape_prog));
                        if !shape_set {
                            gl.uniform_2_f32(self.shape_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.shape_u_offset.as_ref(), ox, oy);
                            shape_set = true;
                        }
                    }
                    UiBucket::Frost => {
                        gl.use_program(Some(self.frost_prog));
                        if !frost_set {
                            gl.uniform_2_f32(self.frost_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.frost_u_offset.as_ref(), ox, oy);
                            frost_set = true;
                        }
                    }
                    UiBucket::GlassFlat => {
                        gl.use_program(Some(self.glass_flat_prog));
                        if !glass_flat_set {
                            gl.uniform_2_f32(self.glass_flat_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.glass_flat_u_offset.as_ref(), ox, oy);
                            glass_flat_set = true;
                        }
                    }
                    UiBucket::GlassLite => {
                        gl.use_program(Some(self.glass_lite_prog));
                        if !glass_lite_set {
                            gl.uniform_2_f32(self.glass_lite_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.glass_lite_u_offset.as_ref(), ox, oy);
                            gl.uniform_2_f32(self.glass_lite_u_inv_screen.as_ref(), inv_scr.0, inv_scr.1);
                            glass_lite_set = true;
                        }
                    }
                    UiBucket::GlassFull | UiBucket::GlassOverlay => {
                        gl.use_program(Some(self.glass_full_prog));
                        if !glass_full_set {
                            gl.uniform_2_f32(self.glass_full_u_screen.as_ref(), swf, shf);
                            gl.uniform_2_f32(self.glass_full_u_offset.as_ref(), ox, oy);
                            gl.uniform_2_f32(self.glass_full_u_inv_screen.as_ref(), inv_scr.0, inv_scr.1);
                            gl.uniform_4_f32(self.glass_full_u_grab_xform.as_ref(), 0.0, shf, inv_scr.0, -inv_scr.1);
                            glass_full_set = true;
                        }
                    }
                }
                gl.draw_arrays_instanced(glow::TRIANGLE_STRIP, 0, 4, count);
            }
            if use_scissor {
                gl.disable(glow::SCISSOR_TEST);
            }
        }
    }
}

/// Fills the whole screen with black.
pub fn clear(gl: &Gl, screen: (i32, i32)) {
    unsafe {
        gl.viewport(0, 0, screen.0, screen.1);
        gl.clear_color(0.0, 0.0, 0.0, 1.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}

/// Fills the whole screen with transparent black (`rgba(0,0,0,0)`) so a native hardware
/// video layer underneath (Android `SurfaceView`) shows through.
pub fn clear_transparent(gl: &Gl, screen: (i32, i32)) {
    unsafe {
        gl.viewport(0, 0, screen.0, screen.1);
        gl.clear_color(0.0, 0.0, 0.0, 0.0);
        gl.clear(glow::COLOR_BUFFER_BIT);
    }
}

/// Invalidates the default framebuffer's color attachment so TBDR GPUs (Adreno/Mali) skip
/// loading the previous frame from RAM into GMEM when the frame will overwrite every pixel.
pub fn discard_color(gl: &Gl, screen: (i32, i32)) {
    unsafe {
        gl.viewport(0, 0, screen.0, screen.1);
        gl.invalidate_framebuffer(glow::FRAMEBUFFER, &[glow::COLOR]);
    }
}

/// The largest texture side the chip takes (at least 2048).
pub fn max_texture_size(gl: &Gl) -> u32 {
    unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE).max(2048) as u32 }
}

/// One stacked piece of a manga page, with smaller copies for drawing it shrunk.
pub struct PageTile(glow::Texture);

/// A planar YUV video frame stored on the GPU (`R8` luma + `RG8` NV12 or `R8`+`R8` I420 chroma)
/// so YUV→RGB conversion and bilinear chroma upsampling run in a `mediump` GLES3 fragment shader
/// instead of burning a full CPU core and uploading 2.67× more RGBA bytes per frame.
pub struct YuvTile {
    y_tex: glow::Texture,
    u_tex: glow::Texture,
    v_tex: Option<glow::Texture>,
    pub w: u32,
    pub h: u32,
    pub uv_w: u32,
    pub uv_h: u32,
    pub semiplanar: bool,
    pub color_space: u8,
    pub full_range: bool,
}

/// Allocates GPU textures for an 8-bit YUV video frame (`NV12` when `semiplanar`, else `I420`).
pub fn yuv_tile(gl: &Gl, w: u32, h: u32, uv_w: u32, uv_h: u32, semiplanar: bool) -> YuvTile {
    let make = |fmt: u32, tw: u32, th: u32| unsafe {
        let tex = gl.create_texture().expect("yuv tex");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, fmt, tw.max(1) as i32, th.max(1) as i32);
        tex
    };
    let y_tex = make(glow::R8, w, h);
    let u_tex = make(if semiplanar { glow::RG8 } else { glow::R8 }, uv_w, uv_h);
    let v_tex = (!semiplanar).then(|| make(glow::R8, uv_w, uv_h));
    unsafe { gl.bind_texture(glow::TEXTURE_2D, None) };
    YuvTile { y_tex, u_tex, v_tex, w, h, uv_w, uv_h, semiplanar, color_space: 0, full_range: false }
}

/// Uploads raw 8-bit Y/UV (NV12) or Y/U/V (I420) planes using `UNPACK_ROW_LENGTH` (zero CPU repack).
#[allow(clippy::too_many_arguments)]
pub fn write_yuv_frame(
    gl: &Gl,
    t: &mut YuvTile,
    y_stride: u32,
    uv_stride: u32,
    color_space: u8,
    full_range: bool,
    y: &[u8],
    u: &[u8],
    v: &[u8],
) {
    t.color_space = color_space;
    t.full_range = full_range;
    unsafe {
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);

        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, y_stride.max(t.w) as i32);
        gl.bind_texture(glow::TEXTURE_2D, Some(t.y_tex));
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            0,
            0,
            0,
            t.w as i32,
            t.h as i32,
            glow::RED,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(y)),
        );

        // `uv_stride` is in pixel units: for `GL_RG8` each pixel is 2 bytes (1 UV pair),
        // matching `uv_stride_px`; for `GL_R8` each pixel is 1 byte.
        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, uv_stride.max(t.uv_w) as i32);
        gl.bind_texture(glow::TEXTURE_2D, Some(t.u_tex));
        let u_fmt = if t.semiplanar { glow::RG } else { glow::RED };
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            0,
            0,
            0,
            t.uv_w as i32,
            t.uv_h as i32,
            u_fmt,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(u)),
        );
        if let Some(vt) = t.v_tex {
            gl.bind_texture(glow::TEXTURE_2D, Some(vt));
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                t.uv_w as i32,
                t.uv_h as i32,
                glow::RED,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(v)),
            );
        }

        gl.bind_texture(glow::TEXTURE_2D, None);
        gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
    }
}

pub fn delete_yuv_tile(gl: &Gl, t: YuvTile) {
    unsafe {
        gl.delete_texture(t.y_tex);
        gl.delete_texture(t.u_tex);
        if let Some(vt) = t.v_tex {
            gl.delete_texture(vt);
        }
    }
}

fn yuv_matrix_uniforms(color_space: u8, full_range: bool) -> ((f32, f32), (f32, f32, f32, f32)) {
    let (cy, y_off) = if full_range { (1.0, 0.0) } else { (255.0 / 219.0, 16.0 / 255.0) };
    let c = match (color_space, full_range) {
        (1, true) => (1.4020, 0.3441, 0.7141, 1.7720),
        (1, false) => (1.5960, 0.3918, 0.8130, 2.0172),
        (2, true) => (1.4746, 0.1646, 0.5714, 1.8814),
        (2, false) => (1.6787, 0.1873, 0.6504, 2.1418),
        (_, true) => (1.5748, 0.1873, 0.4681, 1.8556),
        (_, false) => (1.7927, 0.2132, 0.5329, 2.1124),
    };
    ((cy, y_off), c)
}

/// Uploads `rows` rows of tightly packed RGBA, `w` wide.
/// Phone/webtoon-width pages (`w <= 1440`) skip `glGenerateMipmap` (0 stalls, -25% VRAM, 4-tap
/// bilinear); oversized scans use `LINEAR_MIPMAP_NEAREST` (4 taps instead of 8 trilinear taps).
pub fn page_tile(gl: &Gl, w: u32, rows: u32, rgba: &[u8]) -> PageTile {
    let mip = w > 1440 && gl.glass_tier() != GlassTier::Lite;
    unsafe {
        let tex = gl.create_texture().expect("page tex");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            if mip { glow::LINEAR_MIPMAP_NEAREST } else { glow::LINEAR } as i32,
        );
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            w as i32,
            rows as i32,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(rgba)),
        );
        if mip {
            gl.generate_mipmap(glow::TEXTURE_2D);
        }
        gl.bind_texture(glow::TEXTURE_2D, None);
        PageTile(tex)
    }
}

/// A `w` x `h` picture for video frames: no smaller copies, written by `write_frame`.
pub fn frame_tile(gl: &Gl, w: u32, h: u32) -> PageTile {
    unsafe {
        let tex = gl.create_texture().expect("frame tex");
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, w as i32, h as i32);
        gl.bind_texture(glow::TEXTURE_2D, None);
        PageTile(tex)
    }
}

/// Replaces a frame tile's picture with tightly packed RGBA of its size.
pub fn write_frame(gl: &Gl, t: &PageTile, w: u32, h: u32, rgba: &[u8]) {
    unsafe {
        gl.bind_texture(glow::TEXTURE_2D, Some(t.0));
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 4);
        gl.tex_sub_image_2d(
            glow::TEXTURE_2D,
            0,
            0,
            0,
            w as i32,
            h as i32,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(Some(rgba)),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
    }
}

pub fn delete_tile(gl: &Gl, t: PageTile) {
    unsafe { gl.delete_texture(t.0) };
}

const PAGE_VS: &str = r#"#version 300 es
uniform vec4 u_rect;
uniform vec2 u_screen;
out mediump vec2 v_uv;
void main() {
    vec2 c = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    v_uv = c;
    vec2 p = u_rect.xy + c * u_rect.zw;
    gl_Position = vec4(p.x / u_screen.x * 2.0 - 1.0, 1.0 - p.y / u_screen.y * 2.0, 0.0, 1.0);
}"#;

const PAGE_FS: &str = r#"#version 300 es
precision mediump float;
in mediump vec2 v_uv;
uniform mediump sampler2D u_tex;
uniform mediump float u_alpha;
out mediump vec4 o;
void main() {
    vec4 c = texture(u_tex, v_uv);
    float a = c.a * u_alpha;
    o = vec4(c.rgb * a, a);
}"#;

const PAGE_YUV_FS: &str = r#"#version 300 es
precision mediump float;
in mediump vec2 v_uv;
uniform mediump sampler2D u_tex_y;
uniform mediump sampler2D u_tex_u;
uniform mediump sampler2D u_tex_v;
uniform mediump float u_semiplanar;
uniform mediump vec2 u_y_scale_off;
uniform mediump vec4 u_rgb_coeff;
uniform mediump float u_alpha;
out mediump vec4 o;
void main() {
    float y = (texture(u_tex_y, v_uv).r - u_y_scale_off.y) * u_y_scale_off.x;
    vec2 uv;
    if (u_semiplanar > 0.5) {
        uv = texture(u_tex_u, v_uv).rg - 0.5;
    } else {
        uv = vec2(texture(u_tex_u, v_uv).r, texture(u_tex_v, v_uv).r) - 0.5;
    }
    vec3 rgb = vec3(
        y + u_rgb_coeff.x * uv.y,
        y - u_rgb_coeff.y * uv.x - u_rgb_coeff.z * uv.y,
        y + u_rgb_coeff.w * uv.x
    );
    rgb = clamp(rgb, 0.0, 1.0);
    o = vec4(rgb * u_alpha, u_alpha);
}"#;

/// Draws page pieces into rectangles.
pub struct PageDraw {
    program: glow::Program,
    vao: glow::VertexArray,
    u_rect: Option<glow::UniformLocation>,
    u_screen: Option<glow::UniformLocation>,
    u_tex: Option<glow::UniformLocation>,
    u_alpha: Option<glow::UniformLocation>,
    yuv_prog: glow::Program,
    yuv_u_rect: Option<glow::UniformLocation>,
    yuv_u_screen: Option<glow::UniformLocation>,
    yuv_u_tex_y: Option<glow::UniformLocation>,
    yuv_u_tex_u: Option<glow::UniformLocation>,
    yuv_u_tex_v: Option<glow::UniformLocation>,
    yuv_u_semiplanar: Option<glow::UniformLocation>,
    yuv_u_y_scale_off: Option<glow::UniformLocation>,
    yuv_u_rgb_coeff: Option<glow::UniformLocation>,
    yuv_u_alpha: Option<glow::UniformLocation>,
}

impl PageDraw {
    pub fn new(gl: &Gl) -> PageDraw {
        unsafe {
            let program = compile_program(gl, PAGE_VS, PAGE_FS);
            let yuv_prog = compile_program(gl, PAGE_VS, PAGE_YUV_FS);
            let vao = gl.create_vertex_array().expect("page vao");
            PageDraw {
                u_rect: gl.get_uniform_location(program, "u_rect"),
                u_screen: gl.get_uniform_location(program, "u_screen"),
                u_tex: gl.get_uniform_location(program, "u_tex"),
                u_alpha: gl.get_uniform_location(program, "u_alpha"),
                program,
                yuv_u_rect: gl.get_uniform_location(yuv_prog, "u_rect"),
                yuv_u_screen: gl.get_uniform_location(yuv_prog, "u_screen"),
                yuv_u_tex_y: gl.get_uniform_location(yuv_prog, "u_tex_y"),
                yuv_u_tex_u: gl.get_uniform_location(yuv_prog, "u_tex_u"),
                yuv_u_tex_v: gl.get_uniform_location(yuv_prog, "u_tex_v"),
                yuv_u_semiplanar: gl.get_uniform_location(yuv_prog, "u_semiplanar"),
                yuv_u_y_scale_off: gl.get_uniform_location(yuv_prog, "u_y_scale_off"),
                yuv_u_rgb_coeff: gl.get_uniform_location(yuv_prog, "u_rgb_coeff"),
                yuv_u_alpha: gl.get_uniform_location(yuv_prog, "u_alpha"),
                yuv_prog,
                vao,
            }
        }
    }

    pub fn draw(&mut self, gl: &Gl, screen: (u32, u32), tiles: &[(&PageTile, Rect)], alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);
        unsafe {
            if a >= 0.999 {
                gl.disable(glow::BLEND);
            } else {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
            gl.use_program(Some(self.program));
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);
            gl.uniform_1_i32(self.u_tex.as_ref(), 0);
            gl.uniform_2_f32(self.u_screen.as_ref(), screen.0 as f32, screen.1 as f32);
            gl.uniform_1_f32(self.u_alpha.as_ref(), a);
            for (tile, r) in tiles {
                gl.bind_texture(glow::TEXTURE_2D, Some(tile.0));
                gl.uniform_4_f32(self.u_rect.as_ref(), r.x, r.y, r.w, r.h);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            if a >= 0.999 {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
        }
    }

    /// Draws an 8-bit planar YUV (`NV12` / `I420`) video frame on the GPU with zero CPU conversion.
    pub fn draw_yuv(&mut self, gl: &Gl, screen: (u32, u32), tile: &YuvTile, r: Rect, alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);
        let ((cy, y_off), (rv, gu, gv, bu)) = yuv_matrix_uniforms(tile.color_space, tile.full_range);
        unsafe {
            if a >= 0.999 {
                gl.disable(glow::BLEND);
            } else {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
            gl.use_program(Some(self.yuv_prog));
            gl.bind_vertex_array(Some(self.vao));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tile.y_tex));
            gl.uniform_1_i32(self.yuv_u_tex_y.as_ref(), 0);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(tile.u_tex));
            gl.uniform_1_i32(self.yuv_u_tex_u.as_ref(), 1);
            gl.active_texture(glow::TEXTURE2);
            gl.bind_texture(glow::TEXTURE_2D, Some(tile.v_tex.unwrap_or(tile.u_tex)));
            gl.uniform_1_i32(self.yuv_u_tex_v.as_ref(), 2);
            gl.uniform_1_f32(self.yuv_u_semiplanar.as_ref(), if tile.semiplanar { 1.0 } else { 0.0 });
            gl.uniform_2_f32(self.yuv_u_y_scale_off.as_ref(), cy, y_off);
            gl.uniform_4_f32(self.yuv_u_rgb_coeff.as_ref(), rv, gu, gv, bu);
            gl.uniform_2_f32(self.yuv_u_screen.as_ref(), screen.0 as f32, screen.1 as f32);
            gl.uniform_4_f32(self.yuv_u_rect.as_ref(), r.x, r.y, r.w, r.h);
            gl.uniform_1_f32(self.yuv_u_alpha.as_ref(), a);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.bind_vertex_array(None);
            gl.use_program(None);
            if a >= 0.999 {
                gl.enable(glow::BLEND);
                gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            }
        }
    }
}

unsafe fn compile_program(gl: &Gl, vs_src: &str, fs_src: &str) -> glow::Program {
    unsafe {
        let vs = gl.create_shader(glow::VERTEX_SHADER).expect("vs");
        gl.shader_source(vs, vs_src);
        gl.compile_shader(vs);
        assert!(gl.get_shader_compile_status(vs), "GL VS: {}", gl.get_shader_info_log(vs));

        let fs = gl.create_shader(glow::FRAGMENT_SHADER).expect("fs");
        gl.shader_source(fs, fs_src);
        gl.compile_shader(fs);
        assert!(gl.get_shader_compile_status(fs), "GL FS: {}", gl.get_shader_info_log(fs));

        let prog = gl.create_program().expect("prog");
        gl.attach_shader(prog, vs);
        gl.attach_shader(prog, fs);
        gl.link_program(prog);
        assert!(gl.get_program_link_status(prog), "GL link: {}", gl.get_program_info_log(prog));
        gl.delete_shader(vs);
        gl.delete_shader(fs);
        prog
    }
}
