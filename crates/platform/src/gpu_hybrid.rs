//! Runtime hybrid GPU backend (`wgpu` primary with direct native OpenGL ES 3.0 fallback).
//!
//! Used when `feature = "gl-fallback"` is enabled (Android) so modern Vulkan 1.1+ devices keep
//! full `wgpu` + zero-copy video while legacy Adreno 5xx / non-Vulkan devices drop straight to
//! native FBO-0 GLES 3.0 (`gpu_gl`) with zero `wgpu-hal/gles` offscreen-blit overhead.

use crate::tier::GlassTier;
use crate::{gpu_gl, gpu_wgpu};
use holo_glass_draw::Rect;
use holo_glass_draw::batch::Instance;

pub use gpu_wgpu::{adapter, pipeline, sampler_entry, texture_entry};

pub const MAX_REGIONS: usize = gpu_wgpu::MAX_REGIONS;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Rgba8,
    R8,
}

impl Format {
    #[inline]
    fn wgpu(self) -> gpu_wgpu::Format {
        match self {
            Format::Rgba8 => gpu_wgpu::Format::Rgba8,
            Format::R8 => gpu_wgpu::Format::R8,
        }
    }

    #[inline]
    fn gl(self) -> gpu_gl::Format {
        match self {
            Format::Rgba8 => gpu_gl::Format::Rgba8,
            Format::R8 => gpu_gl::Format::R8,
        }
    }
}

pub enum Gl {
    Wgpu(gpu_wgpu::Gl),
    Gl(gpu_gl::Gl),
}

impl Gl {
    pub fn from_wgpu(gl: gpu_wgpu::Gl) -> Self {
        Self::Wgpu(gl)
    }

    pub fn from_gl(gl: gpu_gl::Gl) -> Self {
        Self::Gl(gl)
    }

    #[inline]
    pub fn as_wgpu(&self) -> Option<&gpu_wgpu::Gl> {
        match self {
            Self::Wgpu(g) => Some(g),
            Self::Gl(_) => None,
        }
    }

    #[inline]
    pub fn as_gl(&self) -> Option<&gpu_gl::Gl> {
        match self {
            Self::Gl(g) => Some(g),
            Self::Wgpu(_) => None,
        }
    }

    pub fn begin_frame(&self) {
        if let Self::Wgpu(g) = self {
            g.begin_frame();
        }
    }

    pub fn finish(&self, target: &wgpu::TextureView, size: (u32, u32)) {
        if let Self::Wgpu(g) = self {
            g.finish(target, size);
        }
    }

    pub fn hole(&self, r: Rect) {
        if let Self::Wgpu(g) = self {
            g.hole(r);
        }
    }

    pub fn set_glass_tier(&self, tier: GlassTier) {
        match self {
            Self::Wgpu(g) => g.set_glass_tier(tier),
            Self::Gl(g) => g.set_glass_tier(tier),
        }
    }

    pub fn glass_tier(&self) -> GlassTier {
        match self {
            Self::Wgpu(g) => g.glass_tier(),
            Self::Gl(g) => g.glass_tier(),
        }
    }

    pub fn smooth_sampler(&self) -> &wgpu::Sampler {
        self.as_wgpu().expect("smooth_sampler requires wgpu backend").smooth_sampler()
    }

    pub fn headless() -> Option<Self> {
        gpu_wgpu::Gl::headless().map(Self::Wgpu)
    }

    pub fn capture(&self, size: (u32, u32)) -> Vec<u8> {
        self.as_wgpu().expect("capture requires wgpu backend").capture(size)
    }

    pub fn capture_checked(&self, size: (u32, u32)) -> Result<Vec<u8>, String> {
        self.as_wgpu().ok_or_else(|| "capture_checked requires wgpu backend".to_string())?.capture_checked(size)
    }
}

pub enum Texture {
    Wgpu(gpu_wgpu::Texture),
    Gl(gpu_gl::Texture),
}

pub fn texture(gl: &Gl, format: Format, size: (u32, u32)) -> Texture {
    match gl {
        Gl::Wgpu(g) => Texture::Wgpu(gpu_wgpu::texture(g, format.wgpu(), size)),
        Gl::Gl(g) => Texture::Gl(gpu_gl::texture(g, format.gl(), size)),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn write(gl: &Gl, t: &Texture, format: Format, x: u32, y: u32, w: u32, h: u32, pixels: &[u8]) {
    match (gl, t) {
        (Gl::Wgpu(g), Texture::Wgpu(tex)) => gpu_wgpu::write(g, tex, format.wgpu(), x, y, w, h, pixels),
        (Gl::Gl(g), Texture::Gl(tex)) => gpu_gl::write(g, tex, format.gl(), x, y, w, h, pixels),
        _ => panic!("mismatched Gl and Texture backend"),
    }
}

pub fn grow(gl: &Gl, t: &mut Texture, format: Format, w: u32, old_h: u32, new_h: u32) -> Result<(), String> {
    match (gl, t) {
        (Gl::Wgpu(g), Texture::Wgpu(tex)) => gpu_wgpu::grow(g, tex, format.wgpu(), w, old_h, new_h),
        (Gl::Gl(g), Texture::Gl(tex)) => gpu_gl::grow(g, tex, format.gl(), w, old_h, new_h),
        _ => Err("mismatched Gl and Texture backend".into()),
    }
}

pub enum RetainedUi {
    Wgpu(gpu_wgpu::RetainedUi),
    Gl(gpu_gl::RetainedUi),
}

pub enum UiPass {
    Wgpu(gpu_wgpu::UiPass),
    Gl(gpu_gl::UiPass),
}

impl UiPass {
    pub fn new(gl: &Gl) -> Self {
        match gl {
            Gl::Wgpu(g) => Self::Wgpu(gpu_wgpu::UiPass::new(g)),
            Gl::Gl(g) => Self::Gl(gpu_gl::UiPass::new(g)),
        }
    }

    pub fn new_retained(gl: &Gl) -> RetainedUi {
        match gl {
            Gl::Wgpu(g) => RetainedUi::Wgpu(gpu_wgpu::UiPass::new_retained(g)),
            Gl::Gl(g) => RetainedUi::Gl(gpu_gl::UiPass::new_retained(g)),
        }
    }

    pub fn destroy_retained(gl: &Gl, r: RetainedUi) {
        match (gl, r) {
            (Gl::Wgpu(g), RetainedUi::Wgpu(ru)) => gpu_wgpu::UiPass::destroy_retained(g, ru),
            (Gl::Gl(g), RetainedUi::Gl(ru)) => gpu_gl::UiPass::destroy_retained(g, ru),
            _ => panic!("mismatched Gl and RetainedUi backend"),
        }
    }

    pub fn upload_retained(&mut self, gl: &Gl, r: &mut RetainedUi, items: &[Instance]) {
        match (self, gl, r) {
            (Self::Wgpu(p), Gl::Wgpu(g), RetainedUi::Wgpu(ru)) => p.upload_retained(g, ru, items),
            (Self::Gl(p), Gl::Gl(g), RetainedUi::Gl(ru)) => p.upload_retained(g, ru, items),
            _ => panic!("mismatched UiPass/Gl/RetainedUi backend"),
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
        match (self, gl, icons, glyphs, r) {
            (Self::Wgpu(p), Gl::Wgpu(g), Texture::Wgpu(i), Texture::Wgpu(glp), RetainedUi::Wgpu(ru)) => {
                p.draw_retained(g, i, glp, ru, screen, offset, scissor, clear_rgba)
            }
            (Self::Gl(p), Gl::Gl(g), Texture::Gl(i), Texture::Gl(glp), RetainedUi::Gl(ru)) => {
                p.draw_retained(g, i, glp, ru, screen, offset, scissor, clear_rgba)
            }
            _ => panic!("mismatched UiPass/Gl/Texture/RetainedUi backend"),
        }
    }

    pub fn draw(&mut self, gl: &Gl, icons: &Texture, glyphs: &Texture, items: &[Instance], screen: (i32, i32), clear: bool) {
        match (self, gl, icons, glyphs) {
            (Self::Wgpu(p), Gl::Wgpu(g), Texture::Wgpu(i), Texture::Wgpu(glp)) => p.draw(g, i, glp, items, screen, clear),
            (Self::Gl(p), Gl::Gl(g), Texture::Gl(i), Texture::Gl(glp)) => p.draw(g, i, glp, items, screen, clear),
            _ => panic!("mismatched UiPass/Gl/Texture backend"),
        }
    }

    pub fn capture_backdrop(&mut self, gl: &Gl, screen: (i32, i32), regions: &[Rect], blur_px: f32) {
        match (self, gl) {
            (Self::Wgpu(p), Gl::Wgpu(g)) => p.capture_backdrop(g, screen, regions, blur_px),
            (Self::Gl(p), Gl::Gl(g)) => p.capture_backdrop(g, screen, regions, blur_px),
            _ => panic!("mismatched UiPass/Gl backend"),
        }
    }

    pub fn capture_overlay(&mut self, gl: &Gl, screen: (i32, i32), region: Rect) {
        match (self, gl) {
            (Self::Wgpu(p), Gl::Wgpu(g)) => p.capture_overlay(g, screen, region),
            (Self::Gl(p), Gl::Gl(g)) => p.capture_overlay(g, screen, region),
            _ => panic!("mismatched UiPass/Gl backend"),
        }
    }
}

pub fn set_glass_tier(gl: &Gl, tier: GlassTier) {
    gl.set_glass_tier(tier);
}

pub fn clear(gl: &Gl, screen: (i32, i32)) {
    match gl {
        Gl::Wgpu(g) => gpu_wgpu::clear(g, screen),
        Gl::Gl(g) => gpu_gl::clear(g, screen),
    }
}

pub fn clear_transparent(gl: &Gl, screen: (i32, i32)) {
    match gl {
        Gl::Wgpu(g) => gpu_wgpu::clear_transparent(g, screen),
        Gl::Gl(g) => gpu_gl::clear_transparent(g, screen),
    }
}

pub fn discard_color(gl: &Gl, screen: (i32, i32)) {
    match gl {
        Gl::Wgpu(g) => gpu_wgpu::discard_color(g, screen),
        Gl::Gl(g) => gpu_gl::discard_color(g, screen),
    }
}

pub fn max_texture_size(gl: &Gl) -> u32 {
    match gl {
        Gl::Wgpu(g) => gpu_wgpu::max_texture_size(g),
        Gl::Gl(g) => gpu_gl::max_texture_size(g),
    }
}

pub enum PageTile {
    Wgpu(gpu_wgpu::PageTile),
    Gl(gpu_gl::PageTile),
}

impl PageTile {
    pub fn from_texture(gl: &Gl, tex: wgpu::Texture) -> Self {
        let g = gl.as_wgpu().expect("from_texture requires wgpu backend");
        Self::Wgpu(gpu_wgpu::PageTile::from_texture(g, tex))
    }

    pub fn is_frame(&self) -> bool {
        match self {
            Self::Wgpu(t) => t.is_frame(),
            Self::Gl(_) => false,
        }
    }

    pub fn texture(&self) -> Option<&wgpu::Texture> {
        match self {
            Self::Wgpu(t) => t.texture(),
            Self::Gl(_) => None,
        }
    }
}

pub fn page_tile(gl: &Gl, w: u32, rows: u32, rgba: &[u8]) -> PageTile {
    match gl {
        Gl::Wgpu(g) => PageTile::Wgpu(gpu_wgpu::page_tile(g, w, rows, rgba)),
        Gl::Gl(g) => PageTile::Gl(gpu_gl::page_tile(g, w, rows, rgba)),
    }
}

pub fn frame_tile(gl: &Gl, w: u32, h: u32) -> PageTile {
    match gl {
        Gl::Wgpu(g) => PageTile::Wgpu(gpu_wgpu::frame_tile(g, w, h)),
        Gl::Gl(g) => PageTile::Gl(gpu_gl::frame_tile(g, w, h)),
    }
}

pub fn write_frame(gl: &Gl, t: &PageTile, w: u32, h: u32, rgba: &[u8]) {
    match (gl, t) {
        (Gl::Wgpu(g), PageTile::Wgpu(tile)) => gpu_wgpu::write_frame(g, tile, w, h, rgba),
        (Gl::Gl(g), PageTile::Gl(tile)) => gpu_gl::write_frame(g, tile, w, h, rgba),
        _ => panic!("mismatched Gl and PageTile backend"),
    }
}

pub fn delete_tile(gl: &Gl, t: PageTile) {
    match (gl, t) {
        (Gl::Wgpu(g), PageTile::Wgpu(tile)) => gpu_wgpu::delete_tile(g, tile),
        (Gl::Gl(g), PageTile::Gl(tile)) => gpu_gl::delete_tile(g, tile),
        _ => panic!("mismatched Gl and PageTile backend"),
    }
}

pub enum YuvTile {
    Gl(gpu_gl::YuvTile),
}

pub fn yuv_tile(gl: &Gl, w: u32, h: u32, uv_w: u32, uv_h: u32, semiplanar: bool) -> Option<YuvTile> {
    match gl {
        Gl::Gl(g) => Some(YuvTile::Gl(gpu_gl::yuv_tile(g, w, h, uv_w, uv_h, semiplanar))),
        Gl::Wgpu(_) => None,
    }
}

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
    match (gl, t) {
        (Gl::Gl(g), YuvTile::Gl(tile)) => gpu_gl::write_yuv_frame(g, tile, y_stride, uv_stride, color_space, full_range, y, u, v),
        _ => panic!("mismatched Gl and YuvTile backend"),
    }
}

pub fn delete_yuv_tile(gl: &Gl, t: YuvTile) {
    match (gl, t) {
        (Gl::Gl(g), YuvTile::Gl(tile)) => gpu_gl::delete_yuv_tile(g, tile),
        _ => panic!("mismatched Gl and YuvTile backend"),
    }
}

pub enum PageDraw {
    Wgpu(gpu_wgpu::PageDraw),
    Gl(gpu_gl::PageDraw),
}

impl PageDraw {
    pub fn new(gl: &Gl) -> Self {
        match gl {
            Gl::Wgpu(g) => Self::Wgpu(gpu_wgpu::PageDraw::new(g)),
            Gl::Gl(g) => Self::Gl(gpu_gl::PageDraw::new(g)),
        }
    }

    pub fn draw(&mut self, gl: &Gl, screen: (u32, u32), tiles: &[(&PageTile, Rect)], alpha: f32) {
        match (self, gl) {
            (Self::Wgpu(p), Gl::Wgpu(g)) => {
                let unwrapped: Vec<(&gpu_wgpu::PageTile, Rect)> = tiles
                    .iter()
                    .filter_map(|(t, r)| match t {
                        PageTile::Wgpu(wt) => Some((wt, *r)),
                        PageTile::Gl(_) => None,
                    })
                    .collect();
                p.draw(g, screen, &unwrapped, alpha);
            }
            (Self::Gl(p), Gl::Gl(g)) => {
                let unwrapped: Vec<(&gpu_gl::PageTile, Rect)> = tiles
                    .iter()
                    .filter_map(|(t, r)| match t {
                        PageTile::Gl(gt) => Some((gt, *r)),
                        PageTile::Wgpu(_) => None,
                    })
                    .collect();
                p.draw(g, screen, &unwrapped, alpha);
            }
            _ => panic!("mismatched PageDraw and Gl backend"),
        }
    }

    pub fn draw_yuv(&mut self, gl: &Gl, screen: (u32, u32), tile: &YuvTile, rect: Rect, alpha: f32) {
        match (self, gl, tile) {
            (Self::Gl(p), Gl::Gl(g), YuvTile::Gl(t)) => p.draw_yuv(g, screen, t, rect, alpha),
            _ => panic!("draw_yuv requires direct GLES3 backend"),
        }
    }
}
