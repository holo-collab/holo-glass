//! A chain of fonts: each character comes from the first font that has it.
//! Glyphs are rasterised one at a time, when first needed.

use std::cell::RefCell;
use std::collections::HashMap;

use ab_glyph::{Font, FontRef, GlyphId, PxScale, ScaleFont, point};

use crate::text::{ELLIPSIS, GlyphMetrics};

/// Native fallback glyph rasteriser for fonts whose outlines `ab_glyph` cannot decode
/// (e.g. Apple iOS `PingFangUI.ttc`, which uses proprietary `hvgl` outlines).
/// Parameters: `(font_bytes, face_index, wght, glyph_id, em_px)`.
pub type FallbackRaster = fn(&'static [u8], u32, f32, u16, f32) -> Option<GlyphBitmap>;

/// One font face loaded with its raw backing bytes so complex scripts can be shaped with
/// `rustybuzz` and outline-less Apple system fonts can fall back to CoreText.
pub struct FontSource {
    pub font: FontRef<'static>,
    pub bytes: &'static [u8],
    pub index: u32,
    pub wght: f32,
}

/// One positioned glyph produced by OpenType shaping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShapedGlyph {
    pub font: usize,
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

/// One shaped line of text, truncated with "…" if it exceeds `max_width`.
#[derive(Debug, Default, PartialEq)]
pub struct ShapedLine {
    pub glyphs: Vec<ShapedGlyph>,
    pub width: f32,
    pub truncated: bool,
}

/// A glyph's coverage (0..=255 per pixel), placed relative to the pen:
/// `left` px right of it and `top` px below the baseline (negative = above).
#[derive(Debug)]
pub struct GlyphBitmap {
    pub w: u32,
    pub h: u32,
    pub left: f32,
    pub top: f32,
    pub coverage: Vec<u8>,
}

/// Past this many remembered letters the memory is dropped and refilled as needed.
const CACHE_LIMIT: usize = 4096;

/// What is remembered about one character: which font draws it, with which glyph,
/// and its advance per unit of scale (the advance is linear in the size).
#[derive(Clone, Copy)]
struct Looked {
    font: usize,
    id: GlyphId,
    advance_per_px: f32,
}

struct FontSlot {
    font: FontRef<'static>,
    bytes: Option<&'static [u8]>,
    index: u32,
    wght: f32,
    /// Multiplies `px` (primary font's line-height scale) so this fallback font renders at the
    /// exact same em-size as `fonts[0]` regardless of differences in `height_unscaled / upm`
    /// (e.g. Roboto 1.172 vs NotoSansJP 1.448 vs PingFangUI 1.000 vs Kohinoor 1.500).
    em_scale: f32,
    shaper: Option<rustybuzz::Face<'static>>,
}

fn font_em_ratio(f: &FontRef<'static>) -> f32 {
    match f.units_per_em() {
        Some(upm) if upm > 0.0 && f.height_unscaled() > 0.0 => f.height_unscaled() / upm,
        _ => 1.0,
    }
}

pub struct FontSet {
    fonts: Vec<FontSlot>,
    primary_em_ratio: f32,
    fallback_raster: Option<FallbackRaster>,
    /// Character to its font, glyph and unscaled advance; `None` when no font has it.
    looked: RefCell<HashMap<char, Option<Looked>>>,
    /// The same for plain ASCII, by index: most text, and no hashing.
    ascii: RefCell<[Option<Option<Looked>>; 128]>,
}

impl FontSet {
    /// `fonts` in fallback order.
    pub fn new(fonts: Vec<FontRef<'static>>) -> FontSet {
        let primary_em_ratio = fonts.first().map(font_em_ratio).unwrap_or(1.0);
        let slots = fonts
            .into_iter()
            .enumerate()
            .map(|(i, font)| {
                let em_scale = if i == 0 { 1.0 } else { font_em_ratio(&font) / primary_em_ratio };
                FontSlot { font, bytes: None, index: 0, wght: 400.0, em_scale, shaper: None }
            })
            .collect();
        FontSet {
            fonts: slots,
            primary_em_ratio,
            fallback_raster: None,
            looked: RefCell::new(HashMap::new()),
            ascii: RefCell::new([None; 128]),
        }
    }

    /// `sources` in fallback order, keeping backing slices for OpenType shaping and optional
    /// platform-native rasterisation of non-TrueType/CFF outline formats (`hvgl`).
    pub fn new_with_sources(sources: Vec<FontSource>, fallback_raster: Option<FallbackRaster>) -> FontSet {
        let primary_em_ratio = sources.first().map(|s| font_em_ratio(&s.font)).unwrap_or(1.0);
        let slots = sources
            .into_iter()
            .enumerate()
            .map(|(i, s)| {
                let em_scale = if i == 0 { 1.0 } else { font_em_ratio(&s.font) / primary_em_ratio };
                let mut shaper = rustybuzz::Face::from_slice(s.bytes, s.index);
                if let Some(face) = shaper.as_mut() {
                    face.set_variations(&[rustybuzz::Variation {
                        tag: rustybuzz::ttf_parser::Tag::from_bytes(b"wght"),
                        value: s.wght,
                    }]);
                }
                FontSlot { font: s.font, bytes: Some(s.bytes), index: s.index, wght: s.wght, em_scale, shaper }
            })
            .collect();
        FontSet {
            fonts: slots,
            primary_em_ratio,
            fallback_raster,
            looked: RefCell::new(HashMap::new()),
            ascii: RefCell::new([None; 128]),
        }
    }

    /// True if `text` contains a script or combining mark that requires OpenType GSUB/GPOS shaping
    /// (Devanagari, Indic, Arabic, Hebrew, Thai, Myanmar, Khmer, combining marks, ZWJ/ZWNJ).
    /// Plain ASCII, Latin, Spanish, Indonesian, Japanese, Korean, and Chinese return `false` so
    /// the fast character-by-character path stays untouched.
    pub fn needs_shaping(text: &str) -> bool {
        if text.is_ascii() {
            return false;
        }
        text.chars().any(is_complex_char)
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    fn find(&self, c: char) -> Option<(usize, GlyphId)> {
        self.look(c).map(|l| (l.font, l.id))
    }

    /// The font lookup and the unscaled advance, worked out once per character.
    fn look(&self, c: char) -> Option<Looked> {
        if c.is_ascii() {
            let i = c as usize;
            if let Some(hit) = self.ascii.borrow()[i] {
                return hit;
            }
            let found = self.search(c);
            self.ascii.borrow_mut()[i] = Some(found);
            return found;
        }
        if let Some(hit) = self.looked.borrow().get(&c) {
            return *hit;
        }
        let found = self.search(c);
        let mut map = self.looked.borrow_mut();
        if map.len() >= CACHE_LIMIT {
            map.clear();
        }
        map.insert(c, found);
        found
    }

    fn search(&self, c: char) -> Option<Looked> {
        self.fonts.iter().enumerate().find_map(|(i, slot)| {
            let f = &slot.font;
            let id = f.glyph_id(c);
            (id.0 != 0).then(|| {
                let h = f.height_unscaled();
                let advance_per_px = if h > 0.0 { (f.h_advance_unscaled(id) / h) * slot.em_scale } else { 0.0 };
                Looked { font: i, id, advance_per_px }
            })
        })
    }

    pub fn ascent(&self, px: f32) -> f32 {
        self.fonts.first().map_or(0.0, |s| s.font.as_scaled(PxScale::from(px)).ascent())
    }

    /// Android sizes text by its em; ab_glyph scales by line height
    /// (ascent - descent). Convert an em size in px to ab_glyph's scale.
    pub fn px_for_em(&self, em_px: f32) -> f32 {
        let Some(s) = self.fonts.first() else { return em_px };
        let f = &s.font;
        match f.units_per_em() {
            Some(upm) if upm > 0.0 => em_px * f.height_unscaled() / upm,
            _ => em_px,
        }
    }

    /// Shapes a single line with OpenType GSUB/GPOS (`rustybuzz`), truncating cleanly at
    /// character boundaries with "…" if wider than `max_width`.
    pub fn shape_line(&self, text: &str, px: f32, max_width: f32) -> ShapedLine {
        let (glyphs, width) = self.shape_untruncated(text, px);
        if width <= max_width {
            return ShapedLine { glyphs, width, truncated: false };
        }
        let ellipsis_w = self.advance(ELLIPSIS, px);
        if ellipsis_w > max_width {
            return ShapedLine { glyphs: Vec::new(), width: 0.0, truncated: true };
        }
        let budget = max_width - ellipsis_w;
        // Candidate cut positions at non-combining character boundaries so Indic vowel signs
        // and viramas are never orphaned at the cut point.
        let mut cuts: Vec<usize> = vec![0];
        for (idx, c) in text.char_indices() {
            if idx > 0 && !is_combining_mark(c) {
                cuts.push(idx);
            }
        }
        // Binary search the longest prefix whose shaped width fits in `budget`.
        let (mut lo, mut hi) = (0usize, cuts.len().saturating_sub(1));
        let mut best_glyphs: Vec<ShapedGlyph> = Vec::new();
        let mut best_w = 0.0f32;
        while lo <= hi {
            let mid = lo + (hi - lo) / 2;
            let (g, w) = self.shape_untruncated(&text[..cuts[mid]], px);
            if w <= budget {
                best_glyphs = g;
                best_w = w;
                lo = mid + 1;
            } else {
                if mid == 0 {
                    break;
                }
                hi = mid - 1;
            }
        }
        if let Some((fi, eid)) = self.find(ELLIPSIS) {
            best_glyphs.push(ShapedGlyph { font: fi, id: eid.0, x: best_w, y: 0.0 });
        }
        ShapedLine { glyphs: best_glyphs, width: best_w + ellipsis_w, truncated: true }
    }

    /// Complex-script counterpart to `text::shorten_keeping_end`.
    pub fn shorten_keeping_end_shaped(&self, start: &str, end: &str, px: f32, max_width: f32) -> String {
        let whole = format!("{start}{end}");
        let (_, whole_w) = self.shape_untruncated(&whole, px);
        if whole_w <= max_width {
            return whole;
        }
        let (_, end_w) = self.shape_untruncated(end, px);
        let ellipsis_w = self.advance(ELLIPSIS, px);
        if end_w + ellipsis_w > max_width {
            let mut best = 0usize;
            for (idx, c) in whole.char_indices() {
                if idx > 0 && !is_combining_mark(c) {
                    let (_, w) = self.shape_untruncated(&whole[..idx], px);
                    if w + ellipsis_w <= max_width {
                        best = idx;
                    } else {
                        break;
                    }
                }
            }
            return if best == 0 && ellipsis_w > max_width {
                String::new()
            } else {
                format!("{}{ELLIPSIS}", &whole[..best])
            };
        }
        let budget = max_width - end_w - ellipsis_w;
        let mut best = 0usize;
        for (idx, c) in start.char_indices() {
            if idx > 0 && !is_combining_mark(c) {
                let (_, w) = self.shape_untruncated(&start[..idx], px);
                if w <= budget {
                    best = idx;
                } else {
                    break;
                }
            }
        }
        format!("{}{ELLIPSIS}{end}", &start[..best])
    }

    fn shape_untruncated(&self, text: &str, px: f32) -> (Vec<ShapedGlyph>, f32) {
        if text.is_empty() || self.fonts.is_empty() {
            return (Vec::new(), 0.0);
        }
        // Segment text into contiguous runs that resolve to the same font slot.
        // Combining marks, ZWJ/ZWNJ, and spaces stay on the preceding run's font when supported
        // so Indic clusters and kerning stay intact within a single shaping run.
        let mut runs: Vec<(usize, usize, usize)> = Vec::new(); // (font_idx, byte_start, byte_end)
        let mut cur_font: Option<usize> = None;
        let mut cur_start = 0usize;
        for (idx, c) in text.char_indices() {
            let preferred = cur_font.filter(|&fi| {
                (is_combining_mark(c) || c == ' ') && self.fonts[fi].font.glyph_id(c).0 != 0
            });
            let fi = preferred.or_else(|| self.look(c).map(|l| l.font));
            match (cur_font, fi) {
                (Some(cf), Some(nf)) if cf == nf => {}
                (Some(cf), Some(nf)) => {
                    runs.push((cf, cur_start, idx));
                    cur_font = Some(nf);
                    cur_start = idx;
                }
                (Some(cf), None) => {
                    runs.push((cf, cur_start, idx));
                    cur_font = None;
                }
                (None, Some(nf)) => {
                    cur_font = Some(nf);
                    cur_start = idx;
                }
                (None, None) => {}
            }
        }
        if let Some(cf) = cur_font {
            runs.push((cf, cur_start, text.len()));
        }

        let mut out = Vec::with_capacity(text.len());
        let mut pen_x = 0.0f32;
        for (fi, s, e) in runs {
            let slice = &text[s..e];
            let slot = &self.fonts[fi];
            let h = slot.font.height_unscaled();
            if h <= 0.0 {
                continue;
            }
            let scale = (px * slot.em_scale) / h;
            if let Some(face) = slot.shaper.as_ref() {
                let mut buf = rustybuzz::UnicodeBuffer::new();
                buf.push_str(slice);
                let shaped = rustybuzz::shape(face, &[], buf);
                let infos = shaped.glyph_infos();
                let positions = shaped.glyph_positions();
                for (info, pos) in infos.iter().zip(positions.iter()) {
                    let gx = pen_x + pos.x_offset as f32 * scale;
                    // HarfBuzz y_offset is Y-up; screen coordinates are Y-down.
                    let gy = -(pos.y_offset as f32 * scale);
                    if info.glyph_id != 0 {
                        out.push(ShapedGlyph { font: fi, id: info.glyph_id as u16, x: gx, y: gy });
                    }
                    pen_x += pos.x_advance as f32 * scale;
                }
            } else {
                for c in slice.chars() {
                    let id = slot.font.glyph_id(c);
                    if id.0 != 0 {
                        out.push(ShapedGlyph { font: fi, id: id.0, x: pen_x, y: 0.0 });
                        pen_x += slot.font.h_advance_unscaled(id) * scale;
                    }
                }
            }
        }
        (out, pen_x)
    }

    pub fn raster(&self, c: char, px: f32) -> Option<GlyphBitmap> {
        if c.is_whitespace() {
            return None;
        }
        let (fi, id) = self.find(c)?;
        self.raster_glyph(fi, id.0, px)
    }

    pub fn raster_glyph(&self, font_idx: usize, glyph_id: u16, px: f32) -> Option<GlyphBitmap> {
        let slot = self.fonts.get(font_idx)?;
        let id = GlyphId(glyph_id);
        let slot_px = px * slot.em_scale;
        if let Some(outlined) = slot.font.outline_glyph(id.with_scale_and_position(PxScale::from(slot_px), point(0.0, 0.0))) {
            let b = outlined.px_bounds();
            let (w, h) = (b.width().ceil() as u32, b.height().ceil() as u32);
            if w == 0 || h == 0 {
                return None;
            }
            let mut coverage = vec![0u8; (w * h) as usize];
            outlined.draw(|x, y, v| {
                if x < w && y < h {
                    coverage[(y * w + x) as usize] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            });
            return Some(GlyphBitmap { w, h, left: b.min.x, top: b.min.y, coverage });
        }
        // Fallback for Apple `hvgl`-only system fonts (e.g. iOS 18+ `PingFangUI.ttc`) where
        // `ab_glyph` parses `cmap` + `hmtx` cleanly but cannot decode the proprietary outlines.
        // CoreText takes the exact optical em size (`px / primary_em_ratio`).
        let (raster_fn, bytes) = (self.fallback_raster?, slot.bytes?);
        let em_px = if self.primary_em_ratio > 0.0 { px / self.primary_em_ratio } else { px };
        raster_fn(bytes, slot.index, slot.wght, glyph_id, em_px)
    }
}

fn is_complex_char(c: char) -> bool {
    let cp = c as u32;
    matches!(
        cp,
        // Combining diacritical marks
        0x0300..=0x036F
            // Hebrew, Arabic, Syriac, Thaana, NKo, Samaritan, Mandaic, Arabic Extended-A/B
            | 0x0590..=0x08FF
            // Devanagari + Bengali + Gurmukhi + Gujarati + Oriya + Tamil + Telugu + Kannada + Malayalam + Sinhala
            | 0x0900..=0x0DFF
            // Thai, Lao, Tibetan, Myanmar
            | 0x0E00..=0x109F
            // Khmer
            | 0x1780..=0x17FF
            // Combining marks extended / supplement
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            // ZWNJ / ZWJ (used in Indic & Arabic shaping)
            | 0x200C..=0x200D
            // Devanagari Extended
            | 0xA8E0..=0xA8FF
    )
}

fn is_combining_mark(c: char) -> bool {
    let cp = c as u32;
    matches!(
        cp,
        0x0300..=0x036F
            | 0x0900..=0x0903
            | 0x093A..=0x094F
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0981..=0x0983
            | 0x09BC..=0x09CD
            | 0x09E2..=0x09E3
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200C..=0x200D
    )
}

impl GlyphMetrics for FontSet {
    fn advance(&self, c: char, px: f32) -> f32 {
        self.look(c).map_or(0.0, |l| l.advance_per_px * px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::GlyphMetrics;

    const DEJAVU: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";

    fn dejavu() -> Option<ab_glyph::FontRef<'static>> {
        let Ok(bytes) = std::fs::read(DEJAVU) else {
            eprintln!("skipping: {DEJAVU} not found");
            return None;
        };
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        Some(ab_glyph::FontRef::try_from_slice(bytes).unwrap())
    }

    /// The advance as the font itself gives it, with no remembering.
    fn measured(set: &FontSet, c: char, px: f32) -> f32 {
        set.fonts.iter().find_map(|s| {
            let id = s.font.glyph_id(c);
            (id.0 != 0).then(|| s.font.as_scaled(PxScale::from(px)).h_advance(id))
        }).unwrap_or(0.0)
    }

    #[test]
    fn cached_advances_match_uncached() {
        let Some(f) = dejavu() else { return };
        let set = FontSet::new(vec![f]);
        for _ in 0..2 {
            for c in "AWiy m.,0Q設é".chars() {
                for px in [9.0, 13.5, 20.0, 31.7, 64.0] {
                    let (a, b) = (set.advance(c, px), measured(&set, c, px));
                    assert!((a - b).abs() < 1e-3, "{c} at {px}: {a} vs {b}");
                }
            }
        }
    }

    #[test]
    fn the_remembered_letters_stay_bounded() {
        let Some(f) = dejavu() else { return };
        let set = FontSet::new(vec![f]);
        for n in 0..(CACHE_LIMIT as u32 * 2) {
            if let Some(c) = char::from_u32(0x4E00 + n) {
                set.advance(c, 12.0);
            }
        }
        assert!(set.looked.borrow().len() <= CACHE_LIMIT);
        assert!(set.advance('A', 20.0) > 0.0);
    }

    #[test]
    fn advances_differ_by_letter() {
        let Some(f) = dejavu() else { return };
        let set = FontSet::new(vec![f]);
        assert!(set.advance('W', 20.0) > set.advance('i', 20.0));
        assert!(set.advance('i', 20.0) > 0.0);
    }

    #[test]
    fn rasterises_a_letter_but_not_a_space() {
        let Some(f) = dejavu() else { return };
        let set = FontSet::new(vec![f]);
        let a = set.raster('A', 32.0).expect("A");
        assert!(a.w > 0 && a.h > 0);
        assert_eq!(a.coverage.len(), (a.w * a.h) as usize);
        assert!(a.coverage.iter().any(|&c| c > 200));
        assert!(a.top < 0.0, "A sits above the baseline");
        assert!(set.raster(' ', 32.0).is_none());
        assert!(set.ascent(32.0) > 0.0);
    }

    #[test]
    fn missing_glyph_in_every_font() {
        let (Some(a), Some(b)) = (dejavu(), dejavu()) else { return };
        let set = FontSet::new(vec![a, b]);
        assert_eq!(set.advance('設', 20.0), 0.0);
        assert!(set.raster('設', 20.0).is_none());
        assert!(set.advance('A', 20.0) > 0.0);
    }

    #[test]
    fn em_size_converts_to_a_larger_line_height() {
        let Some(f) = dejavu() else { return };
        let set = FontSet::new(vec![f]);
        let px = set.px_for_em(20.0);
        assert!(px > 20.0 && px < 30.0, "{px}");
    }

    #[test]
    fn empty_set_is_harmless() {
        let set = FontSet::new(vec![]);
        assert!(set.is_empty());
        assert_eq!(set.advance('A', 20.0), 0.0);
        assert!(set.raster('A', 20.0).is_none());
        assert_eq!(set.ascent(20.0), 0.0);
        assert_eq!(set.px_for_em(20.0), 20.0);
    }

    #[test]
    fn needs_shaping_triggers_only_for_complex_scripts() {
        assert!(!FontSet::needs_shaping("System default"));
        assert!(!FontSet::needs_shaping("Español"));
        assert!(!FontSet::needs_shaping("Bahasa Indonesia"));
        assert!(!FontSet::needs_shaping("日本語"));
        assert!(!FontSet::needs_shaping("한국어"));
        assert!(!FontSet::needs_shaping("简体中文"));
        assert!(FontSet::needs_shaping("हिन्दी"));
        assert!(FontSet::needs_shaping("Hindi (हिन्दी)"));
        assert!(FontSet::needs_shaping("العربية"));
        assert!(FontSet::needs_shaping("ไทย"));
    }

    #[test]
    fn shape_line_truncates_cleanly_on_max_width() {
        let Ok(bytes) = std::fs::read(DEJAVU) else { return };
        let bytes: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let font = ab_glyph::FontRef::try_from_slice(bytes).unwrap();
        let set = FontSet::new_with_sources(vec![FontSource { font, bytes, index: 0, wght: 400.0 }], None);
        let full = set.shape_line("Hello world", 20.0, 1000.0);
        assert!(!full.truncated);
        assert!(full.width > 40.0);
        assert_eq!(full.glyphs.len(), 11);
        let cut = set.shape_line("Hello world", 20.0, full.width * 0.55);
        assert!(cut.truncated);
        assert!(cut.width <= full.width * 0.55 + 0.5);
        assert!(!cut.glyphs.is_empty());
    }
}
