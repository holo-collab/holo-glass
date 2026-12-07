//! Drawing for Modern's glass: the primitives every piece is made from. Copied from Holo
//! Manga's `glass.rs` at cdd0338 without the pieces (those live with their own layouts).
//! Glass is drawn three ways: frosted (the blurred page behind it, for bars the page scrolls
//! under), tinted (the glass colour over the page, for controls that sit on plain page), and
//! solid (the glass colour alone, when glass is off).

use crate::palette::Palette;
use crate::theme::Fill;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};


/// The glass colour at its strength.
pub fn glass_rgba(pal: &Palette) -> Rgba {
    Rgba::hex(pal.glass).with_alpha(pal.glass_alpha)
}

/// The words and icons on glass: the chosen colour for what is chosen, else the glass ink
/// (never the ordinary grey: it is too weak on glass).
pub fn glass_ink(pal: &Palette, chosen: bool) -> Rgba {
    Rgba::hex(if chosen { pal.accent } else { pal.glass_ink })
}

/// The icons and words of the tab bars (the phone's bottom bar and the opened Fold's rail): the
/// accent for the chosen tab, else the page's own text colour, which is white on dark glass and
/// black on light glass, as in Apple's tab bars (the softer glass ink is for other controls).
pub fn tab_ink(pal: &Palette, chosen: bool) -> Rgba {
    Rgba::hex(if chosen { pal.accent } else { pal.text })
}

/// A control's own fill (chip, segmented track, grey button).
pub fn ctl_fill(pal: &Palette) -> Rgba {
    Rgba::hex(pal.ctl).with_alpha(pal.ctl_alpha)
}

/// What a chosen chip or tab is tinted with.
pub fn on_fill(pal: &Palette) -> Rgba {
    Rgba::hex(pal.on_tint).with_alpha(pal.on_alpha)
}

/// The board's shadows as (down, soft, strength): `--lift` 10 down and 28 soft for bars; for
/// small controls `--lifts`, 4 down and 12 soft on dark pages and the lighter 3 and 10 on light.
pub fn shadow_parts(pal: &Palette, big: bool) -> (f32, f32, f32) {
    if big {
        (10.0, 28.0, pal.shadow_big)
    } else if pal.shadow_small > 0.2 {
        (4.0, 12.0, pal.shadow_small)
    } else {
        // The halo falls off harder than the board's blur, so a light page gets about half of
        // the board's .12 to look the same (checked side by side on the phone).
        (3.0, 10.0, pal.shadow_small * 0.55)
    }
}

/// The soft shadow under glass, from the shared table (`holo_glass_draw::glass::shadow`): deeper for
/// larger glass. Classic has none.
pub fn shadow(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, radius: f32, _big: bool) {
    shadow_a(batch, pal, d, rect, radius, 1.0);
}

/// The same shadow at `strength` (0..1) of its depth: glass that is still forming casts less.
pub fn shadow_a(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, radius: f32, strength: f32) {
    shadow_sized(batch, pal, d, rect, radius, strength, rect.h / d);
}

/// The shadow sized as glass `size_dp` tall. A long, narrow piece (the side rail) is sized by its
/// narrow side so it gets a small control's faint shadow, not the deepest one for its height.
pub fn shadow_sized(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, radius: f32, strength: f32, size_dp: f32) {
    if !pal.round || (pal.shadow_small <= 0.0 && pal.shadow_big <= 0.0) || strength <= 0.002 {
        return;
    }
    let (dy, soft, a) = holo_glass_draw::glass::shadow(size_dp, is_dark(pal));
    batch.glow(Rect::new(rect.x, rect.y + dy * d, rect.w, rect.h), Rgba::hex(pal.shadow).with_alpha(a * strength), radius, soft * d);
}

/// The shadow under a held cover: `(down in dp, softness in dp, strength)`. Fainter and closer
/// on the light page, by the same shares as the shadow under glass.
pub fn lifted_shadow(dark: bool) -> (f32, f32, f32) {
    use holo_glass_draw::glass::{SHADOW_LIGHT_DOWN, SHADOW_LIGHT_STRENGTH};
    if dark { (18.0, 20.0, 0.45) } else { (18.0 * SHADOW_LIGHT_DOWN, 20.0, 0.45 * SHADOW_LIGHT_STRENGTH) }
}

/// How strong the small shadow under a glass switch's knob is: fainter on the light page, where
/// a dark shadow shows far more. (The plain switch, with Frosted glass off, keeps its own.)
pub fn knob_shadow(pal: &Palette) -> f32 {
    if is_dark(pal) { 0.25 } else { 0.14 }
}

/// Whether the palette is a dark one (picks the glass tint and the light edge).
pub fn is_dark(pal: &Palette) -> bool {
    let lum = |c: u32| (((c >> 16) & 0xFF) as f32 * 0.299 + ((c >> 8) & 0xFF) as f32 * 0.587 + (c & 0xFF) as f32 * 0.114) / 255.0;
    lum(pal.glass) < 0.5
}

/// The values the glass takes that move. Constant for now (no press light, fully formed, normal
/// thickness); a control drawn pressed passes its press.
pub fn live() -> holo_glass_draw::glass::Live {
    holo_glass_draw::glass::Live::default()
}

/// One piece of glass. Modern's real glass (`Fill::Frost`): the page behind it bends at the
/// rim, a soft blurred middle, the tint, a light edge that follows the shape, and a shadow that
/// is deeper for larger glass (the numbers are `holo_glass_draw::glass`, shared with both engines).
/// Glass off (`Solid`) and over a picture (`Over`) draw the same shape and edge from the glass
/// colour alone, with no capture. `under` is the page colour a plain tint lies on.
#[allow(clippy::too_many_arguments)]
pub fn glass_surface(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, radius: f32, fill: Fill, under: u32, big: bool) {
    glass_surface_live(batch, pal, d, rect, radius, fill, under, big, live());
}

/// `glass_surface` with the moving values given: how far the glass has formed (`materialise`,
/// which also scales its shadow) and how thick it is.
#[allow(clippy::too_many_arguments)]
pub fn glass_surface_live(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, radius: f32, fill: Fill, under: u32, big: bool, live: holo_glass_draw::glass::Live) {
    shadow_a(batch, pal, d, rect, radius, live.materialise);
    if !pal.round || pal.square {
        // Classic (on a phone and in a computer's window): square and flat, as it always was.
        match fill {
            // (Classic in a computer's window has no glass to see through: plain colour.)
            Fill::Frost if pal.square => batch.rect(rect, Rgba::hex(pal.glass), radius),
            Fill::Frost => batch.frost(rect, radius, glass_rgba(pal)),
            Fill::Tint => {
                batch.rect(rect, Rgba::hex(under), radius);
                batch.rect(rect, glass_rgba(pal), radius);
            }
            Fill::Solid => batch.rect(rect, Rgba::hex(pal.glass), radius),
            Fill::Over => batch.rect(rect, glass_rgba(pal), radius),
        }
        batch.outline(rect, Rgba::hex(pal.glass_edge).with_alpha(pal.glass_edge_alpha), radius, d);
        return;
    }
    let dark = is_dark(pal);
    match fill {
        Fill::Frost => {
            let t = holo_glass_draw::glass::tint(dark);
            batch.glass(rect, radius, t, dark, d, live);
        }
        Fill::Tint => {
            batch.rect(rect, Rgba::hex(under), radius);
            batch.rect(rect, glass_rgba(pal), radius);
            batch.outline(rect, Rgba::hex(pal.glass_edge).with_alpha(pal.glass_edge_alpha), radius, d);
        }
        // No page behind to bend: the glass colour, solid, with the same light edge.
        Fill::Solid => batch.glass_flat(rect, radius, Rgba::hex(pal.glass).0, dark, d, live),
        // Over a picture: a steady translucent fill under a 35% dim, with the light edge.
        Fill::Over => {
            batch.rect(rect, Rgba::hex(0x000000).with_alpha(0.35), radius);
            let t = holo_glass_draw::glass::tint(dark);
            batch.glass_flat(rect, radius, [t[0], t[1], t[2], t[3] + 0.2], dark, d, live);
        }
    }
    if big {
        // Apple's panels (sheets, menus, alerts, the tab bar) are flat inside with one thin
        // light line round them; it comes in with the glass as the panel forms.
        let line = if dark { Rgba::hex(0xFFFFFF).with_alpha(0.16) } else { Rgba::hex(0x000000).with_alpha(0.06) };
        batch.outline(rect, Rgba([line.0[0], line.0[1], line.0[2], line.0[3] * live.materialise.clamp(0.0, 1.0)]), radius, d);
    }
}

/// A capsule (or round button): a glass pill the height of the rectangle.
pub fn draw_capsule(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, fill: Fill, under: u32) {
    glass_surface(batch, pal, d, rect, rect.h * 0.5, fill, under, false);
    if pal.round && !pal.square {
        batch.outline(rect, rim_colour(pal), rect.h * 0.5, d);
    }
}

/// The thin light rim Apple's small glass has all the way round (a clear line, brightest on the
/// dark page; a soft grey one on the white page where a light line would vanish).
pub fn rim_colour(pal: &Palette) -> Rgba {
    if is_dark(pal) { Rgba::hex(0xFFFFFF).with_alpha(0.30) } else { Rgba::hex(0x000000).with_alpha(0.14) }
}

/// A capsule that is forming in place (or dissolving): its bend and tint grow in with `form`
/// (0 nothing, 1 whole). Nothing is drawn before it has begun.
pub fn draw_capsule_formed(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, fill: Fill, under: u32, form: f32) {
    if form >= 0.999 {
        return draw_capsule(batch, pal, d, rect, fill, under);
    }
    if form < 0.02 {
        return;
    }
    let live = holo_glass_draw::glass::Live { materialise: form, ..Default::default() };
    glass_surface_live(batch, pal, d, rect, rect.h * 0.5, fill, under, false, live);
    if pal.round && !pal.square {
        // The rim line comes in with the glass (drawn only once whole, it appeared in one frame).
        let c = rim_colour(pal);
        batch.outline(rect, Rgba([c.0[0], c.0[1], c.0[2], c.0[3] * form.clamp(0.0, 1.0)]), rect.h * 0.5, d);
    }
}

/// The kit's search field: a plain capsule in the neutral field grey (no glass, no rim, no
/// shadow), `strength` 0..1 while it grows out of its button. Its words and magnifier are laid
/// over it by the caller.


/// How big the lens grows at full lift, and how much the glass thickens.
#[allow(dead_code)] // the switch knob and slider (a later task) grow by it
const LENS_GROW: f32 = 0.07;
const LENS_THICK: f32 = 0.3;
/// The lens's thickness at rest: thinner than a menu's glass, so it bends at its rim and keeps
/// the middle clear.
const LENS_BASE: f32 = 0.85;

/// The one small glass piece of a control that is not a tab mark or a thumb, the switch knob
/// while it is held or on its way (a slider's too): real glass (it bends and shows what is
/// under it, the control's own track and words), with the shared glass table's rim light and
/// shadow. `body` is its tint (colour and strength). `lift` 0..1 thickens it (the bend and rim
/// read stronger), `clear` 0..1 makes the body more see-through (a switch knob is clear glass),
/// `fade` 0..1 takes the whole piece away by the shader's own materialise (bend, tint and rim
/// together), so no flat ghost is left. It is drawn as a lens: the renderer paints it after the
/// whole page and before the header, so it sees all of the page and the header's own fade still
/// sees the page it needs (see `Batch::defer`). The lens is exactly `r`: the caller sizes it.
#[allow(clippy::too_many_arguments)]
pub fn draw_lens_rect(batch: &mut Batch, pal: &Palette, d: f32, r: Rect, body: Rgba, lift: f32, clear: f32, fade: f32) {
    draw_lens_rect_blur(batch, pal, d, r, body, lift, clear, fade, holo_glass_draw::batch::LENS_BLUR);
}

/// `draw_lens_rect` with the lens's own share of the glass's blur.
#[allow(clippy::too_many_arguments)]
pub fn draw_lens_rect_blur(batch: &mut Batch, pal: &Palette, d: f32, r: Rect, body: Rgba, lift: f32, clear: f32, fade: f32, blur: f32) {
    if fade <= 0.002 {
        return;
    }
    let from = batch.len();
    let radius = r.h * 0.5;
    shadow_a(batch, pal, d, r, radius, fade * (1.0 + 0.5 * lift));
    let dark = is_dark(pal);
    let live = holo_glass_draw::glass::Live { materialise: fade, thickness: LENS_BASE + LENS_THICK * lift, press: 0.6 * lift, touch: (r.w * 0.5, r.h * 0.5) };
    batch.glass_lens_blur(r, radius, [body.0[0], body.0[1], body.0[2], body.0[3] * fade * (1.0 - 0.7 * clear)], dark, d, live, blur);
    batch.defer(from);
}

/// The tint of the small lens of a control at rest: white glass on the light page; on the dark
/// page a lighter veil, so the white words stay readable. The Manga | Anime thumb and the tab
/// bar's mark both take it, so they read as one material.
pub fn lens_body(pal: &Palette) -> Rgba {
    Rgba::hex(pal.thumb).with_alpha(if pal.thumb_alpha < 1.0 { 0.16 } else { 0.40 })
}

/// The tint of a lens that sits on a bar's own glass (the tab mark, the slider knob on a bar): the
/// words and the icon laid over it must stay readable whatever page lies under the bar, so it
/// carries more of the bar's own tint than a lens on a plain track: dark glass colour on the dark
/// theme (the pale blue word on a bright cover would otherwise be lost), white on the light one.
pub fn lens_body_on_glass(pal: &Palette) -> Rgba {
    chosen_capsule(pal).with_alpha(0.9)
}

/// The chosen tab's capsule in Apple's tab bar: a neutral grey a little lighter than the dark bar
/// (the kit's `#38383A`), a shade off the white bar in light. Never tinted with the accent: the
/// icon and word carry the accent, the capsule only lifts them.
pub fn chosen_capsule(pal: &Palette) -> Rgba {
    Rgba::hex(if is_dark(pal) { 0x38383A } else { 0xE9E9EE })
}

/// The tab bar's chosen mark. Modern with Frosted glass on: the same small lens as the
/// Manga | Anime thumb (same tint, same bend, same rim), quiet at rest, lifting while a finger
/// is on the bar and while the mark travels between tabs. `fade` 0..1 takes it away by the
/// shader's own materialise (the shrunk bar uses it). Otherwise the flat tinted pill it always

/// How a mark looks at rest and what shadow it has there (see `draw_mark`).
pub struct MarkRest {
    /// The flat capsule exactly as it is drawn at rest.
    pub colour: Rgba,
    /// Its colour darkened toward black by this much (0 none, 1 black), and its strength: what
    /// the shader needs to be the same capsule at lens amount 0 (the lens's tint is the base).
    pub dark: f32,
    pub alpha: f32,
    /// The lens's share of the blur.
    pub blur: f32,
    /// The small shadow the flat capsule has: (strength, down in dp, softness in dp).
    pub shadow: Option<(f32, f32, f32)>,
}

/// Under this much lift a mark is drawn as the plain capsule.
pub const MARK_LIFT_MIN: f32 = 0.003;

/// A mark (a tab bar's chosen capsule, a segmented control's thumb), ONE shape from its resting
/// capsule (`lift` 0) to the glass lens (`lift` 1): size, body, bend, light edge and shadow all
/// change a little at a time, nothing is cross-faded.
#[allow(clippy::too_many_arguments)]
pub fn draw_mark(batch: &mut Batch, pal: &Palette, d: f32, mark: Rect, lift: f32, fade: f32, body: Rgba, rest: &MarkRest) {
    let round = |r: Rect| r.w.min(r.h) * 0.5;
    if lift <= MARK_LIFT_MIN {
        if let Some((a, dy, blur)) = rest.shadow {
            batch.glow(Rect::new(mark.x, mark.y + dy * d, mark.w, mark.h), Rgba::hex(pal.shadow).with_alpha(a * fade), round(mark), blur * d);
        }
        batch.rect(mark, rest.colour, round(mark));
        return;
    }
    let grow = LENS_GROW * lift;
    let r = Rect::new(mark.x - mark.w * grow * 0.5, mark.y - mark.h * grow * 0.5, mark.w * (1.0 + grow), mark.h * (1.0 + grow));
    let from = batch.len();
    mark_shadow(batch, pal, d, r, lift, fade, rest.shadow);
    batch.glass_mark(r, round(r), body.0, rest.dark, rest.alpha, is_dark(pal), d, LENS_BASE + LENS_THICK * lift, lift, fade, rest.blur);
    batch.defer(from);
}

/// The mark's shadow: the flat capsule's own (if it has one) turning into the lens's by `lift`.
fn mark_shadow(batch: &mut Batch, pal: &Palette, d: f32, r: Rect, lift: f32, fade: f32, flat: Option<(f32, f32, f32)>) {
    if !pal.round || (pal.shadow_small <= 0.0 && pal.shadow_big <= 0.0) {
        return;
    }
    let lerp = crate::motion::lerp;
    let (down, soft, a) = holo_glass_draw::glass::shadow(r.h / d, is_dark(pal));
    let lens_a = a * (1.0 + 0.5 * lift);
    let (a, down, soft) = match flat {
        Some((fa, fdy, fsoft)) => (lerp(fa, lens_a, lift), lerp(fdy, down, lift), lerp(fsoft, soft, lift)),
        None => (lens_a * lift, down, soft),
    };
    if a * fade <= 0.002 {
        return;
    }
    batch.glow(Rect::new(r.x, r.y + down * d, r.w, r.h), Rgba::hex(pal.shadow).with_alpha(a * fade), r.w.min(r.h) * 0.5, soft * d);
}

// ---- Icons that sit in the 44 dp boxes (20 dp drawn) ----

/// The back chevron: two strokes, like the mockup's `M15 5l-7 7 7 7`.
pub fn draw_back_chevron(batch: &mut Batch, cx: f32, cy: f32, d: f32, col: Rgba) {
    let k = 20.0 * d / 24.0;
    let w = 1.9 * k;
    batch.stroke(cx + 3.5 * k, cy - 7.0 * k, cx - 3.5 * k, cy, w, col);
    batch.stroke(cx - 3.5 * k, cy, cx + 3.5 * k, cy + 7.0 * k, w, col);
}

/// A cross: two strokes, `M6 6l12 12M18 6L6 18`.
pub fn draw_cross(batch: &mut Batch, cx: f32, cy: f32, d: f32, col: Rgba) {
    let k = 20.0 * d / 24.0;
    let w = 1.9 * k;
    batch.stroke(cx - 6.0 * k, cy - 6.0 * k, cx + 6.0 * k, cy + 6.0 * k, w, col);
    batch.stroke(cx + 6.0 * k, cy - 6.0 * k, cx - 6.0 * k, cy + 6.0 * k, w, col);
}

/// Three filled dots (More): radius 1.8 on a 24 grid.
pub fn draw_dots(batch: &mut Batch, cx: f32, cy: f32, size: f32, col: Rgba) {
    let k = size / 24.0;
    for x in [-7.0, 0.0, 7.0] {
        batch.circle(cx + x * k, cy, 1.8 * k, col);
    }
}

/// A check mark, `M5 12.5l4.5 4.5L19 7`, in a square `size` wide.
pub fn draw_check(batch: &mut Batch, cx: f32, cy: f32, size: f32, width: f32, col: Rgba) {
    let k = size / 24.0;
    batch.stroke(cx - 7.0 * k, cy + 0.5 * k, cx - 2.5 * k, cy + 5.0 * k, width, col);
    batch.stroke(cx - 2.5 * k, cy + 5.0 * k, cx + 7.0 * k, cy - 5.0 * k, width, col);
}

/// The glass of a bottom sheet with its grab handle. Words inside it are the ink colour.
pub fn draw_sheet_frame(batch: &mut Batch, pal: &Palette, d: f32, sheet: Rect, fill: Fill, under: u32) {
    glass_surface(batch, pal, d, sheet, crate::glass_parts::SHEET_R_DP * d, fill, under, true);
    batch.rect(crate::glass_parts::sheet_grab(sheet, d), Rgba::hex(pal.off).with_alpha(pal.off_alpha), 2.5 * d);
}

/// The glass of a confirmation box.
pub fn draw_dialog_frame(batch: &mut Batch, pal: &Palette, d: f32, b: Rect, fill: Fill, under: u32) {
    glass_surface(batch, pal, d, b, crate::glass_parts::DIALOG_R_DP * d, fill, under, true);
}

/// The glass of a menu while it grows out of (or shrinks back into) its button: `m` is the shape
/// from `motion::menu_shape`.
#[allow(clippy::too_many_arguments)]
pub fn draw_menu_frame_live(batch: &mut Batch, pal: &Palette, d: f32, m: Rect, radius: f32, fill: Fill, under: u32, live: holo_glass_draw::glass::Live) {
    glass_surface_live(batch, pal, d, m, radius, fill, under, true, live);
}

/// A rule between groups of a menu.
pub fn draw_menu_rule(batch: &mut Batch, pal: &Palette, d: f32, menu: Rect, y: f32, alpha: f32) {
    batch.rect(Rect::new(menu.x, y + 4.0 * d, menu.w, d), Rgba::hex(pal.text).with_alpha(0.08 * alpha), 0.0);
}

/// The kit's search field: a plain capsule in the neutral field grey (no glass, no rim, no
/// shadow), `strength` 0..1 while it grows out of its button. Its words and magnifier are laid
/// over it by the caller.
pub fn draw_search_field(batch: &mut Batch, pal: &Palette, _d: f32, rect: Rect, radius: f32, strength: f32) {
    batch.rect(rect, Rgba::hex(pal.raised).with_alpha(strength), radius);
}

/// The kit's clear mark: a round grey disc (18 dp) with a small cross cut out of it in the field's
/// own grey, centred at (`cx`, `cy`).
pub fn draw_clear_disc(batch: &mut Batch, pal: &Palette, d: f32, cx: f32, cy: f32) {
    if pal.square {
        batch.rect(Rect::new(cx - 9.0 * d, cy - 9.0 * d, 18.0 * d, 18.0 * d), Rgba::hex(pal.sub), 0.0);
    } else {
        batch.circle(cx, cy, 9.0 * d, Rgba::hex(pal.sub));
    }
    let k = 3.2 * d;
    let w = 1.7 * d;
    let hole = Rgba::hex(pal.raised);
    batch.stroke(cx - k, cy - k, cx + k, cy + k, w, hole);
    batch.stroke(cx + k, cy - k, cx - k, cy + k, w, hole);
}

/// The magnifier of a search button or field, centred on (`cx`, `cy`).
/// The header's filter mark, drawn by hand as Holo Manga does: three bars, each shorter than the one above.
pub fn draw_filter_icon(batch: &mut Batch, cx: f32, cy: f32, d: f32, col: Rgba) {
    batch.rect(Rect::new(cx - 8.5 * d, cy - 5.5 * d, 17.0 * d, 2.0 * d), col, 0.8 * d);
    batch.rect(Rect::new(cx - 5.5 * d, cy - 0.5 * d, 11.0 * d, 2.0 * d), col, 0.8 * d);
    batch.rect(Rect::new(cx - 2.5 * d, cy + 4.5 * d, 5.0 * d, 2.0 * d), col, 0.8 * d);
}

pub fn draw_search_icon(batch: &mut Batch, cx: f32, cy: f32, d: f32, col: Rgba) {
    let (gx, gy, r) = (cx - 1.8 * d, cy - 1.8 * d, 6.2 * d);
    batch.outline_raw(Rect::new(gx - r, gy - r, r * 2.0, r * 2.0), col, r, 2.0 * d);
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let (a, b) = (r + 0.4 * d, r + 6.4 * d);
    batch.stroke(gx + a * k, gy + a * k, gx + b * k, gy + b * k, 2.4 * d, col);
}

/// The bar itself: glass, the big shadow.
pub fn draw_bar(batch: &mut Batch, pal: &Palette, d: f32, bar: Rect, fill: Fill, under: u32) {
    glass_surface(batch, pal, d, bar, bar.h * 0.5, fill, under, true);
}

/// The tab bar's chosen mark. Modern with Frosted glass on: the same small lens as the
/// segmented control's thumb, quiet at rest, lifting while the mark travels between tabs. `fade`
/// 0..1 takes it away by the shader's own materialise. Otherwise the flat tinted pill. The icons
/// and words are laid over it afterwards, crisp.
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_mark(batch: &mut Batch, motion: &mut crate::motion::Motion, pal: &Palette, d: f32, mark: Rect, zone: Rect, fade: f32, moving: bool) {
    if pal.round && motion.lens_on() {
        if fade <= 0.002 {
            return;
        }
        // The lift is remembered by the bar, which stays put, not by the mark, which moves: one
        // lift then lasts the mark's whole trip.
        let lift = motion.lift_mark((zone.x, zone.y, zone.w, zone.h), moving);
        let capsule = chosen_capsule(pal);
        draw_mark(batch, pal, d, mark, lift, fade, lens_body_on_glass(pal), &MarkRest { colour: capsule.with_alpha(fade), dark: 0.0, alpha: 1.0, blur: 1.0, shadow: None });
        return;
    }
    let fill = if pal.round { chosen_capsule(pal).with_alpha(fade) } else { on_fill(pal).with_alpha(on_fill(pal).0[3] * fade) };
    batch.rect(mark, fill, mark.h * 0.5);
}

/// The dim behind a sheet, dialog or menu.
pub fn draw_scrim(batch: &mut Batch, pal: &Palette, screen: Rect) {
    batch.rect(screen, Rgba::hex(pal.scrim).with_alpha(pal.scrim_alpha), 0.0);
}


/// Points along an arc of the 24 grid: centre, radius, from and to (radians, clockwise from
/// the right), in `n` steps.
pub fn arc_pts(cx: f32, cy: f32, r: f32, a0: f32, a1: f32, n: usize) -> Vec<(f32, f32)> {
    (0..=n).map(|i| {
        let a = a0 + (a1 - a0) * i as f32 / n as f32;
        (cx + r * a.cos(), cy + r * a.sin())
    }).collect()
}

/// Draws `icon` centred at (`cx`, `cy`), `size` wide, in `col`. The strokes are 1.9 on the


/// What a solid copy of the glass looks like over `under`, for drawing icon gaps in it.
pub fn glass_over(pal: &Palette, under: u32) -> u32 {
    let a = pal.glass_alpha;
    let mix = |sh: u32| (((pal.glass >> sh) & 0xFF) as f32 * a + ((under >> sh) & 0xFF) as f32 * (1.0 - a)).round() as u32;
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palette::{MODERN_DARK, MODERN_LIGHT};

    #[test]
    fn small_controls_use_the_boards_lifts_shadow_in_each_theme() {
        assert_eq!(shadow_parts(&MODERN_DARK, false), (4.0, 12.0, 0.32), "dark: 0 4px 12px .32");
        assert_eq!(shadow_parts(&MODERN_LIGHT, false), (3.0, 10.0, 0.12 * 0.55), "light: 3 down, 10 soft, lighter");
        assert_eq!(shadow_parts(&MODERN_LIGHT, true), (10.0, 28.0, 0.14), "bars keep --lift");
    }

    #[test]
    fn a_held_covers_shadow_is_fainter_and_closer_on_the_light_page() {
        let ((down_d, soft_d, s_d), (down_l, soft_l, s_l)) = (lifted_shadow(true), lifted_shadow(false));
        assert_eq!((down_d, soft_d, s_d), (18.0, 20.0, 0.45), "the dark page keeps its shadow");
        assert!(s_l < 0.2 && down_l < 12.0 && soft_l == soft_d, "light: {down_l} down at {s_l}");
    }

    #[test]
    fn a_glass_switch_knobs_shadow_is_fainter_on_the_light_page() {
        assert_eq!(knob_shadow(&MODERN_DARK), 0.25, "the dark page keeps its shadow");
        assert!((0.10..=0.16).contains(&knob_shadow(&MODERN_LIGHT)), "light: {}", knob_shadow(&MODERN_LIGHT));
    }
}
