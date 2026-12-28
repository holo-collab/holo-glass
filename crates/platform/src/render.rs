//! The one renderer: every shape, icon and glyph in a single instanced draw call.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::time::{Duration, Instant};

#[derive(Default)]
struct FxHasher(u64);

const FX_SEED: u64 = 0x517c_c1b7_2722_0a95;

impl FxHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(FX_SEED);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            self.add(u64::from_ne_bytes(bytes[..8].try_into().unwrap()));
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            self.add(u64::from(u32::from_ne_bytes(bytes[..4].try_into().unwrap())));
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            self.add(u64::from(u16::from_ne_bytes(bytes[..2].try_into().unwrap())));
            bytes = &bytes[2..];
        }
        if let Some(&b) = bytes.first() {
            self.add(u64::from(b));
        }
    }
    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add(u64::from(i));
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add(i);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add(i as u64);
    }
}

type FxHashMap<K, V> = HashMap<K, V, BuildHasherDefault<FxHasher>>;

#[inline]
fn fx_run_hash(s: &str, size_key: u32, weight: Weight, max_w_bits: u32, spacing_bits: u32) -> u64 {
    let mut h = FxHasher::default();
    s.hash(&mut h);
    h.write_u32(size_key);
    h.write_u8(weight as u8);
    h.write_u32(max_w_bits);
    h.write_u32(spacing_bits);
    h.finish()
}

struct CachedQuad {
    dx: f32,
    dy: f32,
    w: f32,
    h: f32,
    uv: [f32; 4],
}

struct CachedRun {
    text: String,
    size_key: u32,
    weight: Weight,
    max_w_bits: u32,
    spacing_bits: u32,
    width: f32,
    truncated: bool,
    quads: Box<[CachedQuad]>,
    last: u64,
}

const TEXT_RUN_CACHE_MAX: usize = 512;

use holo_glass_draw::atlas::ShelfPacker;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::font::FontSet;

use crate::fonts::{self, Weight};
use crate::gpu::{self, Format, Gl};
use crate::tier::GlassTier;
use holo_glass_draw::slots::SlotPool;
use holo_glass_draw::text::{layout_line_into, measure_line, shorten_keeping_end};
use holo_glass_draw::{Rect, Rgba};

/// One line of writing as drawn this frame (pixels): the words, where they start, the baseline,
/// the size and the laid-out width. Collected only between `text_log_start` and `text_log_stop`
/// (the iPhone test script's "tap by name" reads it); otherwise nothing is kept.
#[derive(Clone, Debug)]
pub struct DrawnText {
    pub text: String,
    pub x: f32,
    pub baseline: f32,
    pub em_px: f32,
    pub width: f32,
    pub max_w: f32,
    pub truncated: bool,
}

thread_local! {
    static TEXT_LOG: std::cell::RefCell<Option<Vec<DrawnText>>> = const { std::cell::RefCell::new(None) };
    /// How many lines were logged when the overlays (sheets, menus, questions) began to be drawn.
    static TEXT_MARK: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The overlays start here: lines logged from now on stand over the page.
pub fn text_log_mark() {
    TEXT_LOG.with(|l| {
        if let Some(v) = l.borrow().as_ref() {
            TEXT_MARK.with(|m| m.set(Some(v.len())));
        }
    });
}

/// Starts (or restarts, emptied) collecting the lines drawn from now on.
pub fn text_log_start() {
    TEXT_LOG.with(|l| *l.borrow_mut() = Some(Vec::new()));
}

/// The lines collected so far; collecting goes on, emptied. Empty when it was never started.
pub fn text_log_take() -> Vec<DrawnText> {
    TEXT_MARK.with(|m| m.set(None));
    TEXT_LOG.with(|l| l.borrow_mut().as_mut().map(std::mem::take).unwrap_or_default())
}

/// Where the overlays began in the lines last taken (None: no overlay pass this frame). Read before `text_log_take`.
pub fn text_log_overlay_from() -> Option<usize> {
    TEXT_MARK.with(|m| m.get())
}

pub fn text_log_stop() {
    TEXT_LOG.with(|l| *l.borrow_mut() = None);
}

/// True when `text_log_start` is active (used to bypass retained scroll caches in automated tests).
pub fn text_log_active() -> bool {
    TEXT_LOG.with(|l| l.borrow().is_some())
}

/// Switches for testing the letter atlas on a real phone. Built in only with the `debug-props`
/// feature (never in a normal build), and only on Android: they are system properties, read once
/// when the renderer is made. `debug.holo.atlas_start` is the starting side of the letter atlas in
/// pixels (256 makes ordinary pages grow it), `debug.holo.atlas_cap` the tallest it may grow, and
/// `debug.holo.atlas_fail` = 1 makes every growth report a failure.
mod debug_props {
    #[derive(Default)]
    pub struct Props {
        pub atlas_start: Option<u32>,
        pub atlas_cap: Option<u32>,
        pub atlas_fail: bool,
    }

    #[cfg(all(feature = "debug-props", target_os = "android"))]
    fn prop(name: &str) -> Option<String> {
        let key = std::ffi::CString::new(name).ok()?;
        let mut buf = [0 as std::os::raw::c_char; 92];
        let n = unsafe { libc::__system_property_get(key.as_ptr(), buf.as_mut_ptr()) };
        if n <= 0 {
            return None;
        }
        let s = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
        Some(s).filter(|s| !s.is_empty())
    }

    #[cfg(all(feature = "debug-props", target_os = "android"))]
    pub fn read() -> Props {
        let num = |n: &str| prop(n).and_then(|v| v.parse::<u32>().ok()).filter(|v| *v >= 64);
        let p = Props { atlas_start: num("debug.holo.atlas_start"), atlas_cap: num("debug.holo.atlas_cap"), atlas_fail: prop("debug.holo.atlas_fail").is_some_and(|v| v == "1") };
        log::warn!("debug props: atlas_start {:?} atlas_cap {:?} atlas_fail {}", p.atlas_start, p.atlas_cap, p.atlas_fail);
        p
    }

    #[cfg(not(all(feature = "debug-props", target_os = "android")))]
    pub fn read() -> Props {
        Props::default()
    }
}

/// Texture sizes, set by each app.
#[derive(Clone, Copy, Debug)]
pub struct RendererConfig {
    /// Picture atlas (icons, thumbnails): its starting size. It grows
    /// taller, up to `image_atlas_max_h`, when asked to hold more.
    pub image_atlas: (u32, u32),
    pub image_atlas_max_h: u32,
    pub glyph_atlas: (u32, u32),
}

impl RendererConfig {
    /// Starts 2048×1024 (about 72 home-size icons) and grows to hold every
    /// app, so no icon is pushed out and drawn grey while scrolling. 4096 is
    /// safe on every OpenGL ES 3 phone.
    pub const LAUNCHER: RendererConfig =
        RendererConfig { image_atlas: (2048, 1024), image_atlas_max_h: 4096, glyph_atlas: (1024, 1024) };
    /// 96 thumbnail slots of 256 px (24 MB); grows to 128 (32 MB) when a
    /// big screen or small tiles need more than 96 at once.
    pub const GALLERY: RendererConfig =
        RendererConfig { image_atlas: (2048, 3072), image_atlas_max_h: 4096, glyph_atlas: (1024, 1024) };
}

#[derive(Clone, Copy)]
struct GlyphSlot {
    uv: [f32; 4],
    w: f32,
    h: f32,
    left: f32,
    top: f32,
    /// The size it was made at (to make it again when the atlas is repacked) and the frame it
    /// was last drawn in.
    px: f32,
    last: u64,
}

/// For tests that draw frames and then read a picture or a log. Letters are made under a time
/// budget per frame, so a fixed count of frames can end with words still waiting on a busy
/// machine. Draws at least `min` frames, then more until `frame` (which draws one frame and says
/// whether the renderer still wants another, `Renderer::wants_redraw`) says no. Fails loudly,
/// naming the test, if it never settles. Returns the number of frames drawn.
#[doc(hidden)]
pub fn settle_frames(min: usize, mut frame: impl FnMut(usize) -> bool) -> usize {
    const EXTRA: usize = 600;
    for n in 0..min + EXTRA {
        let more = frame(n);
        if n + 1 >= min && !more {
            return n + 1;
        }
    }
    let t = std::thread::current();
    panic!("test {}: the renderer still asked for another frame after {} frames", t.name().unwrap_or("?"), min + EXTRA);
}

/// What makes a texture taller; it gives the reason when it cannot.
pub type GrowFn = fn(&Gl, &mut gpu::Texture, Format, u32, u32, u32) -> Result<(), String>;

/// The tallest the letter atlas grows, however much the chip allows.
const GLYPH_ATLAS_MAX_H: u32 = 8192;

/// How full the letter atlas is, for measuring and for tests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphAtlasStats {
    pub size: (u32, u32),
    /// Letters held (not counting spaces).
    pub letters: usize,
    /// The area of the letters' pictures, in pixels, and their share of the atlas (0..1).
    pub used_px: u64,
    pub fill: f32,
}

struct Atlas {
    tex: gpu::Texture,
    format: Format,
    packer: ShelfPacker,
    /// Set when it filled up; it is emptied at the start of the next frame so
    /// nothing already queued this frame points at overwritten pixels.
    full: bool,
}

impl Atlas {
    fn new(gl: &Gl, format: Format, (w, h): (u32, u32)) -> Atlas {
        Atlas { tex: gpu::texture(gl, format, (w, h)), format, packer: ShelfPacker::new(w, h), full: false }
    }

    /// Copy `pixels` in; returns the letter's texel box, or `None` (and marks full).
    fn put(&mut self, gl: &Gl, w: u32, h: u32, pixels: &[u8]) -> Option<[f32; 4]> {
        if self.full {
            return None;
        }
        let Some((x, y)) = self.packer.alloc(w, h) else {
            self.full = true;
            return None;
        };
        gpu::write(gl, &self.tex, self.format, x, y, w, h, pixels);
        // In texels, not fractions: the shader divides by the picture's size, so a taller atlas
        // changes no letter already queued or kept (a page sliding away, a panel closing).
        Some([x as f32, y as f32, (x + w) as f32, (y + h) as f32])
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum GlyphKey {
    Char(char),
    Id(usize, u16),
}

pub struct Renderer {
    pass: gpu::UiPass,
    icons: Atlas,
    /// Icon slots inside `icons`; sized by the first icon drawn.
    icon_slots: Option<SlotPool>,
    /// Current height of the icon atlas (its width stays cfg.image_atlas.0).
    icon_h: u32,
    /// Covers and icons asked about while drawing the frame now, and the frame before: (in the store, not in it).
    icon_asked: (u32, u32),
    icon_asked_last: (u32, u32),
    cfg: RendererConfig,
    glyphs: Atlas,
    glyph_keys: FxHashMap<(GlyphKey, u32, Weight), Option<GlyphSlot>>,
    /// Flat O(1) ASCII glyph slot lookup per `(size_key, weight)` — zero hashing for Latin/digits.
    ascii_glyphs: Vec<((u32, Weight), Box<[Option<Option<GlyphSlot>>; 128]>)>,
    /// Bounded cache of laid-out non-shaping text runs (shifted directly by `(x, baseline)`).
    text_runs: FxHashMap<u64, CachedRun>,
    /// Cached R8 icon masks stored inside the glyph atlas (1 quad per icon instead of hundreds of scanline rects).
    mask_keys: FxHashMap<(u64, u32, u32), [f32; 4]>,
    /// Monotonic counter bumped on every icon/glyph atlas mutation so retained scroll caches stay exact.
    atlas_epoch: u64,
    /// GPU-resident retained UI buffers (slot 0: scrollable body).
    retained: [Option<gpu::RetainedUi>; 2],
    /// The tallest the letter atlas may grow (the chip's limit, or `GLYPH_ATLAS_MAX_H`).
    glyph_max_h: u32,
    /// Makes a texture taller (replaceable so a test can report a failure).
    grower: GrowFn,
    /// Counts frames, to know which letters were drawn lately.
    frame: u64,
    /// The atlas filled up at its tallest last frame: make room before this frame's first letter.
    evict_pending: bool,
    /// One set per weight, loaded the first time that weight is drawn.
    fonts: [Option<FontSet>; 4],
    last_log: Instant,
    redraw: bool,
    /// Time spent this frame rasterising new glyphs and loading font weights.
    pub spent_glyphs: Duration,
    pub spent_fonts: Duration,
    /// Letter drawing allowed per frame; a line needing more waits a frame.
    glyph_budget: Duration,
    /// How far the frosted glass blur reaches, in pixels (set by the drawing code each frame).
    pub frost_radius: f32,
    /// How far right the page being drawn will be moved when the frame is finished (a page
    /// laid out beside the desktop's side panel). A capture draws what is in the batch now, so
    /// it moves that first, and its regions with it: the blurred copy then matches the screen.
    pub page_shift: f32,
    /// `capture_backdrop` already started this frame's drawing.
    captured: bool,
    /// The press on a glass control, set by the drawing code each frame.
    pub press: GlassPress,
    press_rect: Option<[f32; 4]>,
    /// Active glass quality tier (`Full`, `Lite`, or zero-pass `Fake`). Defaults to `Full`.
    pub glass_tier: GlassTier,
    /// Reusable scratch buffer for single-line text layout (avoids per-line heap allocs).
    line_scratch: Vec<(char, f32)>,
}

/// A finger or mouse button held on a small piece of glass: the glass lights up under it (0..1)
/// and grows a little. The drawing code sets this each frame from its springs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GlassPress {
    /// The pointer is down (and has not turned into a drag).
    pub down: bool,
    pub at: (f32, f32),
    /// Press light, 0..1.
    pub value: f32,
    /// Growth, 1.0 = none.
    pub scale: f32,
    /// Only glass up to this tall (screen pixels) takes a press: menus and sheets do not.
    pub max_h: f32,
}

/// The glass shape the pointer is on: the last (topmost) real or flat glass instance that holds
/// the point and is not taller than `max_h`.
pub fn glass_under(items: &[holo_glass_draw::batch::Instance], at: (f32, f32), max_h: f32) -> Option<[f32; 4]> {
    items
        .iter()
        .rev()
        .filter(|i| i.params[3] == holo_glass_draw::batch::KIND_GLASS && !is_lens(i) && i.rect[3] <= max_h)
        .map(|i| i.rect)
        .find(|r| at.0 >= r[0] && at.0 <= r[0] + r[2] && at.1 >= r[1] && at.1 <= r[1] + r[3])
}

/// The items with the pressed glass lit and grown about its middle. `None` when no glass is
/// pressed (nothing is copied then).
pub fn press_patch(items: &[holo_glass_draw::batch::Instance], rect: [f32; 4], press: &GlassPress) -> Option<Vec<holo_glass_draw::batch::Instance>> {
    if press.value <= 0.0005 && (press.scale - 1.0).abs() < 0.0005 {
        return None;
    }
    let same = |r: &[f32; 4]| (0..4).all(|k| (r[k] - rect[k]).abs() < 0.5);
    let at = items.iter().position(|i| i.params[3] == holo_glass_draw::batch::KIND_GLASS && same(&i.rect))?;
    let mut out = items.to_vec();
    let i = &mut out[at];
    i.uv[2] = press.value;
    i.extra[0] = press.at.0 - rect[0];
    i.extra[1] = press.at.1 - rect[1];
    let (cx, cy) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    let (w, h) = (rect[2] * press.scale, rect[3] * press.scale);
    i.rect = [cx - w * 0.5, cy - h * 0.5, w, h];
    Some(out)
}

impl Renderer {
    pub fn new(gl: &Gl, mut cfg: RendererConfig) -> Renderer {
        let debug = debug_props::read();
        if let Some(n) = debug.atlas_start {
            cfg.glyph_atlas = (n, n);
        }
        // The store never grows past what this graphics chip can hold in one picture.
        cfg.image_atlas_max_h = cfg.image_atlas_max_h.min(gpu::max_texture_size(gl)).max(cfg.image_atlas.1);
        Renderer {
            pass: gpu::UiPass::new(gl),
            icons: Atlas::new(gl, Format::Rgba8, cfg.image_atlas),
            glyphs: Atlas::new(gl, Format::R8, cfg.glyph_atlas),
            icon_slots: None,
            icon_h: cfg.image_atlas.1,
            icon_asked: (0, 0),
            icon_asked_last: (0, 0),
            glyph_max_h: debug.atlas_cap.unwrap_or(GLYPH_ATLAS_MAX_H).min(gpu::max_texture_size(gl)).max(cfg.glyph_atlas.1),
            grower: if debug.atlas_fail { |_, _, _, _, _, _| Err("forced by debug.holo.atlas_fail".to_string()) } else { gpu::grow },
            frame: 0,
            evict_pending: false,
            cfg,
            glyph_keys: FxHashMap::default(),
            ascii_glyphs: Vec::with_capacity(8),
            text_runs: FxHashMap::default(),
            mask_keys: FxHashMap::default(),
            atlas_epoch: 1,
            retained: [None, None],
            // Regular is needed by every screen (and for line heights): load it now.
            fonts: [None, Some(fonts::load_weight(Weight::Regular)), None, None],
            last_log: Instant::now() - Duration::from_secs(60),
            redraw: false,
            spent_glyphs: Duration::ZERO,
            spent_fonts: Duration::ZERO,
            glyph_budget: Duration::from_millis(3),
            frost_radius: 22.0,
            page_shift: 0.0,
            captured: false,
            press: GlassPress { scale: 1.0, ..GlassPress::default() },
            press_rect: None,
            glass_tier: GlassTier::Full,
            line_scratch: Vec::new(),
        }
    }

    /// Whether the pointer is on a piece of glass that takes a press, and if so whether it is a
    /// bar (wide: the tab bar, a reader bar) rather than a button.
    pub fn pressed_glass(&self) -> Option<bool> {
        self.press_rect.map(|r| r[2] > r[3] * 3.2)
    }

    /// Returns the old budget, so a caller can lift it for a while.
    pub fn set_glyph_budget(&mut self, budget: Duration) -> Duration {
        std::mem::replace(&mut self.glyph_budget, budget)
    }

    /// Load every font weight now, so none is first loaded mid-movement.
    pub fn load_fonts(&mut self) {
        for w in [Weight::Light, Weight::Regular, Weight::Medium, Weight::Bold] {
            self.font(w);
        }
    }

    /// Call before building each frame: empties any atlas that filled up last frame.
    pub fn begin_frame(&mut self) {
        self.redraw = false;
        self.captured = false;
        self.spent_glyphs = Duration::ZERO;
        self.spent_fonts = Duration::ZERO;
        self.icon_asked_last = std::mem::take(&mut self.icon_asked);
        if let Some(slots) = self.icon_slots.as_mut() {
            slots.begin_frame();
        }
        self.frame += 1;
        // Only at the tallest size: the first letter of this frame makes room (it needs the chip).
        self.evict_pending = self.glyphs.full;
    }

    /// The letter atlas is as tall as it may be and full: keep the letters drawn in the last frame
    /// and as many of the next most recent as fill half the atlas, and pack them again from the top.
    /// The rest are made again when they are next needed.
    fn evict_glyphs(&mut self, gl: &Gl) {
        // Sync recency timestamps from fast caches right before eviction (zero cost on normal frames).
        for &((size_key, weight), ref table) in &self.ascii_glyphs {
            for (ci, entry) in table.iter().enumerate() {
                if let Some(Some(ag)) = entry
                    && let Some(c) = char::from_u32(ci as u32)
                    && let Some(Some(kg)) = self.glyph_keys.get_mut(&(GlyphKey::Char(c), size_key, weight))
                    && ag.last > kg.last
                {
                    kg.last = ag.last;
                }
            }
        }
        for run in self.text_runs.values() {
            for c in run.text.chars() {
                if let Some(Some(kg)) = self.glyph_keys.get_mut(&(GlyphKey::Char(c), run.size_key, run.weight))
                    && run.last > kg.last
                {
                    kg.last = run.last;
                }
            }
        }
        let (w, h) = self.glyphs.packer.size();
        let room = (w as u64 * h as u64) / 2;
        let mut all: Vec<((GlyphKey, u32, Weight), Option<GlyphSlot>)> = self.glyph_keys.drain().collect();
        self.ascii_glyphs.clear();
        self.text_runs.clear();
        self.mask_keys.clear();
        self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        all.sort_by_key(|(_, s)| std::cmp::Reverse(s.map_or(u64::MAX, |g| g.last)));
        self.glyphs.packer.reset();
        self.glyphs.full = false;
        // Blank the picture first: what the old letters left between the new ones would be
        // sampled at the edges of the new letters (faint boxes, cut tails).
        gpu::write(gl, &self.glyphs.tex, Format::R8, 0, 0, w, h, &vec![0u8; w as usize * h as usize]);
        let (mut area, mut kept, total) = (0u64, 0usize, all.len());
        for (key, slot) in all {
            let Some(old) = slot else {
                self.glyph_keys.insert(key, None);
                continue;
            };
            let a = (old.w as u64 + 1) * (old.h as u64 + 1);
            if old.last + 1 < self.frame && area + a > room {
                continue;
            }
            let Some(fonts) = self.fonts[key.2 as usize].as_ref() else { continue };
            let Some(g) = (match key.0 {
                GlyphKey::Char(c) => fonts.raster(c, old.px),
                GlyphKey::Id(fi, gid) => fonts.raster_glyph(fi, gid, old.px),
            }) else {
                continue;
            };
            let Some(uv) = self.glyphs.put(gl, g.w, g.h, &g.coverage) else { continue };
            area += a;
            kept += 1;
            self.glyph_keys.insert(key, Some(GlyphSlot { uv, last: old.last, ..old }));
        }
        self.glyphs.full = false;
        self.evict_pending = false;
        log::info!("glyph atlas full at {w}x{h}: kept {kept} of {total} letters");
    }

    /// True when something was skipped this frame and another frame is needed.
    /// Forget every rasterised glyph; they're drawn again when next used.
    pub fn trim_glyphs(&mut self) {
        self.glyphs.packer.reset();
        self.glyphs.full = false;
        self.glyph_keys = FxHashMap::default();
        self.ascii_glyphs.clear();
        self.text_runs.clear();
        self.mask_keys.clear();
        self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
    }

    /// Monotonic counter incremented whenever the icon or glyph atlas changes.
    pub fn atlas_epoch(&self) -> u64 {
        self.atlas_epoch
    }

    /// Uploads `batch` into a GPU-resident retained UI slot (e.g. scrollable body).
    pub fn retained_upload(&mut self, gl: &Gl, slot: usize, batch: &Batch) {
        let ru = self.retained[slot].get_or_insert_with(|| gpu::UiPass::new_retained(gl));
        let ordered = batch.in_draw_order();
        let items = ordered.as_deref().unwrap_or(batch.instances());
        self.pass.upload_retained(gl, ru, items);
    }

    /// Draws a previously uploaded retained UI slot with a GPU vertex-shader offset and optional scissor.
    #[allow(clippy::too_many_arguments)]
    pub fn retained_draw(
        &mut self,
        gl: &Gl,
        slot: usize,
        screen: (i32, i32),
        offset: (f32, f32),
        scissor: Option<Rect>,
        clear_rgba: Option<[f32; 4]>,
    ) {
        let Some(ru) = self.retained[slot].as_mut() else { return };
        gpu::set_glass_tier(gl, self.glass_tier);
        self.pass.draw_retained(gl, &self.icons.tex, &self.glyphs.tex, ru, screen, offset, scissor, clear_rgba);
        if clear_rgba.is_some() {
            self.captured = true;
        }
    }

    /// Releases a retained GPU UI slot.
    pub fn retained_clear(&mut self, gl: &Gl, slot: usize) {
        if let Some(ru) = self.retained[slot].take() {
            gpu::UiPass::destroy_retained(gl, ru);
        }
    }

    /// Draws an R8 coverage mask cached inside the glyph atlas (padded by 1 transparent texel on
    /// every side so linear filtering never bleeds). Returns `true` if queued as a single glyph quad.
    #[allow(clippy::too_many_arguments)]
    pub fn mask(&mut self, gl: &Gl, batch: &mut Batch, key: u64, w: u32, h: u32, x: f32, y: f32, color: Rgba, build: impl FnOnce() -> Vec<u8>) -> bool {
        if w == 0 || h == 0 {
            return true;
        }
        if self.evict_pending {
            self.evict_glyphs(gl);
        }
        let mk = (key, w, h);
        let uv = if let Some(&uv) = self.mask_keys.get(&mk) {
            uv
        } else {
            let (pw, ph) = (w + 2, h + 2);
            let (aw, _) = self.glyphs.packer.size();
            if pw > aw || ph > self.glyph_max_h {
                return false;
            }
            let src = build();
            if src.len() != (w * h) as usize {
                return false;
            }
            let mut padded = vec![0u8; (pw * ph) as usize];
            for row in 0..h as usize {
                let dst_off = (row + 1) * pw as usize + 1;
                let src_off = row * w as usize;
                padded[dst_off..dst_off + w as usize].copy_from_slice(&src[src_off..src_off + w as usize]);
            }
            let mut raw_uv = self.glyphs.put(gl, pw, ph, &padded);
            while raw_uv.is_none() && self.grow_glyphs(gl) {
                raw_uv = self.glyphs.put(gl, pw, ph, &padded);
            }
            let Some(raw_uv) = raw_uv else {
                self.redraw = true;
                return false;
            };
            let uv = [raw_uv[0] + 1.0, raw_uv[1] + 1.0, raw_uv[2] - 1.0, raw_uv[3] - 1.0];
            self.mask_keys.insert(mk, uv);
            self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
            uv
        };
        batch.glyph(Rect::new(x, y, w as f32, h as f32), uv, color);
        true
    }

    pub fn wants_redraw(&self) -> bool {
        self.redraw
    }

    fn slot_uv(&self, (x, y): (u32, u32), size: u32) -> [f32; 4] {
        let (sw, sh) = (self.cfg.image_atlas.0 as f32, self.icon_h as f32);
        [x as f32 / sw, y as f32 / sh, (x + size) as f32 / sw, (y + size) as f32 / sh]
    }

    /// Where an icon already in the atlas sits, without needing its pixels.
    pub fn icon_uv(&mut self, key: &str) -> Option<[f32; 4]> {
        let Some(slots) = self.icon_slots.as_mut() else {
            self.icon_asked.1 += 1;
            return None;
        };
        let size = slots.slot_size();
        let Some(at) = slots.get(key) else {
            self.icon_asked.1 += 1;
            return None;
        };
        self.icon_asked.0 += 1;
        Some(self.slot_uv(at, size))
    }

    /// Make room for `count` icons of `px` pixels: the atlas grows taller,
    /// copying what's in it, so every icon stays where it is.
    pub fn reserve_icons(&mut self, gl: &Gl, count: usize, px: u32) {
        if px == 0 || self.icon_slots.as_ref().is_some_and(|p| p.slot_size() != px) {
            return;
        }
        let need = SlotPool::height_for(self.cfg.image_atlas.0, count, px).min(self.cfg.image_atlas_max_h);
        if need <= self.icon_h {
            return;
        }
        if let Err(why) = gpu::grow(gl, &mut self.icons.tex, Format::Rgba8, self.cfg.image_atlas.0, self.icon_h, need) {
            log::warn!("icon atlas could not grow ({why}); it stays {}x{}", self.cfg.image_atlas.0, self.icon_h);
            return;
        }
        log::info!("icon atlas grown {}x{} -> {}x{need} for {count} icons", self.cfg.image_atlas.0, self.icon_h, self.cfg.image_atlas.0);
        self.icon_h = need;
        self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        if let Some(p) = self.icon_slots.as_mut() {
            p.grow(need);
        }
    }

    /// Covers and icons the frame now has asked for so far: (in the store, not in it).
    pub fn icons_this_frame(&self) -> (u32, u32) {
        self.icon_asked
    }

    /// The same for the frame before.
    pub fn icons_last_frame(&self) -> (u32, u32) {
        self.icon_asked_last
    }

    /// Grows the store to hold everything the last frame asked for, plus about a row more, as far
    /// as the ceiling allows. True when it got bigger.
    pub fn fit_icons(&mut self, gl: &Gl) -> bool {
        let Some(slots) = self.icon_slots.as_ref() else { return false };
        let px = slots.slot_size();
        let before = self.icon_h;
        let step = self.cfg.image_atlas.0 as usize / (px as usize + 1);
        let asked = (self.icon_asked.0 + self.icon_asked.1).max(self.icon_asked_last.0 + self.icon_asked_last.1) as usize;
        self.reserve_icons(gl, asked + step.max(1), px);
        self.icon_h > before
    }

    /// How many icons the atlas holds now (0 before the first one).
    pub fn icon_capacity(&self) -> usize {
        self.icon_slots.as_ref().map_or(0, SlotPool::capacity)
    }

    /// An icon can go in without pushing another out.
    pub fn icon_room(&self) -> bool {
        self.icon_slots.as_ref().is_none_or(SlotPool::has_free)
    }

    /// Drop an icon whose app changed.
    pub fn forget_icon(&mut self, key: &str) {
        if let Some(slots) = self.icon_slots.as_mut() {
            slots.forget(key);
            self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        }
    }

    /// Put a square icon in a slot (reusing the slot drawn longest ago when
    /// all are taken); returns its uv. `None` when every slot is already
    /// drawn this frame.
    pub fn icon(&mut self, gl: &Gl, key: &str, rgba: &[u8], w: u32, h: u32) -> Option<[f32; 4]> {
        if w != h || rgba.len() != (w * h * 4) as usize {
            log::warn!("icon {key}: not a square RGBA image ({w}x{h})");
            return None;
        }
        if self.icon_slots.as_ref().is_none_or(|p| p.slot_size() != w) {
            let pool = SlotPool::new(self.cfg.image_atlas.0, self.icon_h, w);
            log::info!("icon slots: {} of {w}px", pool.capacity());
            self.icon_slots = Some(pool);
        }
        let slots = self.icon_slots.as_mut()?;
        if let Some(at) = slots.get(key) {
            return Some(self.slot_uv(at, w));
        }
        // Every slot is already drawn this frame. Another frame wouldn't
        // help, so draw a placeholder rather than asking for one.
        let Some((x, y)) = slots.insert(key) else {
            return None;
        };
        gpu::write(gl, &self.icons.tex, Format::Rgba8, x, y, w, h, rgba);
        self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        Some(self.slot_uv((x, y), w))
    }

    fn font(&mut self, weight: Weight) -> &FontSet {
        if self.fonts[weight as usize].is_none() {
            let t = Instant::now();
            self.fonts[weight as usize] = Some(fonts::load_weight(weight));
            self.spent_fonts += t.elapsed();
        }
        self.fonts[weight as usize].as_ref().expect("just loaded")
    }

    /// Width of one line of text, without drawing it.
    pub fn measure(&mut self, s: &str, em_px: f32, max_w: f32, weight: Weight) -> f32 {
        let fonts = self.font(weight);
        let px = fonts.px_for_em(em_px);
        if FontSet::needs_shaping(s) {
            fonts.shape_line(s, px, max_w).width
        } else {
            measure_line(s, px, max_w, fonts)
        }
    }

    /// `start` + `end` on one line no wider than `max_w`; if too long, `start` is cut
    /// with "…" and `end` kept whole.
    pub fn shorten_keeping_end(&mut self, start: &str, end: &str, em_px: f32, max_w: f32, weight: Weight) -> String {
        let fonts = self.font(weight);
        let px = fonts.px_for_em(em_px);
        if FontSet::needs_shaping(start) || FontSet::needs_shaping(end) {
            fonts.shorten_keeping_end_shaped(start, end, px, max_w)
        } else {
            shorten_keeping_end(start, end, px, max_w, fonts)
        }
    }

    /// Width with `spacing_px` added after every glyph but the last.
    pub fn measure_spaced(&mut self, s: &str, em_px: f32, spacing_px: f32, weight: Weight) -> f32 {
        let n = s.chars().count();
        self.measure(s, em_px, f32::MAX, weight) + spacing_px * n.saturating_sub(1) as f32
    }

    /// Height from baseline to the top of capitals-and-ascenders for `em_px`.
    pub fn ascent(&self, em_px: f32) -> f32 {
        let fonts = self.fonts[Weight::Regular as usize].as_ref().expect("loaded in new");
        fonts.ascent(fonts.px_for_em(em_px))
    }

    /// Lay out one line at an Android-style em size and queue its glyphs.
    /// Returns the laid-out width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, gl: &Gl, batch: &mut Batch, s: &str, x: f32, baseline: f32, em_px: f32, max_w: f32, color: Rgba, weight: Weight) -> f32 {
        self.text_spaced(gl, batch, s, x, baseline, em_px, 0.0, max_w, color, weight)
    }

    /// As `text`, with `spacing_px` added after every glyph (letter spacing).
    #[allow(clippy::too_many_arguments)]
    pub fn text_spaced(
        &mut self,
        gl: &Gl,
        batch: &mut Batch,
        s: &str,
        x: f32,
        baseline: f32,
        em_px: f32,
        spacing_px: f32,
        max_w: f32,
        color: Rgba,
        weight: Weight,
    ) -> f32 {
        self.font(weight);
        let fonts = self.fonts[weight as usize].as_ref().expect("loaded above");
        let px = fonts.px_for_em(em_px);
        let size_key = (px * 2.0).round() as u32;
        if FontSet::needs_shaping(s) {
            let line = fonts.shape_line(s, px, max_w);
            let width = line.width;
            TEXT_LOG.with(|l| {
                if let Some(v) = l.borrow_mut().as_mut() {
                    v.push(DrawnText {
                        text: s.to_string(),
                        x,
                        baseline,
                        em_px,
                        width,
                        max_w,
                        truncated: line.truncated,
                    });
                }
            });
            if self.spent_glyphs >= self.glyph_budget
                && line.glyphs.iter().any(|sg| !self.glyph_keys.contains_key(&(GlyphKey::Id(sg.font, sg.id), size_key, weight)))
            {
                self.redraw = true;
                return width;
            }
            if self.evict_pending {
                self.evict_glyphs(gl);
            }
            for sg in &line.glyphs {
                let key = (GlyphKey::Id(sg.font, sg.id), size_key, weight);
                let frame = self.frame;
                let slot = match self.glyph_keys.get_mut(&key) {
                    Some(slot) => {
                        if let Some(g) = slot {
                            g.last = frame;
                        }
                        *slot
                    }
                    None => {
                        let t = Instant::now();
                        let made = self.make_glyph(gl, GlyphKey::Id(sg.font, sg.id), px, weight);
                        self.spent_glyphs += t.elapsed();
                        match made {
                            Some(slot) => {
                                self.glyph_keys.insert(key, slot);
                                slot
                            }
                            None => {
                                self.redraw = true;
                                None
                            }
                        }
                    }
                };
                if let Some(g) = slot {
                    batch.glyph(Rect::new(x + sg.x + g.left, baseline + sg.y + g.top, g.w, g.h), g.uv, color);
                }
            }
            return width;
        }
        let max_w_bits = max_w.to_bits();
        let spacing_bits = spacing_px.to_bits();
        let run_key = fx_run_hash(s, size_key, weight, max_w_bits, spacing_bits);
        let frame = self.frame;
        if !self.evict_pending
            && let Some(run) = self.text_runs.get_mut(&run_key)
            && run.size_key == size_key
            && run.weight == weight
            && run.max_w_bits == max_w_bits
            && run.spacing_bits == spacing_bits
            && run.text == s
        {
            run.last = frame;
            let width = run.width;
            let truncated = run.truncated;
            TEXT_LOG.with(|l| {
                if let Some(v) = l.borrow_mut().as_mut() {
                    v.push(DrawnText {
                        text: s.to_string(),
                        x,
                        baseline,
                        em_px,
                        width,
                        max_w,
                        truncated,
                    });
                }
            });
            for q in run.quads.iter() {
                batch.glyph(Rect::new(x + q.dx, baseline + q.dy, q.w, q.h), q.uv, color);
            }
            return width;
        }
        let (line_w, truncated) = layout_line_into(s, px, max_w, fonts, &mut self.line_scratch);
        let width = line_w + spacing_px * self.line_scratch.len().saturating_sub(1) as f32;
        TEXT_LOG.with(|l| {
            if let Some(v) = l.borrow_mut().as_mut() {
                v.push(DrawnText {
                    text: s.to_string(),
                    x,
                    baseline,
                    em_px,
                    width,
                    max_w,
                    truncated,
                });
            }
        });
        // Out of time this frame and this line needs new letters: next frame.
        if self.spent_glyphs >= self.glyph_budget
            && self.line_scratch.iter().any(|&(c, _)| !self.glyph_keys.contains_key(&(GlyphKey::Char(c), size_key, weight)))
        {
            self.redraw = true;
            return width;
        }
        if self.evict_pending {
            self.evict_glyphs(gl);
        }
        let scratch = std::mem::take(&mut self.line_scratch);
        let mut quads: Vec<CachedQuad> = Vec::with_capacity(scratch.len());
        let mut all_cached = true;
        let ascii_idx = self.ascii_glyphs.iter().position(|(k, _)| *k == (size_key, weight)).unwrap_or_else(|| {
            let idx = self.ascii_glyphs.len();
            self.ascii_glyphs.push(((size_key, weight), Box::new([None; 128])));
            idx
        });
        for (n, &(c, gx)) in scratch.iter().enumerate() {
            let slot = if (c as u32) < 128
                && let Some(cached) = self.ascii_glyphs[ascii_idx].1[c as usize]
            {
                if let Some(mut g) = cached {
                    g.last = frame;
                    self.ascii_glyphs[ascii_idx].1[c as usize] = Some(Some(g));
                    Some(g)
                } else {
                    None
                }
            } else {
                let key = (GlyphKey::Char(c), size_key, weight);
                let resolved = match self.glyph_keys.get_mut(&key) {
                    Some(slot) => {
                        if let Some(g) = slot {
                            g.last = frame;
                        }
                        *slot
                    }
                    None => {
                        let t = Instant::now();
                        let made = self.make_glyph(gl, GlyphKey::Char(c), px, weight);
                        self.spent_glyphs += t.elapsed();
                        match made {
                            Some(slot) => {
                                self.glyph_keys.insert(key, slot);
                                slot
                            }
                            None => {
                                self.redraw = true;
                                all_cached = false;
                                None
                            }
                        }
                    }
                };
                if (c as u32) < 128 && (all_cached || resolved.is_some()) {
                    self.ascii_glyphs[ascii_idx].1[c as usize] = Some(resolved);
                }
                resolved
            };
            if let Some(g) = slot {
                let gx = gx + n as f32 * spacing_px;
                let dx = gx + g.left;
                let dy = g.top;
                batch.glyph(Rect::new(x + dx, baseline + dy, g.w, g.h), g.uv, color);
                if all_cached {
                    quads.push(CachedQuad { dx, dy, w: g.w, h: g.h, uv: g.uv });
                }
            }
        }
        if all_cached && !scratch.is_empty() && s.len() <= 160 {
            if self.text_runs.len() >= TEXT_RUN_CACHE_MAX {
                let mut ages: Vec<u64> = self.text_runs.values().map(|r| r.last).collect();
                ages.sort_unstable();
                let cutoff = ages[ages.len() / 2];
                self.text_runs.retain(|_, r| r.last >= cutoff);
            }
            self.text_runs.insert(
                run_key,
                CachedRun {
                    text: s.to_string(),
                    size_key,
                    weight,
                    max_w_bits,
                    spacing_bits,
                    width,
                    truncated,
                    quads: quads.into_boxed_slice(),
                    last: frame,
                },
            );
        }
        self.line_scratch = scratch;
        width
    }

    /// A letter's picture in the atlas. `Some(None)` is a letter with nothing to draw (a space, or
    /// one too big for the atlas); `None` is no room even at the tallest size (this frame only: the
    /// next frame's first letter makes room).
    fn make_glyph(&mut self, gl: &Gl, gk: GlyphKey, px: f32, weight: Weight) -> Option<Option<GlyphSlot>> {
        let fonts = self.fonts[weight as usize].as_ref().expect("loaded above");
        let Some(g) = (match gk {
            GlyphKey::Char(c) => fonts.raster(c, px),
            GlyphKey::Id(fi, gid) => fonts.raster_glyph(fi, gid, px),
        }) else {
            return Some(None);
        };
        let (aw, _) = self.glyphs.packer.size();
        if g.w > aw || g.h > self.glyph_max_h {
            return Some(None);
        }
        let mut uv = self.glyphs.put(gl, g.w, g.h, &g.coverage);
        while uv.is_none() && self.grow_glyphs(gl) {
            uv = self.glyphs.put(gl, g.w, g.h, &g.coverage);
        }
        if uv.is_some() {
            self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        }
        uv.map(|uv| Some(GlyphSlot { uv, w: g.w as f32, h: g.h as f32, left: g.left, top: g.top, px, last: self.frame }))
    }

    /// The letter atlas is full and may still grow: twice as tall (up to its limit), what it holds
    /// kept where it is. Letters point at texels, so none already queued, remembered or held by a page
    /// that is sliding away needs touching.
    fn grow_glyphs(&mut self, gl: &Gl) -> bool {
        let (w, old_h) = self.glyphs.packer.size();
        if old_h >= self.glyph_max_h {
            return false;
        }
        let new_h = (old_h * 2).min(self.glyph_max_h);
        if let Err(why) = (self.grower)(gl, &mut self.glyphs.tex, Format::R8, w, old_h, new_h) {
            // The old texture is untouched: stay at this size for good, and repack in place when it fills
            // (the same path as at the tallest size), so no letter is ever drawn from a blank picture.
            log::warn!("glyph atlas could not grow {w}x{old_h} -> {w}x{new_h} ({why}); it stays {w}x{old_h} and repacks in place");
            self.glyph_max_h = old_h;
            return false;
        }
        self.glyphs.packer.grow(new_h);
        self.glyphs.full = false;
        self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
        log::info!("glyph atlas grown {w}x{old_h} -> {w}x{new_h}");
        true
    }

    /// How full the letter atlas is.
    pub fn glyph_atlas_stats(&self) -> GlyphAtlasStats {
        let size = self.glyphs.packer.size();
        let (mut used, mut n) = (0u64, 0usize);
        for g in self.glyph_keys.values().flatten() {
            used += g.w as u64 * g.h as u64;
            n += 1;
        }
        GlyphAtlasStats { size, letters: n, used_px: used, fill: used as f32 / (size.0 as f32 * size.1 as f32) }
    }

    /// Tests only: how the letter atlas is made taller (a double that reports a failure).
    pub fn set_atlas_grower(&mut self, f: GrowFn) {
        self.grower = f;
    }

    /// Tests only: the tallest the letter atlas may grow.
    pub fn set_glyph_atlas_max_h(&mut self, h: u32) {
        self.glyph_max_h = h.max(self.glyphs.packer.size().1);
    }

    pub fn draw(&mut self, gl: &Gl, batch: &Batch, screen: (i32, i32)) {
        // After a capture the frame is already under way: draw over it.
        self.draw_layer(gl, batch, screen, !self.captured);
    }

    /// Frosted glass: draws what is in `batch` so far, keeps a blurred copy of the strips
    /// `regions` cover, and empties `batch`. `Batch::frost` shapes drawn after this show that
    /// copy under their tint. Call it after the content and before the bars; the next
    /// `draw` carries on over what is already drawn. Never called when glass is off.
    pub fn capture_backdrop(&mut self, gl: &Gl, batch: &mut Batch, screen: (i32, i32), regions: &[Rect]) {
        batch.shift_x(0, self.page_shift);
        self.draw_layer(gl, batch, screen, !self.captured);
        self.captured = true;
        batch.clear();
        if self.glass_tier == GlassTier::Fake {
            return;
        }
        gpu::set_glass_tier(gl, self.glass_tier);
        let moved: Vec<Rect> = regions.iter().map(|r| Rect::new(r.x + self.page_shift, r.y, r.w, r.h)).collect();
        self.pass.capture_backdrop(gl, screen, &moved, self.frost_radius);
    }

    /// As `capture_backdrop`, for a screen whose content was already drawn straight to the
    /// frame (the reader's pages): what is there is kept, not cleared.
    pub fn capture_backdrop_over(&mut self, gl: &Gl, batch: &mut Batch, screen: (i32, i32), regions: &[Rect]) {
        batch.shift_x(0, self.page_shift);
        self.draw_layer(gl, batch, screen, false);
        self.captured = true;
        batch.clear();
        if self.glass_tier == GlassTier::Fake {
            return;
        }
        gpu::set_glass_tier(gl, self.glass_tier);
        let moved: Vec<Rect> = regions.iter().map(|r| Rect::new(r.x + self.page_shift, r.y, r.w, r.h)).collect();
        self.pass.capture_backdrop(gl, screen, &moved, self.frost_radius);
    }

    /// `clear: false` draws over what's already there (the gallery's photo).
    ///
    /// Glass: when the batch holds frosted or real glass, everything before the first piece is
    /// drawn, then the strips of the screen the glass covers are copied and blurred once (one
    /// shared capture for all the glass on screen), then the rest is drawn over. Nothing is
    /// captured when there is no glass, which is how glass off costs nothing.
    pub fn draw_layer(&mut self, gl: &Gl, batch: &Batch, screen: (i32, i32), clear: bool) {
        gpu::set_glass_tier(gl, self.glass_tier);
        // Lenses and what goes over them are painted after the whole page, before its controls.
        let ordered = batch.in_draw_order();
        let items = ordered.as_deref().unwrap_or(batch.instances());
        // The pointer's glass is found when it goes down and kept until its light has faded.
        if self.press.down && self.press_rect.is_none() {
            self.press_rect = glass_under(items, self.press.at, self.press.max_h);
        } else if !self.press.down && self.press.value <= 0.0005 && (self.press.scale - 1.0).abs() < 0.0005 {
            self.press_rect = None;
        }
        let patched = self.press_rect.and_then(|r| press_patch(items, r, &self.press));
        let items = patched.as_deref().unwrap_or(items);
        if self.glass_tier == GlassTier::Fake {
            let fake = rewrite_fake_glass(items);
            let items = fake.as_deref().unwrap_or(items);
            self.pass.draw(gl, &self.icons.tex, &self.glyphs.tex, items, screen, clear);
            if !items.is_empty() && self.last_log.elapsed() >= Duration::from_secs(5) {
                log::info!("draw calls: 1, instances: {} (glass=fast)", items.len());
                self.last_log = Instant::now();
            }
            return;
        }
        let tier = self.glass_tier;
        let allow_overlay_recapture = tier == GlassTier::Full;
        let promoted = if self.captured { None } else { promote_solid_glass(items, screen) };
        let items = promoted.as_deref().unwrap_or(items);
        let first = if self.captured {
            if allow_overlay_recapture {
                items.iter().position(is_overlay_lens)
            } else {
                None
            }
        } else {
            items.iter().position(|i| needs_backdrop_for(i, tier))
        };
        if first.is_none() {
            self.pass.draw(gl, &self.icons.tex, &self.glyphs.tex, items, screen, clear);
        } else if self.captured {
            let flush = |pass: &mut gpu::UiPass, slice: &[holo_glass_draw::batch::Instance], drawn: &mut bool| {
                let do_clear = clear && !*drawn;
                if !slice.is_empty() || do_clear {
                    pass.draw(gl, &self.icons.tex, &self.glyphs.tex, slice, screen, do_clear);
                    *drawn = true;
                }
            };
            let mut cur = 0usize;
            let mut drawn_any = false;
            while cur < items.len() {
                let Some(rel_k) = items[cur..].iter().position(is_overlay_lens) else {
                    flush(&mut self.pass, &items[cur..], &mut drawn_any);
                    break;
                };
                flush(&mut self.pass, &items[cur..cur + rel_k], &mut drawn_any);
                cur += rel_k;
                let end = cur + 1;
                let regions = glass_strips(&items[cur..end], screen);
                self.pass.capture_backdrop(gl, screen, &regions, self.frost_radius);
                flush(&mut self.pass, &items[cur..end], &mut drawn_any);
                cur = end;
            }
        } else {
            let flush = |pass: &mut gpu::UiPass, slice: &[holo_glass_draw::batch::Instance], drawn: &mut bool| {
                let do_clear = clear && !*drawn;
                if !slice.is_empty() || do_clear {
                    pass.draw(gl, &self.icons.tex, &self.glyphs.tex, slice, screen, do_clear);
                    *drawn = true;
                }
            };
            let mut cur = 0usize;
            let mut drawn_any = false;
            while cur < items.len() {
                let Some(rel_k) = items[cur..].iter().position(|i| needs_backdrop_for(i, tier)) else {
                    flush(&mut self.pass, &items[cur..], &mut drawn_any);
                    break;
                };
                flush(&mut self.pass, &items[cur..cur + rel_k], &mut drawn_any);
                cur += rel_k;
                if allow_overlay_recapture && is_overlay_lens(&items[cur]) {
                    let end = cur + 1;
                    let regions = glass_strips(&items[cur..end], screen);
                    self.pass.capture_backdrop(gl, screen, &regions, self.frost_radius);
                    flush(&mut self.pass, &items[cur..end], &mut drawn_any);
                    cur = end;
                    continue;
                }
                let stop_on_real = !(is_real_glass(&items[cur]) && !is_lens(&items[cur]));
                let next_g = if stop_on_real {
                    let frost_r = items[cur].rect;
                    items[cur + 1..].iter().position(|i| {
                        is_real_glass(i) && !is_lens(i) && rects_overlap(frost_r, i.rect)
                    }).map(|n| n + cur + 1)
                } else {
                    None
                };
                let next_ov = if allow_overlay_recapture {
                    items[cur + 1..].iter().position(is_overlay_lens).map(|n| {
                        let o = n + cur + 1;
                        if o > cur + 1 && is_glow(&items[o - 1]) { o - 1 } else { o }
                    })
                } else {
                    None
                };
                let end = match (next_g, next_ov) {
                    (Some(g), Some(o)) => g.min(o),
                    (a, b) => a.or(b).unwrap_or(items.len()),
                };
                let regions = glass_strips(&items[cur..end], screen);
                self.pass.capture_backdrop(gl, screen, &regions, self.frost_radius);
                flush(&mut self.pass, &items[cur..end], &mut drawn_any);
                cur = end;
            }
            self.captured = true;
        }
        if items.is_empty() {
            return;
        }
        if self.last_log.elapsed() >= Duration::from_secs(5) {
            log::info!("draw calls: 1, instances: {}", items.len());
            self.last_log = Instant::now();
        }
    }
}

/// The strips of the screen glass shapes cover, as few as possible (at most four): shapes whose
/// rows overlap share a strip, then the closest are joined until four are left. A shape's
/// shadow is not glass and needs no strip.
pub fn glass_strips(items: &[holo_glass_draw::batch::Instance], screen: (i32, i32)) -> Vec<Rect> {
    let mut strips: Vec<Rect> = Vec::new();
    for i in items.iter().filter(|i| needs_backdrop(i)) {
        let r = Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]);
        if r.x + r.w <= 0.0 || r.y + r.h <= 0.0 || r.x >= screen.0 as f32 || r.y >= screen.1 as f32 {
            continue;
        }
        match strips.iter_mut().find(|s| r.y < s.y + s.h && s.y < r.y + r.h) {
            Some(s) => *s = union(*s, r),
            None => strips.push(r),
        }
    }
    // Rows that grew together may now overlap: join until none do, then down to four.
    loop {
        let mut joined = false;
        'scan: for a in 0..strips.len() {
            for b in a + 1..strips.len() {
                if strips[a].y < strips[b].y + strips[b].h && strips[b].y < strips[a].y + strips[a].h {
                    let u = union(strips[a], strips[b]);
                    strips[a] = u;
                    strips.remove(b);
                    joined = true;
                    break 'scan;
                }
            }
        }
        if !joined {
            break;
        }
    }
    strips.sort_by(|a, b| a.y.total_cmp(&b.y));
    while strips.len() > crate::gpu::MAX_REGIONS {
        // Join the two neighbours with the smallest gap.
        let at = (0..strips.len() - 1).min_by(|&a, &b| gap(strips[a], strips[a + 1]).total_cmp(&gap(strips[b], strips[b + 1]))).unwrap_or(0);
        let u = union(strips[at], strips[at + 1]);
        strips[at] = u;
        strips.remove(at + 1);
    }
    strips
}

/// A glass lens (a control's thumb or knob; see `Batch::glass_lens`).
pub fn is_lens(i: &holo_glass_draw::batch::Instance) -> bool {
    i.params[3] == holo_glass_draw::batch::KIND_GLASS && i.params[2] > 0.5
}

/// A lifted navbar liquid-glass overlay lens (needs a recapture right after bar + icons).
pub fn is_overlay_lens(i: &holo_glass_draw::batch::Instance) -> bool {
    i.params[3] == holo_glass_draw::batch::KIND_GLASS && i.params[2] > 2.5
}

fn is_glow(i: &holo_glass_draw::batch::Instance) -> bool {
    i.params[3] == holo_glass_draw::batch::KIND_SHAPE && i.params[2] > 0.0
}

/// Real glass that is not the flat kind: it takes a capture of the page behind it.
pub fn is_real_glass(i: &holo_glass_draw::batch::Instance) -> bool {
    i.params[3] == holo_glass_draw::batch::KIND_GLASS && i.extra[2] < 0.5
}

/// Whether a shape shows the blurred page behind it (frost, or real glass that is not the flat
/// kind). Flat glass (glass off, over a picture) needs no capture.
pub fn needs_backdrop(i: &holo_glass_draw::batch::Instance) -> bool {
    use holo_glass_draw::batch::{KIND_FROST, KIND_GLASS};
    i.params[3] == KIND_FROST || (i.params[3] == KIND_GLASS && i.extra[2] < 0.5)
}

/// Like `needs_backdrop`, but treats `GlassTier::Lite` overlay lenses as self-contained
/// translucent specular droplets (no texture read, no redundant backdrop capture).
fn needs_backdrop_for(i: &holo_glass_draw::batch::Instance, tier: GlassTier) -> bool {
    if tier == GlassTier::Lite && is_overlay_lens(i) {
        return false;
    }
    needs_backdrop(i)
}

fn rects_overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}

fn rect_contains(outer: [f32; 4], inner: [f32; 4]) -> bool {
    outer[0] <= inner[0] + 0.5
        && outer[1] <= inner[1] + 0.5
        && outer[0] + outer[2] >= inner[0] + inner[2] - 0.5
        && outer[1] + outer[3] >= inner[1] + inner[3] - 0.5
}

fn is_opaque_flat_rect(i: &holo_glass_draw::batch::Instance) -> bool {
    i.params[3] == holo_glass_draw::batch::KIND_SHAPE
        && i.params[0] <= 0.0
        && i.params[1] <= 0.0
        && i.params[2] <= 0.0
        && i.uv[0] <= 0.5
        && i.extra[3] <= 0.5
        && i.color[3] >= 0.999
}

/// Converts every backdrop-dependent glass/frost instance into a zero-pass translucent specular
/// surface (`UiGlassFlat` with `extra.z = 2.0`, or analytical `fade_y` shape for header washes).
/// Keeps the full Liquid Glass specular rim, light-theme return edge, vertical sheen, and press
/// glow with zero offscreen captures and zero blurs.
fn rewrite_fake_glass(items: &[holo_glass_draw::batch::Instance]) -> Option<Vec<holo_glass_draw::batch::Instance>> {
    use holo_glass_draw::batch::{KIND_FROST, KIND_GLASS, KIND_SHAPE};
    if !items.iter().any(needs_backdrop) {
        return None;
    }
    let mut out = items.to_vec();
    for it in &mut out {
        if it.params[3] == KIND_FROST {
            let wash = it.color[3];
            let (pr, pg, pb) = if wash > 0.0001 {
                (it.color[0] / wash, it.color[1] / wash, it.color[2] / wash)
            } else {
                (it.color[0], it.color[1], it.color[2])
            };
            if it.extra[1] > 0.0 {
                let a = (wash * 0.86).clamp(0.45, 0.90);
                it.color = [pr * a, pg * a, pb * a, a];
                it.uv = [1.0, 1.0, 0.0, 0.0];
                it.params = [0.0, 0.0, 0.0, KIND_SHAPE];
                it.extra = [0.0; 4];
            } else {
                let a = wash.clamp(0.76, 0.92);
                it.color = [pr * a, pg * a, pb * a, a];
                it.uv = [0.0; 4];
                it.params = [it.params[0], 0.0, 0.0, KIND_SHAPE];
                it.extra = [0.0; 4];
            }
        } else if it.params[3] == KIND_GLASS && it.extra[2] < 0.5 {
            let overlay = it.params[2] > 2.5;
            let mark = it.params[2] > 1.5 && !overlay;
            let lens = it.params[2] > 0.5;
            let dark = it.uv[3] > 0.5;
            let mat = it.uv[1].clamp(0.0, 1.0);
            if overlay {
                let vis = it.uv[2].clamp(0.0, 1.0);
                let a = (0.16 * mat * vis).clamp(0.0, 0.24);
                it.color[3] = a;
                it.uv[2] = 0.0;
                it.params[2] = 0.0;
                it.extra[2] = 2.0;
            } else if mark {
                let shift = it.extra[0];
                let rest_a = it.extra[1];
                let vis = it.uv[2].clamp(0.0, 1.0);
                it.color = [
                    it.color[0] * (1.0 - shift),
                    it.color[1] * (1.0 - shift),
                    it.color[2] * (1.0 - shift),
                    (rest_a * vis).clamp(0.0, 0.95),
                ];
                it.uv[1] = 1.0;
                it.uv[2] = 0.0;
                it.params[2] = 0.0;
                it.extra[2] = 2.0;
            } else if lens {
                let min_a = if dark { 0.42 } else { 0.78 };
                it.color[3] = (it.color[3].max(min_a) * mat).clamp(0.0, 0.96);
                it.params[2] = 0.0;
                it.extra[2] = 2.0;
            } else {
                let dens = it.extra[3].max(0.01);
                let big = (it.rect[3] / dens) >= 48.0;
                let (rgb, base_a) = if dark {
                    ([0.11, 0.11, 0.125], if big { 0.88 } else { 0.90 })
                } else {
                    ([0.97, 0.97, 0.985], if big { 0.90 } else { 0.92 })
                };
                it.color = [rgb[0], rgb[1], rgb[2], (base_a * mat).clamp(0.0, 0.96)];
                it.params[2] = 0.0;
                it.extra[2] = 2.0;
            }
        }
    }
    Some(out)
}

/// If a resting glass control (`!is_lens && !is_overlay_lens && extra.z < 0.5`) sits strictly
/// inside an opaque flat background rect with no non-shadow items drawn over that rect inside
/// the control's visible screen bounds, its blurred & refracted backdrop is mathematically that
/// single uniform colour. Promoting it to pixel-exact `glass_flat` eliminates the entire backdrop
/// capture strip and texture fetches for solid-backed headers, switches, and chips on every screen.
fn promote_solid_glass(items: &[holo_glass_draw::batch::Instance], screen: (i32, i32)) -> Option<Vec<holo_glass_draw::batch::Instance>> {
    let (sw, sh) = (screen.0.max(1) as f32, screen.1.max(1) as f32);
    let mut out: Option<Vec<holo_glass_draw::batch::Instance>> = None;
    for (idx, it) in items.iter().enumerate() {
        if !is_real_glass(it) || is_lens(it) || is_overlay_lens(it) {
            continue;
        }
        let g = it.rect;
        // Clip to the visible screen: horizontally scrolled chips overhanging a screen edge
        // still only sample the opaque solid background inside the viewport.
        let gx0 = g[0].max(0.0);
        let gy0 = g[1].max(0.0);
        let gx1 = (g[0] + g[2]).min(sw);
        let gy1 = (g[1] + g[3]).min(sh);
        if gx1 <= gx0 || gy1 <= gy0 {
            continue;
        }
        let vis = [gx0, gy0, gx1 - gx0, gy1 - gy0];
        let mut solid_bg: Option<[f32; 3]> = None;
        for prev in items[..idx].iter().rev() {
            if is_opaque_flat_rect(prev) && rect_contains(prev.rect, vis) {
                solid_bg = Some([prev.color[0], prev.color[1], prev.color[2]]);
                break;
            }
            if is_glow(prev) || prev.color[3] <= 0.001 {
                continue;
            }
            if rects_overlap(prev.rect, vis) {
                break;
            }
        }
        let Some(u) = solid_bg else { continue };
        let dens = it.extra[3].max(0.01);
        let mat = it.uv[1];
        let h_dp = g[3] / dens;
        let big = (h_dp / 200.0).clamp(0.0, 1.0);
        let t_big = ((h_dp - 100.0) / 60.0).clamp(0.0, 1.0);
        let bigx = t_big * t_big * (3.0 - 2.0 * t_big);
        let fx = bigx.max((-it.extra[2]).max(0.0));
        let l = u[0] * 0.299 + u[1] * 0.587 + u[2] * 0.114;
        let g_sat = 1.0 + 0.35 * holo_glass_draw::glass::K;
        let u_sat = [
            l + (u[0] - l) * g_sat,
            l + (u[1] - l) * g_sat,
            l + (u[2] - l) * g_sat,
        ];
        let base_tint = (it.color[3] * (1.0 + 0.7 * big)).min(0.8);
        let share = bigx.max(0.55 * fx);
        let tint_k = base_tint + (0.88 - base_tint) * share;
        let k = tint_k * mat;
        let buf = out.get_or_insert_with(|| items.to_vec());
        let dst = &mut buf[idx];
        dst.color = [
            u_sat[0] + (it.color[0] - u_sat[0]) * k,
            u_sat[1] + (it.color[1] - u_sat[1]) * k,
            u_sat[2] + (it.color[2] - u_sat[2]) * k,
            1.0,
        ];
        dst.extra[2] = 1.0;
    }
    out
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

fn gap(a: Rect, b: Rect) -> f32 {
    (b.y - (a.y + a.h)).max(0.0)
}

#[cfg(test)]
mod press_tests {
    use super::*;
    use holo_glass_draw::batch::{Batch, KIND_GLASS};
    use holo_glass_draw::glass::Live;

    fn glass_batch() -> Batch {
        let mut b = Batch::new();
        b.rect(Rect::new(0.0, 0.0, 400.0, 800.0), holo_glass_draw::Rgba::hex(0x101010), 0.0);
        b.glass(Rect::new(20.0, 20.0, 120.0, 60.0), 30.0, [0.1, 0.1, 0.1, 0.5], true, 1.0, Live::default());
        b.glass(Rect::new(20.0, 600.0, 360.0, 300.0), 30.0, [0.1, 0.1, 0.1, 0.5], true, 1.0, Live::default());
        b
    }

    #[test]
    fn the_pointer_finds_small_glass_and_not_a_big_menu() {
        let b = glass_batch();
        assert_eq!(glass_under(b.instances(), (50.0, 40.0), 200.0), Some([20.0, 20.0, 120.0, 60.0]));
        assert_eq!(glass_under(b.instances(), (50.0, 700.0), 200.0), None, "a menu is taller than a button");
        assert_eq!(glass_under(b.instances(), (300.0, 400.0), 200.0), None, "the page is not glass");
    }

    #[test]
    fn a_press_lights_and_grows_only_the_pressed_glass() {
        let b = glass_batch();
        let rect = [20.0, 20.0, 120.0, 60.0];
        let press = GlassPress { down: true, at: (50.0, 40.0), value: 0.8, scale: 1.027, max_h: 200.0 };
        let out = press_patch(b.instances(), rect, &press).unwrap();
        let (old, new) = (&b.instances()[1], &out[1]);
        assert_eq!(new.params[3], KIND_GLASS);
        assert!((new.uv[2] - 0.8).abs() < 1e-6 && (new.extra[0] - 30.0).abs() < 1e-4 && (new.extra[1] - 20.0).abs() < 1e-4);
        assert!((new.rect[2] / old.rect[2] - 1.027).abs() < 1e-4);
        // Grown about its middle.
        assert!(((new.rect[0] + new.rect[2] * 0.5) - 80.0).abs() < 1e-3);
        assert_eq!(out[2], b.instances()[2]);
        assert_eq!(out[0], b.instances()[0]);
    }

    #[test]
    fn at_rest_nothing_is_copied() {
        let b = glass_batch();
        let press = GlassPress { scale: 1.0, ..GlassPress::default() };
        assert!(press_patch(b.instances(), [20.0, 20.0, 120.0, 60.0], &press).is_none());
    }
}

#[cfg(all(test, feature = "wgpu"))]
mod text_log_tests {
    use super::*;

    #[test]
    fn a_normal_run_records_no_words_and_a_logged_run_records_them_with_their_places() {
        let Some(gl) = Gl::headless() else { return eprintln!("no graphics card: skipped") };
        let mut r = Renderer::new(&gl, RendererConfig::LAUNCHER);
        r.load_fonts();
        let mut b = Batch::new();
        text_log_stop();
        r.text(&gl, &mut b, "Library", 10.0, 40.0, 16.0, 300.0, Rgba::hex(0xffffff), Weight::Regular);
        assert!(text_log_take().is_empty(), "nothing is kept unless asked");
        text_log_start();
        let w = r.text(&gl, &mut b, "Library", 10.0, 40.0, 16.0, 300.0, Rgba::hex(0xffffff), Weight::Regular);
        text_log_mark();
        r.text(&gl, &mut b, "Sheet", 10.0, 80.0, 16.0, 300.0, Rgba::hex(0xffffff), Weight::Regular);
        assert_eq!(text_log_overlay_from(), Some(1), "lines after the mark are the overlay's");
        let got = text_log_take();
        assert_eq!(got.len(), 2);
        assert_eq!(text_log_overlay_from(), None);
        assert_eq!((got[0].text.as_str(), got[0].x, got[0].baseline, got[0].width), ("Library", 10.0, 40.0, w));
        assert!(text_log_take().is_empty(), "taking empties it");
        text_log_stop();
        r.text(&gl, &mut b, "More", 10.0, 40.0, 16.0, 300.0, Rgba::hex(0xffffff), Weight::Regular);
        assert!(text_log_take().is_empty(), "stopped means nothing is kept");
    }
}
