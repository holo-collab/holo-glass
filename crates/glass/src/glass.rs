//! Drawing for Modern's glass: the primitives every piece is made from. Copied from Holo
//! Manga's `glass.rs` at cdd0338 without the pieces (those live with their own layouts).
//! Glass is drawn three ways: frosted (the blurred page behind it, for bars the page scrolls
//! under), tinted (the glass colour over the page, for controls that sit on plain page), and
//! solid (the glass colour alone, when glass is off).

use crate::glass_parts as gp;
use crate::palette::{Palette, Role};
use crate::theme::Fill;
use crate::ui_parts::label_baseline;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;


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
            Fill::Frost => batch.rect(rect, Rgba::hex(pal.glass), radius),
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
            // A big piece in the light theme (the tab bar) frosts wide, so pale gaps between covers do not show as bands.
            batch.glass_frosted(rect, radius, t, dark, d, live, if big && !dark { holo_glass_draw::glass::LIGHT_BAR_FROST } else { 0.0 });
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
    Rgba::hex(if pal.square { 0x282828 } else if is_dark(pal) { 0x38383A } else { 0xE9E9EE })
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

/// Swollen horizontal stadium rect of the lifted iOS Liquid Glass tab/segmented droplet.
fn tab_lens_rect(mark: Rect, lift: f32) -> Rect {
    let lift = lift.clamp(0.0, 1.0);
    let (grow_x, grow_y) = if mark.w >= mark.h {
        ((0.28 * lift).min((mark.h * 0.50 / mark.w.max(1.0)) * lift), 0.22 * lift)
    } else {
        (0.22 * lift, (0.28 * lift).min((mark.w * 0.50 / mark.h.max(1.0)) * lift))
    };
    Rect::new(
        mark.x - mark.w * grow_x * 0.5,
        mark.y - mark.h * grow_y * 0.5,
        mark.w * (1.0 + grow_x),
        mark.h * (1.0 + grow_y),
    )
}

/// Under-lens drop shadow for the lifted navbar/segmented droplet. Call this BEFORE drawing
/// tab icons and labels so the shadow sits on the bar track beneath them, never dimming them.
pub fn draw_tab_lens_shadow(batch: &mut Batch, pal: &Palette, d: f32, mark: Rect, lift: f32, fade: f32) {
    if lift <= MARK_LIFT_MIN || fade <= 0.002 {
        return;
    }
    let lift = lift.clamp(0.0, 1.0);
    let r = tab_lens_rect(mark, lift);
    let rad = r.w.min(r.h) * 0.5;
    let dark = is_dark(pal);
    let soft = 10.0 * d;
    let sh_a = (if dark { 0.42 } else { 0.18 }) * lift * fade;
    if sh_a > 0.002 {
        batch.glow(Rect::new(r.x, r.y + 3.0 * d, r.w, r.h), Rgba::hex(pal.shadow).with_alpha(sh_a), rad, soft);
    }
}

/// Swollen clear iOS Liquid Glass droplet drawn OVER the navbar's bar + icons + labels while
/// `lift > MARK_LIFT_MIN`. Expands into a plump stadium pill (+28% wide, +22% tall so its
/// top/bottom edges sit subtly proud of the bar track) and refracts + magnifies + disperses
/// (in `Full` at 1:1 native resolution) or layers a crisp specular sheen (in `Lite`/`Fast`)
/// over the icons & labels beneath it. Call `draw_tab_lens_shadow` before icons/labels so the
/// shadow never dims them.
pub fn draw_tab_lens_overlay(batch: &mut Batch, pal: &Palette, d: f32, mark: Rect, lift: f32, fade: f32) {
    if lift <= MARK_LIFT_MIN || fade <= 0.002 {
        return;
    }
    let lift = lift.clamp(0.0, 1.0);
    let r = tab_lens_rect(mark, lift);
    let rad = r.w.min(r.h) * 0.5;
    let dark = is_dark(pal);
    // Crystal-clear glass tint: keep the interior transparent so icons & refraction stay vivid.
    let tint = if dark { [0.16, 0.18, 0.22, 0.05] } else { [1.0, 1.0, 1.0, 0.07] };
    batch.glass_tab_overlay(r, rad, tint, dark, d, LENS_BASE + 0.35 * lift, lift, fade);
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
pub fn draw_sheet_frame(batch: &mut Batch, pal: &Palette, d: f32, sheet: Rect, _fill: Fill, under: u32) {
    // Like the question box, a sheet reads as solid: the blurred covers behind it never show through its rows, whatever
    // Frosted glass says (the light rim stays).
    glass_surface(batch, pal, d, sheet, gp::SHEET_R_DP * d, Fill::Solid, under, true);
    batch.rect(gp::sheet_grab(sheet, d), Rgba::hex(pal.off).with_alpha(pal.off_alpha), 2.5 * d);
}

/// The glass of a confirmation box.
pub fn draw_dialog_frame(batch: &mut Batch, pal: &Palette, d: f32, b: Rect, _fill: Fill, under: u32) {
    // The kit's alert reads as solid: the page behind never shows through it, whatever Frosted glass says
    // (the light rim stays).
    glass_surface(batch, pal, d, b, gp::DIALOG_R_DP * d, Fill::Solid, under, true);
}

/// The glass of a menu while it grows out of (or shrinks back into) its button: `m` is the shape
/// from `motion::menu_shape`.
#[allow(clippy::too_many_arguments)]
pub fn draw_menu_frame_live(batch: &mut Batch, pal: &Palette, d: f32, m: Rect, radius: f32, fill: Fill, under: u32, live: holo_glass_draw::glass::Live) {
    glass_surface_live(batch, pal, d, m, radius, fill, under, true, live);
}

/// A rule between groups of a menu, inset from the menu edges so it stays clear of the rounded rim.
pub fn draw_menu_rule(batch: &mut Batch, pal: &Palette, d: f32, menu: Rect, y: f32, alpha: f32) {
    let inset = gp::ROW_PAD_X_DP * d;
    let w = (menu.w - 2.0 * inset).max(0.0);
    if w > 0.0 {
        batch.rect(Rect::new(menu.x + inset, y + 4.0 * d, w, d), Rgba::hex(pal.text).with_alpha(0.08 * alpha), 0.0);
    }
}

/// The kit's search field: a plain capsule in the neutral field grey (no glass, no rim, no
/// shadow), `strength` 0..1 while it grows out of its button. Its words and magnifier are laid
/// over it by the caller.
pub fn draw_search_field(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, radius: f32, strength: f32) {
    batch.rect(rect, Rgba::hex(pal.raised).with_alpha(strength), radius);
    if !pal.round || pal.square {
        batch.outline(rect, Rgba::hex(pal.row_div).with_alpha(strength), 0.0, d);
    }
}

/// One shared text-field shell: Modern's neutral capsule (or `radius`), Classic's flat well with its
/// accent underline.
pub fn draw_text_field(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, radius: f32, strength: f32) {
    if !pal.square {
        draw_search_field(batch, pal, d, rect, radius, strength);
    } else {
        batch.rect(rect, Rgba::hex(pal.bg).with_alpha(strength), 0.0);
        batch.rect(Rect::new(rect.x, rect.y + rect.h - 2.0 * d, rect.w, 2.0 * d), Rgba::hex(pal.accent).with_alpha(strength), 0.0);
    }
}

/// The kit's clear mark: a round grey disc (18 dp) with a small cross cut out of it in the field's
/// own grey, centred at (`cx`, `cy`).
pub fn draw_clear_disc(batch: &mut Batch, pal: &Palette, d: f32, cx: f32, cy: f32) {
    if !pal.round || pal.square {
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
    if (pal.square || !pal.round) && bar.x.abs() < 1.0 {
        batch.rect(Rect::new(bar.x, bar.y, bar.w, bar.h + 400.0 * d), Rgba::hex(pal.glass), 0.0);
        batch.rect(Rect::new(bar.x, bar.y, bar.w, d), Rgba::hex(pal.glass_edge).with_alpha(pal.glass_edge_alpha.max(0.6)), 0.0);
        return;
    }
    glass_surface(batch, pal, d, bar, bar.h * 0.5, fill, under, true);
}

/// The tab bar's chosen mark. Modern with Frosted glass on: the same small lens as the
/// segmented control's thumb, quiet at rest, lifting while the mark travels between tabs. `fade`
/// 0..1 takes it away by the shader's own materialise. Otherwise the flat tinted pill. The icons
/// and words are laid over it afterwards, crisp.
#[allow(clippy::too_many_arguments)]
pub fn draw_tab_mark(batch: &mut Batch, motion: &mut crate::motion::Motion, pal: &Palette, d: f32, mark: Rect, zone: Rect, fade: f32, moving: bool) {
    if pal.round && !pal.square && motion.lens_on() {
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

/// The words of a chip at rest: the soft grey, but on the light page a step darker, so they pass
/// 4.5 to 1 on the chip's own grey (the soft grey is 2.7 there).
pub fn chip_rest_ink(pal: &Palette) -> u32 {
    if is_dark(pal) || !pal.round { pal.sub } else { 0x636366 }
}

/// Hint / placeholder words inside filled neutral fields (paste, search, setup, sidebar footer):
/// `0x636366` on the light page (4.79:1 on `raised`, 4.52:1 on `side_tone`), `pal.sub` in dark and Classic.
pub fn field_hint_ink(pal: &Palette) -> u32 {
    if !is_dark(pal) { 0x636366 } else { pal.sub }
}

/// The fill of a button that sits inside a row or a card (Modern): the kit's quiet neutral
/// "filled" capsule, a little darker than the card in light and a little lighter in dark.
pub fn nested_fill(pal: &Palette) -> u32 {
    pal.raised
}

/// The body of a button inside a list row or a card: flat.
pub fn draw_nested_body(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, fill: Option<u32>) {
    if !pal.round || pal.square {
        if let Some(fill) = fill {
            batch.rect(rect, Rgba::hex(fill), 0.0);
        } else {
            batch.rect(rect, Rgba::hex(0x242424), 0.0);
            batch.outline(rect, Rgba::hex(pal.row_div), 0.0, d);
        }
        return;
    }
    batch.rect(rect, Rgba::hex(fill.unwrap_or_else(|| nested_fill(pal))), rect.h * 0.5);
}

/// Centres a button label in `rect` at `role`'s size and ink, clipped to its inner width.
#[allow(clippy::too_many_arguments)]
pub fn draw_button_label(gl: &Gl, r: &mut Renderer, batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, label: &str, role: Role, col: Rgba) {
    let em = pal.px(role, d);
    let room = (rect.w - 8.0 * d).max(8.0);
    let w = r.measure(label, em, room, pal.weight(role));
    r.text(gl, batch, label, rect.x + (rect.w - w) * 0.5, label_baseline(rect.y, rect.h, em), em, room, col, pal.weight(role));
}

/// Classic's flat square switch in `sw`, at `on_t` between off (0) and on (1).
pub fn draw_square_switch(batch: &mut Batch, pal: &Palette, d: f32, sw: Rect, on_t: f32) {
    let mixc = |a: u32, b: u32| {
        let (a, b) = (Rgba::hex(a), Rgba::hex(b));
        Rgba([a.0[0] + (b.0[0] - a.0[0]) * on_t, a.0[1] + (b.0[1] - a.0[1]) * on_t, a.0[2] + (b.0[2] - a.0[2]) * on_t, 1.0])
    };
    batch.rect(sw, mixc(pal.placeholder, pal.accent), 0.0);
    batch.outline(sw, Rgba::hex(pal.sub), 0.0, 1.5 * d);
    let pad = 3.0 * d;
    let kw = sw.h - 2.0 * pad;
    let kx = sw.x + pad + (sw.w - kw - 2.0 * pad) * on_t;
    batch.rect(Rect::new(kx, sw.y + pad, kw, kw), mixc(pal.sub, pal.text), 0.0);
}

/// A padlock (a body and a shackle), `M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3`, 20 dp.
pub fn draw_lock(batch: &mut Batch, cx: f32, cy: f32, d: f32, col: Rgba) {
    let k = 20.0 * d / 24.0;
    let w = 1.9 * k;
    batch.outline_raw(Rect::new(cx - 6.0 * k, cy - 1.0 * k, 12.0 * k, 9.0 * k), col, 1.5 * k, w);
    batch.rect(Rect::new(cx - 3.5 * k - w * 0.5, cy - 4.0 * k, w, 3.2 * k), col, w * 0.5);
    batch.rect(Rect::new(cx + 3.5 * k - w * 0.5, cy - 4.0 * k, w, 3.2 * k), col, w * 0.5);
    batch.outline_raw(Rect::new(cx - 3.5 * k, cy - 7.5 * k, 7.0 * k, 7.0 * k), col, 3.5 * k, w);
}

/// What a scrolled header does to the page under it: the page behind it blurred and washed with its own colour.
#[allow(clippy::too_many_arguments)]
pub fn draw_header_edge(batch: &mut Batch, _pal: &Palette, rect: Rect, solid: f32, row_bottom: f32, ease: f32, status: f32, frosted: bool, page: u32, amount: f32) {
    if frosted {
        let a = amount.clamp(0.02, 1.0);
        let solid_row = row_bottom > status && status > 0.0;
        if !(solid_row && a >= 0.999) {
            batch.frost_fade(rect, Rgba::hex(page).with_alpha(a), solid);
        }
        if solid_row {
            batch.rect(Rect::new(rect.x, rect.y, rect.w, row_bottom), Rgba::hex(page).with_alpha(a), 0.0);
            draw_edge_fade_at(batch, rect.x, rect.w, rect.y + row_bottom, rect.y + row_bottom + ease, page, a);
        }
    } else {
        batch.rect(Rect::new(rect.x, rect.y, rect.w, row_bottom), Rgba::hex(page), 0.0);
    }
}

/// The title row of a scrolled header on a phone with no tall status area.
pub fn draw_header_row_solid(batch: &mut Batch, rect: Rect, row_bottom: f32, ease: f32, page: u32, amount: f32) {
    let a = amount.clamp(0.02, 1.0);
    batch.rect(Rect::new(rect.x, rect.y, rect.w, row_bottom), Rgba::hex(page).with_alpha(a), 0.0);
    draw_edge_fade_at(batch, rect.x, rect.w, rect.y + row_bottom, rect.y + row_bottom + ease, page, a);
}

/// How far content fades out before a header's lower edge and before the tab bar (dp), on every page.
pub const EDGE_FADE_DP: f32 = 24.0;

/// A soft edge for content passing under a bar.
pub fn draw_edge_fade(batch: &mut Batch, width: f32, from: f32, to: f32, page: u32) {
    draw_edge_fade_at(batch, 0.0, width, from, to, page, 1.0);
}

/// `draw_edge_fade` over the width `w` from `x`, at `strength` (0..1).
/// Emits a single GPU smoothstep gradient quad (`Batch::fade_y`) instead of dozens of 1px strips.
pub fn draw_edge_fade_at(batch: &mut Batch, x: f32, w: f32, from: f32, to: f32, page: u32, strength: f32) {
    let len = (to - from).abs();
    if len < 1.0 || strength <= 0.001 {
        return;
    }
    let y0 = from.min(to).round();
    let y1 = from.max(to).round();
    if y1 - y0 >= 0.5 {
        batch.fade_y(Rect::new(x, y0, w, y1 - y0), Rgba::hex(page).with_alpha(strength), to > from);
    }
}

/// A grouped card / container (`pal.r_card` in Modern, flat square in Classic).
pub fn draw_card(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect) {
    batch.rect(rect, Rgba::hex(pal.card), pal.r_card * d);
}

/// A 1 dp hairline divider from `x0` to `x1` at `y`.
pub fn draw_divider(batch: &mut Batch, pal: &Palette, d: f32, x0: f32, x1: f32, y: f32) {
    if x1 > x0 {
        batch.rect(Rect::new(x0, y, x1 - x0, d), Rgba::hex(pal.row_div), 0.0);
    }
}

/// A divider inside `card` starting at `from_x` and stopping `ROW_PAD_X_DP` short of `card`'s right edge.
pub fn draw_card_divider_from(batch: &mut Batch, pal: &Palette, d: f32, card: Rect, y: f32, from_x: f32) {
    let right = card.x + card.w - gp::ROW_PAD_X_DP * d;
    draw_divider(batch, pal, d, from_x, right, y);
}

/// A divider inside `card` inset `ROW_PAD_X_DP` from both left and right edges.
pub fn draw_card_divider(batch: &mut Batch, pal: &Palette, d: f32, card: Rect, y: f32) {
    draw_card_divider_from(batch, pal, d, card, y, card.x + gp::ROW_PAD_X_DP * d);
}

/// Selected/chosen row highlight (`radius_dp` in Modern, flat square in Classic), optionally clipped to `(top, foot)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_row_highlight(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, fill: Rgba, radius_dp: f32, clip_y: Option<(f32, f32)>) {
    let (y0, y1) = match clip_y {
        Some((top, foot)) => (rect.y.max(top), (rect.y + rect.h).min(foot)),
        None => (rect.y, rect.y + rect.h),
    };
    if y1 <= y0 {
        return;
    }
    let round = if pal.round { radius_dp * d } else { 0.0 };
    let (rt, rb) = match clip_y {
        Some((top, foot)) => (if rect.y < top { 0.0 } else { round }, if rect.y + rect.h > foot { 0.0 } else { round }),
        None => (round, round),
    };
    batch.rect_tb(Rect::new(rect.x, y0, rect.w, y1 - y0), fill, rt, rb);
}

/// Grey of trailing row marks (`>` and up/down pick arrows).
pub fn row_mark_colour(pal: &Palette) -> Rgba {
    if pal.round && !pal.square {
        Rgba::hex(if is_dark(pal) { 0x5A5A5E } else { 0xC4C4C6 })
    } else {
        Rgba::hex(pal.sub)
    }
}

/// Thin `>` chevron 6.5 wide x 11.5 tall whose tip is at `tip_x`.
pub fn draw_chevron_tip(batch: &mut Batch, tip_x: f32, cy: f32, d: f32, col: Rgba) {
    batch.stroke(tip_x - 6.5 * d + 0.9 * d, cy - 5.75 * d + 0.9 * d, tip_x - 0.9 * d, cy, 1.8 * d, col);
    batch.stroke(tip_x - 0.9 * d, cy, tip_x - 6.5 * d + 0.9 * d, cy + 5.75 * d - 0.9 * d, 1.8 * d, col);
}

/// Chevron centred on `(cx, cy)` for rows without a row grid.
pub fn draw_chevron_right(batch: &mut Batch, cx: f32, cy: f32, d: f32, col: Rgba) {
    draw_chevron_tip(batch, cx + 3.25 * d, cy, d, col);
}

/// Trailing row chevron in `row_mark_colour(pal)` inside `end`.
pub fn draw_row_chevron(batch: &mut Batch, pal: &Palette, d: f32, end: Rect) {
    draw_row_chevron_in(batch, d, end, row_mark_colour(pal));
}

/// Trailing row chevron in an explicit colour inside `end`.
pub fn draw_row_chevron_in(batch: &mut Batch, d: f32, end: Rect, col: Rgba) {
    draw_chevron_tip(batch, end.x + end.w - 12.0 * d, end.y + end.h * 0.5, d, col);
}

/// A 21 dp circular check badge with a subtle tinted fill and outline around `(cx, cy)`.
pub fn draw_check_circle(batch: &mut Batch, cx: f32, cy: f32, d: f32, col: Rgba) {
    batch.rect(Rect::new(cx - 10.5 * d, cy - 10.5 * d, 21.0 * d, 21.0 * d), col.with_alpha(0.18), 10.5 * d);
    batch.outline(Rect::new(cx - 10.5 * d, cy - 10.5 * d, 21.0 * d, 21.0 * d), col, 10.5 * d, 1.6 * d);
    draw_check(batch, cx, cy, 12.0 * d, 1.8 * d, col);
}

/// A rectangular checkbox (rounded by `round_dp` in Modern, square in Classic).
pub fn draw_checkbox(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, checked: bool, round_dp: f32) {
    let rad = if pal.round { round_dp * d } else { 0.0 };
    if checked {
        batch.rect(rect, Rgba::hex(pal.accent), rad);
        draw_check(batch, rect.x + rect.w * 0.5, rect.y + rect.h * 0.5, rect.h * 0.82, 2.2 * d, Rgba::hex(pal.on_accent));
    } else {
        batch.outline(rect, Rgba::hex(pal.sub), rad, 1.8 * d);
    }
}

/// A tri-state or filter tick box at left edge `x` centred vertically on `cy`: empty (`0`), ticked (`1`),
/// or excluded red cross (`2`).
pub fn draw_tri_tick(batch: &mut Batch, pal: &Palette, x: f32, cy: f32, d: f32, state: i32) {
    let b = Rect::new(x, cy - 9.0 * d, 18.0 * d, 18.0 * d);
    let rad = if pal.round { 9.0 * d } else { 0.0 };
    match state {
        1 => {
            batch.rect(b, Rgba::hex(pal.accent), rad);
            draw_check(batch, x + 9.0 * d, cy, 13.0 * d, 2.2 * d, Rgba::hex(pal.on_main));
        }
        2 => {
            batch.rect(b, Rgba::hex(pal.error_text), rad);
            batch.stroke(x + 5.0 * d, cy - 4.0 * d, x + 13.0 * d, cy + 4.0 * d, 2.2 * d, Rgba::hex(pal.on_main));
            batch.stroke(x + 13.0 * d, cy - 4.0 * d, x + 5.0 * d, cy + 4.0 * d, 2.2 * d, Rgba::hex(pal.on_main));
        }
        _ => batch.outline(b, Rgba::hex(pal.sub), rad, 1.8 * d),
    }
}

/// The mark on an empty cover or thumbnail: a small closed book.
pub fn draw_book_mark(batch: &mut Batch, pal: &Palette, rect: Rect) {
    let s = (rect.w.min(rect.h) * 0.34).clamp(6.0, 44.0);
    let (cx, cy) = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    let col = Rgba::hex(pal.sub).with_alpha(0.35);
    let (bw, bh) = (s * 0.74, s);
    let (x, y) = (cx - bw * 0.5, cy - bh * 0.5);
    let stroke = (s * 0.09).max(1.0);
    batch.outline(Rect::new(x, y, bw, bh), col, if pal.round { s * 0.12 } else { 0.0 }, stroke);
    batch.rect(Rect::new(x + bw * 0.24, y + bh * 0.26, bw * 0.52, stroke), col, 0.0);
}

/// Draws a cover or thumbnail: placeholder, book mark when the art is not in the atlas yet,
/// and the image itself at `rad` (square in Classic). Returns `true` if `key` was drawn.
pub fn draw_cover_thumb(r: &mut Renderer, batch: &mut Batch, pal: &Palette, rect: Rect, rad: f32, key: &str) -> bool {
    let rad = if pal.square || !pal.round { 0.0 } else { rad };
    if let Some(uv) = r.icon_uv(key) {
        batch.image(rect, uv, rad, 1.0);
        return true;
    }
    batch.rect(rect, Rgba::hex(pal.placeholder), rad);
    draw_book_mark(batch, pal, rect);
    false
}

/// The mark of a downloaded row: a grey circle with a tick (a state, not a choice).
pub fn draw_downloaded_mark(batch: &mut Batch, pal: &Palette, d: f32, cx: f32, cy: f32) {
    let s = 20.0 * d;
    let col = Rgba::hex(pal.sub);
    batch.outline(Rect::new(cx - s * 0.5, cy - s * 0.5, s, s), col, s * 0.5, 1.8 * d);
    draw_check(batch, cx, cy, 12.0 * d, 1.8 * d, col);
}

/// Wrapped-line message pill in `pill` with optional `action` pill.
#[allow(clippy::too_many_arguments)]
pub fn draw_message_pill_lines<S: AsRef<str>>(gl: &Gl, r: &mut Renderer, batch: &mut Batch, pal: &Palette, d: f32, pill: Rect, action: Option<Rect>, lines: &[S], action_label: &str, lead: f32, round: bool, fill: Fill, under: u32) {
    let radius = if round { (pill.h * 0.5).min(24.0 * d) } else { 0.0 };
    glass_surface(batch, pal, d, pill, radius, fill, under, true);
    let em = pal.px(Role::Chip, d);
    let room = (pill.w - 32.0 * d - lead).max(8.0);
    let ink = glass_ink(pal, false);
    let lh = 18.0 * d;
    let first = pill.y + (pill.h - lines.len().max(1) as f32 * lh) * 0.5;
    for (i, line) in lines.iter().enumerate() {
        r.text(gl, batch, line.as_ref(), pill.x + 16.0 * d + lead, label_baseline(first + i as f32 * lh, lh, em), em, room, ink, pal.weight(Role::Chip));
    }
    if let Some(a) = action {
        if pal.round && !pal.square && !is_dark(pal) {
            batch.rect(a, chosen_capsule(pal), a.h * 0.5);
        }
        let w = r.measure(action_label, em, a.w, pal.weight(Role::Chip));
        r.text(gl, batch, action_label, a.x + (a.w - w) * 0.5, label_baseline(a.y, a.h, em), em, a.w, Rgba::hex(pal.accent), pal.weight(Role::Button));
    }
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

#[cfg(test)]
mod fade_step_tests {
    use super::*;

    #[test]
    fn neighbouring_strips_of_an_edge_fade_differ_by_a_small_step() {
        for (len, strength) in [(24.0_f32 * 3.0, 1.0_f32), (24.0, 0.85), (72.0, 0.5)] {
            let mut b = Batch::new();
            draw_edge_fade_at(&mut b, 0.0, 100.0, 100.0, 100.0 + len, 0x000000, strength);
            assert_eq!(b.instances().len(), 1, "{len}: single analytical smoothstep fade quad");
            let inst = b.instances()[0];
            assert!((inst.color[3] - strength).abs() < 1e-5);
            assert!((inst.rect[3] - len).abs() < 1.0);
            assert!(inst.uv[0] > 0.5 && inst.uv[1] > 0.0);
        }
    }
}

#[cfg(test)]
mod classic_guard_tests {
    use super::*;
    use crate::palette::{CLASSIC, CLASSIC_DESK};

    #[test]
    fn classic_prominent_buttons_have_no_glass_rim_and_frost_stays_flat() {
        let mut b = Batch::new();
        crate::controls::draw_prominent_fill(&mut b, &CLASSIC_DESK, 2.0, Rect::new(0.0, 0.0, 120.0, 44.0), CLASSIC_DESK.main);
        assert_eq!(b.instances().len(), 1, "only the filled button rect, no white rim outline");
        assert_eq!(b.instances()[0].params[1], 0.0);

        for (name, pal) in [("classic", &CLASSIC), ("classic-desk", &CLASSIC_DESK)] {
            let mut b = Batch::new();
            glass_surface(&mut b, pal, 2.0, Rect::new(0.0, 0.0, 200.0, 60.0), 16.0, Fill::Frost, pal.bg, true);
            assert!(b.instances().iter().all(|i| i.params[3] == holo_glass_draw::batch::KIND_SHAPE), "{name}: Fill::Frost emits only shapes");
        }
    }

    #[test]
    fn classic_segmented_and_switch_snap_without_motion() {
        let mut m = crate::motion::Motion::new();
        m.set_theme(&crate::theme::Theme {
            look: crate::theme::Look::Classic,
            mode: crate::theme::ThemeMode::System,
            system_dark: true,
            frosted: true,
            reduce_motion: false,
        });
        m.begin_frame(7701, 0.0);
        let sw = Rect::new(10.0, 80.0, 128.0, 56.0);
        assert_eq!(m.knob_state(sw.x, sw.y, 0.0), (0.0, false));
        assert_eq!(m.knob_state(sw.x, sw.y, 1.0), (1.0, false));
        assert!(!m.moving(), "Classic segmented/switch leaves no moving spring");
    }
}
