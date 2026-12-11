//! Sheets, dialogs and the message pill (Modern): a sheet rises from the bottom of the screen, a
//! dialog or a toast forms in place, the dim behind fades with them. What was drawn is moved and
//! faded as pictures, from where the piece began in the batch. Copied from Holo Manga's
//! `overlay_motion.rs` at cdd0338. Holo Manga keeps the last drawn picture to replay it while a
//! piece closes (its state is already gone); the kit's caller keeps passing the piece's spec while
//! `form` falls, so every frame is drawn live and nothing is kept or allocated here.

use crate::motion::sstep;
use crate::screen::Screen;
use holo_glass_draw::batch::{Batch, Instance, KIND_GLASS, KIND_SHAPE};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    /// Rises from the bottom edge.
    Sheet,
    /// Forms where it is: grows a little from its middle while it fades in.
    Form,
}

/// How far a form-in-place thing starts from its full size.
pub const FORM_FROM: f32 = 0.94;

fn is_dim(i: &Instance, w: f32, h: f32) -> bool {
    i.rect[2] >= w * 0.98 && i.rect[3] >= h * 0.98
}

/// The box round everything but the dim: (left, top, right, bottom).
pub fn bounds(items: &[Instance], w: f32, h: f32) -> Option<[f32; 4]> {
    let mut b: Option<[f32; 4]> = None;
    for i in items.iter().filter(|i| !is_dim(i, w, h) && i.rect[2] > 0.0 && i.rect[3] > 0.0) {
        let r = [i.rect[0], i.rect[1], i.rect[0] + i.rect[2], i.rect[1] + i.rect[3]];
        b = Some(match b {
            None => r,
            Some(o) => [o[0].min(r[0]), o[1].min(r[1]), o[2].max(r[2]), o[3].max(r[3])],
        });
    }
    b
}

/// A sheet is what reaches the bottom of the screen; the rest forms in place.
pub fn style_of(items: &[Instance], screen: &Screen, force_form: bool) -> Style {
    if force_form {
        return Style::Form;
    }
    match bounds(items, screen.w, screen.h) {
        Some(b) if b[3] >= screen.h - screen.bot_ins - 24.0 * screen.d && b[1] > screen.h * 0.25 => Style::Sheet,
        _ => Style::Form,
    }
}

/// How much of the glass body (blur, tint, light edge, shadow) is there at `form`: it forms first.
fn body_of(form: f32) -> f32 {
    sstep(0.0, 0.6, form)
}

/// How much of what is written or drawn on the body (words, buttons, icons) is there: it arrives
/// only once the body is whole, and on leaving goes first. Never a frame of readable words over
/// a page still showing sharp through half-formed glass.
fn words_of(form: f32) -> f32 {
    sstep(0.65, 1.0, form)
}

/// The glass body of the overlay: its big piece of glass (not a button) and the shadow under it.
fn is_body(i: &Instance, b: [f32; 4]) -> bool {
    let area = |w: f32, h: f32| w.max(0.0) * h.max(0.0);
    let glass = i.params[3] == KIND_GLASS && area(i.rect[2], i.rect[3]) >= 0.5 * area(b[2] - b[0], b[3] - b[1]);
    let shadow = i.params[3] == KIND_SHAPE && i.params[2] > 0.0 && i.params[1] == 0.0;
    glass || shadow
}

/// The overlay has a body of real (blurring) glass: the page shows through it.
pub fn has_glass_body(items: &[Instance], b: [f32; 4]) -> bool {
    items.iter().any(|i| is_real_glass(i) && is_body(i, b))
}

/// Glass that bends and blurs the page behind it (not the flat twin, which fades by colour).
fn is_real_glass(i: &Instance) -> bool {
    i.params[3] == KIND_GLASS && i.extra[2] < 0.5
}

/// `i` as it is at `form` (0 gone, 1 whole), every piece fading together.
pub fn at_form(i: Instance, form: f32, style: Style, reduced: bool, b: [f32; 4], w: f32, h: f32) -> Instance {
    at_form_with(i, form, style, reduced, b, w, h, false)
}

/// `at_form`; with `stagger` (the overlay's body is real glass, which the page shows through)
/// the body forms first and the words and buttons come after it.
#[allow(clippy::too_many_arguments)]
pub fn at_form_with(mut i: Instance, form: f32, style: Style, reduced: bool, b: [f32; 4], w: f32, h: f32, stagger: bool) -> Instance {
    let dim = is_dim(&i, w, h);
    let mut sheet = false;
    if !reduced && !dim {
        match style {
            Style::Sheet => {
                // The sheet itself does not fade: it rises (its edge is the first thing seen).
                i.rect[1] += (1.0 - form) * (h - b[1]);
                sheet = true;
            }
            Style::Form => {
                let s = FORM_FROM + (1.0 - FORM_FROM) * form;
                let (cx, cy) = ((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
                i.rect[0] = cx + (i.rect[0] - cx) * s;
                i.rect[1] = cy + (i.rect[1] - cy) * s;
                i.rect[2] *= s;
                i.rect[3] *= s;
                i.params[0] *= s;
            }
        }
    }
    let a = if sheet {
        1.0
    } else if dim || !stagger {
        form
    } else if is_body(&i, b) {
        body_of(form)
    } else {
        words_of(form)
    };
    fade(i, a)
}

/// `i` at `a` (0 gone, 1 whole) where it stands. Real glass forms the way glass does: the shader
/// eases in its bend, tint and light edge (`materialise`) and, for a pane, the blurred body
/// itself (`params[1]`, how much of the body is held back), so the pane does not pop in whole
/// on the first frame. Everything else (and flat glass, which also scales its light edge) fades
/// by its colour.
pub fn fade(mut i: Instance, a: f32) -> Instance {
    if i.params[3] == KIND_GLASS {
        // Glass's light edge is added by the shader on top of its colour, so every kind of glass
        // scales it by `materialise` (flat glass also fades its colour, below).
        i.uv[1] *= a;
        if is_real_glass(&i) {
            if i.params[2] < 0.5 {
                i.params[1] = 1.0 - a;
            }
            return i;
        }
    }
    for c in &mut i.color {
        *c *= a;
    }
    i
}

/// What was drawn in `from..to` (a page's bars), forming or leaving in place at `a`.
pub fn fade_range(batch: &mut Batch, from: usize, to: usize, a: f32) {
    if a < 0.999 && to > from {
        batch.map_range(from, to, |i| fade(i, a));
    }
}


/// Moves and fades what the batch holds from `from` on (a piece's scrim, glass, words and
/// buttons) to where it is at `form`. Whole (`form` at 1) it does nothing at all. `force_form`
/// makes it a form-in-place piece (a toast is never a sheet). Classic and the caller's choice not
/// to animate: the caller does not call it.
pub fn finish(batch: &mut Batch, from: usize, form: f32, screen: &Screen, reduced: bool, force_form: bool) {
    let to = batch.len();
    if form >= 0.999 || to <= from {
        return;
    }
    let (w, h) = (screen.w, screen.h);
    let Some(b) = bounds(batch.range(from, to), w, h) else { return };
    let style = style_of(batch.range(from, to), screen, force_form);
    let stagger = has_glass_body(batch.range(from, to), b);
    batch.map_range(from, to, |i| at_form_with(i, form, style, reduced, b, w, h, stagger));
}

#[cfg(test)]
mod tests {
    use super::*;
    use holo_glass_draw::{Rect, Rgba};

    const SCREEN: Screen = Screen { w: 1080.0, h: 2400.0, d: 3.0, top_ins: 72.0, bot_ins: 48.0, keyboard_h: 0.0 };

    /// A dim over the whole screen and a panel; `panel` is where the panel is.
    fn drawn(panel: Rect) -> Batch {
        let mut b = Batch::new();
        b.rect(Rect::new(0.0, 0.0, 1080.0, 2400.0), Rgba::hex(0x000000).with_alpha(0.6), 0.0);
        b.rect(panel, Rgba::hex(0xffffff), 20.0);
        b
    }

    #[test]
    fn what_reaches_the_bottom_is_a_sheet_and_the_rest_forms_in_place() {
        let sheet = drawn(Rect::new(0.0, 1500.0, 1080.0, 900.0));
        let dialog = drawn(Rect::new(100.0, 900.0, 880.0, 500.0));
        assert_eq!(style_of(sheet.instances(), &SCREEN, false), Style::Sheet);
        assert_eq!(style_of(dialog.instances(), &SCREEN, false), Style::Form);
        assert_eq!(style_of(sheet.instances(), &SCREEN, true), Style::Form, "the pill is never a sheet");
    }

    #[test]
    fn a_sheet_rises_from_below_and_the_dim_only_fades() {
        let b = drawn(Rect::new(0.0, 1500.0, 1080.0, 900.0));
        let it = b.instances();
        let bb = bounds(it, 1080.0, 2400.0).unwrap();
        let (dim, panel) = (it[0], it[1]);
        let gone = at_form(panel, 0.0, Style::Sheet, false, bb, 1080.0, 2400.0);
        assert!(gone.rect[1] >= 2400.0 - 0.01, "fully below the screen");
        let half_dim = at_form(dim, 0.5, Style::Sheet, false, bb, 1080.0, 2400.0);
        assert_eq!((half_dim.rect, half_dim.color[3]), (dim.rect, dim.color[3] * 0.5), "the dim stays and fades");
        assert_eq!(at_form(panel, 1.0, Style::Sheet, false, bb, 1080.0, 2400.0), panel);
    }

    #[test]
    fn a_dialog_grows_a_little_from_its_middle_while_it_fades_in() {
        let b = drawn(Rect::new(100.0, 900.0, 880.0, 500.0));
        let it = b.instances();
        let bb = bounds(it, 1080.0, 2400.0).unwrap();
        let start = at_form(it[1], 0.0, Style::Form, false, bb, 1080.0, 2400.0);
        assert_eq!(start.color[3], 0.0);
        assert!((start.rect[2] - 880.0 * FORM_FROM).abs() < 0.01);
        let centre = |r: [f32; 4]| (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5);
        assert_eq!(centre(start.rect), centre(it[1].rect), "grows about its middle");
    }

    fn glass_panel(flat: bool) -> Instance {
        let mut b = Batch::new();
        let r = Rect::new(100.0, 900.0, 880.0, 500.0);
        let live = holo_glass_draw::glass::Live::default();
        if flat {
            b.glass_flat(r, 40.0, [0.1, 0.1, 0.1, 0.6], true, 3.0, live);
        } else {
            b.glass(r, 40.0, [0.1, 0.1, 0.1, 0.4], true, 3.0, live);
        }
        b.instances()[0]
    }

    #[test]
    fn real_glass_forms_by_its_own_materialise_and_flat_glass_fades_by_colour() {
        let bb = [100.0, 900.0, 980.0, 1400.0];
        let g = glass_panel(false);
        let half = at_form(g, 0.5, Style::Form, false, bb, 1080.0, 2400.0);
        assert!((half.uv[1] - 0.5).abs() < 1e-6 && (half.params[1] - 0.5).abs() < 1e-6, "{:?}", half);
        assert_eq!(half.color, g.color, "the tint is the shader's to ease in");
        let reduced = at_form(g, 0.5, Style::Form, true, bb, 1080.0, 2400.0);
        assert_eq!((reduced.rect, reduced.uv[1]), (g.rect, 0.5), "reduced motion: no travel, the same ease");
        let f = glass_panel(true);
        let fh = at_form(f, 0.5, Style::Form, false, bb, 1080.0, 2400.0);
        assert!((fh.color[3] - f.color[3] * 0.5).abs() < 1e-6, "flat glass fades its colour");
    }

    /// The body forms first and the words and buttons arrive once it is whole.
    #[test]
    fn the_body_forms_first_and_the_words_arrive_once_it_is_whole() {
        let mut b = Batch::new();
        let live = holo_glass_draw::glass::Live::default();
        b.rect(Rect::new(0.0, 0.0, 1080.0, 2400.0), Rgba::hex(0x000000).with_alpha(0.6), 0.0);
        b.glass(Rect::new(100.0, 900.0, 880.0, 500.0), 40.0, [0.1, 0.1, 0.1, 0.4], true, 3.0, live);
        b.rect(Rect::new(200.0, 950.0, 300.0, 40.0), Rgba::hex(0xffffff), 0.0);
        let items = b.instances().to_vec();
        let bb = bounds(&items, 1080.0, 2400.0).unwrap();
        let at = |f: f32| -> Vec<Instance> { items.iter().map(|i| at_form_with(*i, f, Style::Form, false, bb, 1080.0, 2400.0, true)).collect() };
        for f in [0.1_f32, 0.3, 0.5, 0.64] {
            assert_eq!(at(f)[2].color[3], 0.0, "form {f}: no word yet");
        }
        assert!(at(0.3)[1].uv[1] > 0.1 && at(0.3)[1].uv[1] < 0.9, "the body is on its way");
        let v = at(0.825);
        assert!(v[2].color[3] > 0.2 && v[2].color[3] < 0.8, "the words are half there later");
        assert_eq!(at(1.0)[2].color[3], items[2].color[3]);
    }

    #[test]
    fn reduced_motion_only_fades() {
        let b = drawn(Rect::new(0.0, 1500.0, 1080.0, 900.0));
        let it = b.instances();
        let bb = bounds(it, 1080.0, 2400.0).unwrap();
        let p = at_form(it[1], 0.4, Style::Sheet, true, bb, 1080.0, 2400.0);
        assert_eq!(p.rect, it[1].rect);
        assert!((p.color[3] - 0.4).abs() < 1e-6);
    }

    #[test]
    fn finish_moves_what_was_drawn_from_a_place_and_does_nothing_whole() {
        let mut b = drawn(Rect::new(0.0, 1500.0, 1080.0, 900.0));
        let before = b.instances().to_vec();
        finish(&mut b, 0, 1.0, &SCREEN, false, false);
        assert_eq!(b.instances(), &before[..], "whole: untouched");
        finish(&mut b, 0, 0.5, &SCREEN, false, false);
        assert!(b.instances()[1].rect[1] > 1500.0, "still on its way up");
        let mut c = drawn(Rect::new(0.0, 1500.0, 1080.0, 900.0));
        let n = c.len();
        finish(&mut c, n, 0.5, &SCREEN, false, false);
        assert_eq!(c.instances(), &before[..], "nothing drawn from there: nothing moved");
    }

    #[test]
    fn bars_drawn_in_a_range_form_in_place_glass_by_materialise_and_the_rest_by_colour() {
        let mut b = Batch::new();
        b.rect(Rect::new(0.0, 0.0, 10.0, 10.0), Rgba::hex(0xffffff), 0.0);
        let from = b.len();
        b.rect(Rect::new(20.0, 20.0, 10.0, 10.0), Rgba::hex(0xffffff), 0.0);
        b.glass(Rect::new(40.0, 40.0, 200.0, 60.0), 30.0, [0.1, 0.1, 0.1, 0.4], true, 3.0, holo_glass_draw::glass::Live::default());
        let before: Vec<Instance> = b.instances().to_vec();
        let n = b.len();
        fade_range(&mut b, from, n, 0.5);
        let after = b.instances();
        assert_eq!(after[0], before[0]);
        assert!((after[1].color[3] - before[1].color[3] * 0.5).abs() < 1e-6);
        assert_eq!((after[2].uv[1], after[2].params[1], after[2].color), (0.5, 0.5, before[2].color));
    }
}
