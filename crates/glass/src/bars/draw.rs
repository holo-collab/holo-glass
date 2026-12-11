//! Drawing the top bar, tab bar, search field, toasts and progress in both looks, with their
//! motion. Copied from Holo Manga's `draw_ui.rs` (headers, the floating bar, the inline search),
//! `glass.rs` (bar, items, message pill) and `loading.rs` at cdd0338: every `&AppState` became the
//! `Ui` the caller passes in.

use super::{Progress, SearchField, SearchLayout, TabBar, TabBarLayout, Toast, TopBar, TOAST_MAX_LINES};
use crate::controls::{draw_glyph, draw_text_capsule, Glyph};
use crate::glass::{self, glass_ink, tab_ink};
use crate::glass_parts::{self as gp, HeaderKind, HeaderRects};
use crate::icons::{draw_icon, Icon, LineIcon, BAR_ICON_FILLED_DP};
use crate::motion::{menu_shape, sstep, tab_stretch, Channel};
use crate::overlays::overlay_motion;
use crate::palette::{over, sub_title_dp, Palette, Role};
use crate::text::wrap_note;
use crate::ui::Ui;
use crate::ui_parts::label_baseline;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};

/// Modern's round drawing (icons rounded, glass lit); Classic is the flat square desk.
fn kit(pal: &Palette) -> bool {
    pal.round && !pal.square
}

// ---- Top bar ----

/// One icon button's mark: the magnifier is Holo Manga's hand-drawn one, the rest the icon set's.
fn draw_header_icon(ui: &mut Ui, boxed: Rect, icon: Icon) {
    let (pal, d) = (ui.pal(), ui.d());
    let ink = glass_ink(pal, false);
    let (cx, cy) = (boxed.x + boxed.w * 0.5, boxed.y + boxed.h * 0.5);
    match icon {
        Icon::Line(LineIcon::Search) => glass::draw_search_icon(ui.batch, cx, cy, d, ink),
        Icon::Line(LineIcon::Filter) => glass::draw_filter_icon(ui.batch, cx, cy, d, ink),
        _ => draw_glyph(ui, boxed, Glyph::Icon(icon)),
    }
}

/// The header: a glass Back button and a 17 dp title on an opened page, or a 26 dp title on a tab
/// page, and at the right the icon buttons (one round, two or three in a capsule) and/or a text
/// capsule. `h` is `top_bar_layout`'s answer, laid out with the text button's measured width.
pub fn draw_top_bar(ui: &mut Ui, t: &TopBar, h: &HeaderRects) {
    draw_top_bar_with(ui, t, h, true);
}

/// The header once the page has scrolled under it: only its glass (Back and the buttons) stays,
/// blurring what is under it. The page's name has gone, as Holo Manga's does (its words fade out as
/// content comes under them, so they never sit on blurred covers).
pub fn draw_top_bar_scrolled(ui: &mut Ui, t: &TopBar, h: &HeaderRects) {
    draw_top_bar_with(ui, t, h, false);
}

fn draw_top_bar_with(ui: &mut Ui, t: &TopBar, h: &HeaderRects, title: bool) {
    // A header is a control of the page: a lens in it is painted where it is drawn.
    ui.batch.mark_controls();
    let (pal, d) = (ui.pal(), ui.d());
    let fill = ui.theme.control_fill();
    if let Some(lead) = h.lead {
        glass::draw_capsule(ui.batch, pal, d, lead, fill, pal.bg);
        glass::draw_back_chevron(ui.batch, lead.x + lead.w * 0.5, lead.y + lead.h * 0.5, d, glass_ink(pal, false));
    }
    // The title: the sub page's name steps down two, then four, to fit; a tab page's keeps its size.
    let role = if t.kind == HeaderKind::Opened { Role::SubTitle } else { Role::PageTitle };
    let em = if t.kind == HeaderKind::Opened {
        let w = ui.r.measure(t.title, pal.px(role, d), f32::MAX, pal.weight(role));
        sub_title_dp(pal.ty.size(role), w, h.title_room) * d
    } else {
        pal.px(role, d)
    };
    if title {
        let base = label_baseline(h.cy - gp::CONTROL_DP * d * 0.5, gp::CONTROL_DP * d, em);
        ui.r.text(ui.gl, ui.batch, t.title, h.title_x, base, em, h.title_room, Rgba::hex(pal.text), pal.weight(role));
    }
    // The controls at the right.
    match (t.icons.len(), t.text, h.trailing) {
        (0, Some(text), Some(_)) => draw_text_capsule(ui, h.boxes[0], text, fill),
        (n, None, Some(cap)) if n > 0 => {
            glass::draw_capsule(ui.batch, pal, d, cap, fill, pal.bg);
            for (b, icon) in h.boxes[..h.n_boxes].iter().zip(t.icons) {
                draw_header_icon(ui, *b, *icon);
            }
        }
        (_, Some(text), Some(_)) => {
            // A round icon button, then the text capsule.
            glass::draw_capsule(ui.batch, pal, d, h.boxes[0], fill, pal.bg);
            draw_header_icon(ui, h.boxes[0], t.icons[0]);
            draw_text_capsule(ui, h.boxes[1], text, fill);
        }
        _ => {}
    }
}

// ---- Tab bar ----

/// The floating bar: glass, the chosen mark at `form(TabX)` (a place between tabs while it
/// slides, stretched a little by its speed, on its tab when Reduce motion is on), and under it the
/// icons and words, the colour of each following how near the mark is. Modern's icons are filled,
/// Classic's are lines. The app aims `Channel::TabX` at the chosen column when the tab changes.
pub fn draw_tab_bar(ui: &mut Ui, t: &TabBar, l: &TabBarLayout) {
    // The bar is a control of the page: the mark's lens is painted in its place, under the icons
    // and words, not after them.
    ui.batch.mark_controls();
    let (pal, d) = (ui.pal(), ui.d());
    let bar = l.bar;
    let n = t.items.len().max(1);
    let reduced = ui.motion.reduced;
    glass::draw_bar(ui.batch, pal, d, bar, ui.theme.bar_fill(), pal.bg);
    let sel = if reduced { ui.motion.goal(Channel::TabX) } else { ui.motion.form(Channel::TabX) };
    let it0 = gp::bar_item(bar, 0, n, d);
    let stretch = tab_stretch(ui.motion.spring(Channel::TabX).v * it0.w / d, reduced) * d;
    let mark = Rect::new(it0.x + sel * it0.w - stretch * 0.5, it0.y, it0.w + stretch, it0.h);
    let travelling = !reduced && ui.motion.spring(Channel::TabX).is_moving();
    glass::draw_tab_mark(ui.batch, ui.motion, pal, d, mark, bar, 1.0, travelling);
    let em = pal.px(Role::NavLabel, d);
    let (ink, chosen) = (tab_ink(pal, false), tab_ink(pal, true));
    for (i, item) in t.items.iter().enumerate() {
        let cell = gp::bar_item(bar, i, n, d);
        let near = (1.0 - (sel - i as f32).abs()).clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * near;
        let col = Rgba([mix(ink.0[0], chosen.0[0]), mix(ink.0[1], chosen.0[1]), mix(ink.0[2], chosen.0[2]), 1.0]);
        let cx = cell.x + cell.w * 0.5;
        if item.label.is_empty() {
            draw_icon(ui.batch, item.icon, cx, cell.y + cell.h * 0.5, BAR_ICON_FILLED_DP * d, col, kit(pal));
        } else {
            let (icy, wtop) = gp::bar_item_content(cell, d);
            draw_icon(ui.batch, item.icon, cx, icy, BAR_ICON_FILLED_DP * d, col, kit(pal));
            let room = (cell.w - 4.0 * d).max(8.0);
            let tw = ui.r.measure(item.label, em, room, pal.weight(Role::NavLabel));
            ui.r.text(ui.gl, ui.batch, item.label, cx - tw * 0.5, label_baseline(wtop, gp::BAR_WORD_H_DP * d, em), em, room, col, pal.weight(Role::NavLabel));
        }
    }
}

/// Classic's tab strip: a solid strip to the foot of the screen with a line along its top,
/// the chosen tab marked by a 2 dp accent line, icons and words in the accent (chosen) or grey.
pub fn draw_classic_tab_bar(ui: &mut Ui, t: &TabBar, top: f32) {
    let (pal, d) = (ui.pal(), ui.d());
    let (w, h) = (ui.screen.w, ui.screen.h);
    ui.batch.rect(Rect::new(0.0, top, w, h - top), Rgba::hex(pal.bar), 0.0);
    ui.batch.rect(Rect::new(0.0, top, w, d), Rgba::hex(pal.div), 0.0);
    let n = t.items.len().max(1);
    let tw = w / n as f32;
    let em = pal.px(Role::NavLabel, d);
    for (i, item) in t.items.iter().enumerate() {
        let (x0, active) = (i as f32 * tw, i == t.chosen);
        let cx = x0 + tw * 0.5;
        if active {
            ui.batch.rect(Rect::new(x0, top, tw, 2.0 * d), Rgba::hex(pal.accent), 0.0);
        }
        let col = Rgba::hex(if active { pal.accent } else { pal.sub });
        draw_icon(ui.batch, item.icon, cx, top + 20.0 * d, 22.0 * d, col, false);
        let lw = ui.r.measure(item.label, em, tw - 4.0 * d, pal.weight(Role::NavLabel));
        ui.r.text(ui.gl, ui.batch, item.label, x0 + (tw - lw) * 0.5, top + 47.0 * d, em, tw - 4.0 * d, col, pal.weight(Role::NavLabel));
    }
}

// ---- Search field ----

/// The inline search: the round button that opens it at `grow` 0, the plain field at 1. In
/// between the field is one shape that grows out of its button (place, size and corner together,
/// its Back chevron and cross arriving late) while the button fades under it. Reduced motion
/// leaves the field in place and only fades it. The field's words are the text, or the hint in
/// grey; a cross sits at its right end when there is text.
pub fn draw_search_field(ui: &mut Ui, s: &SearchField, l: &SearchLayout, grow: f32) {
    ui.batch.mark_controls();
    let (pal, d) = (ui.pal(), ui.d());
    let f = l.field;
    let sh = menu_shape(grow, ui.motion.reduced, [l.button.x, l.button.y, l.button.w, l.button.h], l.button.h * 0.5, [f.x, f.y, f.w, f.h], f.h * 0.5);
    // How far the page colour has covered the button: it fades out in step with the growth.
    let cover = if grow >= 0.999 { 1.0 } else { sstep(0.0, 0.6, grow) };
    if cover < 0.999 {
        let from = ui.batch.len();
        let fill = ui.theme.control_fill();
        glass::draw_capsule(ui.batch, pal, d, l.button, fill, pal.bg);
        glass::draw_search_icon(ui.batch, l.button.x + l.button.w * 0.5, l.button.y + l.button.h * 0.5, d, glass_ink(pal, false));
        let to = ui.batch.len();
        overlay_motion::fade_range(ui.batch, from, to, 1.0 - cover);
    }
    glass::draw_search_field(ui.batch, pal, d, Rect::new(sh.x, sh.y, sh.w, sh.h), sh.radius, sh.materialise);
    if sh.words <= 0.01 {
        return;
    }
    let cy = f.y + f.h * 0.5;
    let ink = glass_ink(pal, false).with_alpha(sh.words);
    glass::draw_back_chevron(ui.batch, f.x + 22.0 * d, cy, d, ink);
    let em = pal.px(Role::Body, d);
    let right = l.clear.map_or(f.x + f.w - gp::TEXT_FIELD_PAD_DP * d, |c| c.x);
    let x = f.x + 48.0 * d;
    let room = (right - x).max(8.0);
    let (words, col) = if s.text.is_empty() { (s.hint, Rgba::hex(pal.sub)) } else { (s.text, Rgba::hex(pal.text)) };
    let w = ui.r.text(ui.gl, ui.batch, words, x, label_baseline(f.y, f.h, em), em, room, col.with_alpha(col.0[3] * sh.words), pal.weight(Role::Body));
    if s.focused && sh.words > 0.6 {
        // The line where the next letter goes (it does not blink: nothing asks for frames).
        let cx = x + if s.text.is_empty() { 0.0 } else { w.min(room) };
        ui.batch.rect(Rect::new(cx, f.y + 11.0 * d, 2.0 * d, f.h - 22.0 * d), Rgba::hex(pal.accent), d);
    }
    if sh.words > 0.6 && l.clear.is_some() {
        glass::draw_clear_disc(ui.batch, pal, d, f.x + f.w - 22.0 * d, cy);
    }
}

// ---- Toast ----

/// The message pill: one glass pill with its words and, when there is one, the action in the
/// accent. It forms in place as `form` goes from 0 to 1 (Modern; Classic is there or not).
pub fn draw_toast(ui: &mut Ui, t: &Toast, pill: Rect, action: Option<Rect>, form: f32) {
    if form <= 0.003 {
        return;
    }
    let (pal, d) = (ui.pal(), ui.d());
    let from = ui.batch.len();
    let radius = (pill.h * 0.5).min(24.0 * d);
    glass::glass_surface(ui.batch, pal, d, pill, radius, ui.theme.control_fill(), pal.bg, true);
    let em = pal.px(Role::Chip, d);
    let stop = action.map_or(pill.x + pill.w - 16.0 * d, |a| a.x - 12.0 * d);
    let room = (stop - (pill.x + 16.0 * d)).max(8.0);
    // One line is the 44 dp pill; a taller pill holds up to three lines, 18 dp apart, centred.
    let lh = 18.0 * d;
    let max_lines = (((pill.h / d - 26.0) / 18.0).round() as usize).clamp(1, TOAST_MAX_LINES);
    let lines = wrap_note(ui.r, t.text, em, room, pal.weight(Role::Chip), max_lines);
    let first = pill.y + (pill.h - lines.len().max(1) as f32 * lh) * 0.5;
    for (i, &(x0, x1)) in lines.iter().enumerate() {
        ui.r.text(ui.gl, ui.batch, t.text[x0..x1].trim_end(), pill.x + 16.0 * d, label_baseline(first + i as f32 * lh, lh, em), em, room, glass_ink(pal, false), pal.weight(Role::Chip));
    }
    if let (Some(a), Some(label)) = (action, t.action) {
        if pal.round && !pal.square && !glass::is_dark(pal) {
            ui.batch.rect(a, glass::chosen_capsule(pal), a.h * 0.5);
        }
        let w = ui.r.measure(label, em, a.w, pal.weight(Role::Chip));
        ui.r.text(ui.gl, ui.batch, label, a.x + (a.w - w) * 0.5, label_baseline(a.y, a.h, em), em, a.w, Rgba::hex(pal.accent), pal.weight(Role::Button));
    }
    if ui.theme.modern() {
        overlay_motion::finish(ui.batch, from, form, &ui.screen, ui.motion.reduced, true);
    }
}

/// Classic's message: a square box in the toast colour with an accent outline, the words inside
/// and, when there is a button, its word in the accent behind a thin divider. Appears whole.
pub fn draw_classic_toast(ui: &mut Ui, t: &Toast, pill: Rect, action: Option<Rect>, form: f32) {
    if form <= 0.003 {
        return;
    }
    let (pal, d) = (ui.pal(), ui.d());
    ui.batch.rect(pill, Rgba::hex(pal.toast).with_alpha(0.95), 0.0);
    ui.batch.outline(pill, Rgba::hex(pal.accent), 0.0, d);
    let em = pal.px(Role::Chip, d);
    let stop = action.map_or(pill.x + pill.w - 14.0 * d, |a| a.x - 8.0 * d);
    ui.r.text(ui.gl, ui.batch, t.text, pill.x + 14.0 * d, label_baseline(pill.y, pill.h, em), em, (stop - pill.x - 14.0 * d).max(8.0), Rgba::hex(pal.text), pal.weight(Role::Chip));
    if let (Some(a), Some(label)) = (action, t.action) {
        ui.batch.line(a.x, a.y + 4.0 * d, a.x, a.y + a.h - 4.0 * d, d, Rgba::hex(pal.accent).with_alpha(0.5));
        let w = ui.r.measure(label, em, a.w, pal.weight(Role::Button));
        ui.r.text(ui.gl, ui.batch, label, a.x + (a.w - w) * 0.5, label_baseline(a.y, a.h, em), em, a.w, Rgba::hex(pal.accent), pal.weight(Role::Button));
    }
}

// ---- Progress ----

/// Spokes in the kit's indicator.
pub const SPOKES: usize = 8;
/// Where a spoke starts and how thick it is, as shares of the outer radius.
const INNER: f32 = 0.30;
const THICK: f32 = 0.27;
/// The head spoke's strength and the step down for each one behind it, the weakest allowed.
const HEAD_ALPHA: f32 = 0.60;
const STEP_ALPHA: f32 = 0.0745;
const LEAST_ALPHA: f32 = 0.09;
/// Steps a second of Modern's indicator and of Classic's.
const MODERN_STEPS_S: f32 = gp::INDICATOR_STEPS_S;
const CLASSIC_STEPS_S: f32 = 4.0;
/// The bar's grey: the kit's secondary fill (120, 120, 128) at this strength.
const TRACK: u32 = 0x787880;
const TRACK_DARK: f32 = 0.36;
const TRACK_LIGHT: f32 = 0.20;

/// How strong the spoke `age` steps behind the head is (0 = the head).
pub fn spoke_alpha(age: usize) -> f32 {
    (HEAD_ALPHA - STEP_ALPHA * age as f32).max(LEAST_ALPHA)
}

/// Which spoke is the head at `phase` seconds, at `per_s` steps a second.
pub fn head_step(phase: f32, per_s: f32) -> usize {
    (phase.max(0.0) * per_s) as usize % SPOKES
}

/// The ink of the kit's indicator on a page of this palette.
pub fn ink(pal: &Palette) -> u32 {
    let l = |sh: u32| (pal.bg >> sh) & 0xFF;
    if l(16) + l(8) + l(0) < 3 * 128 { 0xEBEBF5 } else { 0x3C3C43 }
}

/// An activity indicator of outer `diameter` (px) centred on (`cx`, `cy`), turned to `phase`:
/// eight rounded spokes in Modern, eight flat accent squares in Classic. Nothing is allocated.
pub fn draw_activity(batch: &mut Batch, pal: &Palette, phase: f32, cx: f32, cy: f32, diameter: f32) {
    let r = diameter * 0.5;
    if kit(pal) {
        let head = head_step(phase, MODERN_STEPS_S);
        let w = (r * THICK).max(1.5);
        let ink = ink(pal);
        for i in 0..SPOKES {
            let a = i as f32 / SPOKES as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let (c, s) = (a.cos(), a.sin());
            // Round caps stand half a width past the ends, so the ends sit that far in.
            let (r0, r1) = (r * INNER + w * 0.5, r - w * 0.5);
            // One solid colour per spoke (the ink at its strength over the page): the dots a
            // stroke is made of show no bumps where they overlap.
            let col = over(ink, spoke_alpha((head + SPOKES - i) % SPOKES), pal.bg);
            batch.stroke(cx + c * r0, cy + s * r0, cx + c * r1, cy + s * r1, w, Rgba::hex(col));
        }
    } else {
        let head = head_step(phase, CLASSIC_STEPS_S);
        let side = (r * 0.36).max(2.0);
        for i in 0..SPOKES {
            let a = i as f32 / SPOKES as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
            let ring = r - side * 0.5;
            let col = over(pal.accent, spoke_alpha((head + SPOKES - i) % SPOKES) / HEAD_ALPHA, pal.bg);
            batch.rect(Rect::new(cx + a.cos() * ring - side * 0.5, cy + a.sin() * ring - side * 0.5, side, side), Rgba::hex(col), 0.0);
        }
    }
}

/// The pull-to-refresh form of the indicator: the first `fill` (0 to 1) of its spokes are lit
/// as the page is pulled, the rest stay faint. Round in Modern, square in Classic.
pub fn draw_pull_ring(batch: &mut Batch, pal: &Palette, fill: f32, cx: f32, cy: f32, diameter: f32) {
    let lit = (fill.clamp(0.0, 1.0) * SPOKES as f32).round() as usize;
    let r = diameter * 0.5;
    for i in 0..SPOKES {
        let a = i as f32 / SPOKES as f32 * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let (c, s) = (a.cos(), a.sin());
        let strength = if i < lit { HEAD_ALPHA } else { LEAST_ALPHA };
        if kit(pal) {
            let w = (r * THICK).max(1.5);
            let col = over(ink(pal), strength, pal.bg);
            batch.stroke(cx + c * (r * INNER + w * 0.5), cy + s * (r * INNER + w * 0.5), cx + c * (r - w * 0.5), cy + s * (r - w * 0.5), w, Rgba::hex(col));
        } else {
            let side = (r * 0.36).max(2.0);
            let ring = r - side * 0.5;
            let col = over(pal.accent, strength / HEAD_ALPHA, pal.bg);
            batch.rect(Rect::new(cx + c * ring - side * 0.5, cy + s * ring - side * 0.5, side, side), Rgba::hex(col), 0.0);
        }
    }
}

/// A progress bar in `bar` (its height is the bar's), `frac` 0 to 1 done.
pub fn draw_bar(batch: &mut Batch, pal: &Palette, bar: Rect, frac: f32) {
    let frac = frac.clamp(0.0, 1.0);
    if kit(pal) {
        let dark = ink(pal) == 0xEBEBF5;
        batch.rect(bar, Rgba::hex(TRACK).with_alpha(if dark { TRACK_DARK } else { TRACK_LIGHT }), bar.h * 0.5);
        if frac > 0.0 {
            // A rounded fill is never shorter than it is high.
            batch.rect(Rect::new(bar.x, bar.y, (bar.w * frac).max(bar.h), bar.h), Rgba::hex(pal.accent), bar.h * 0.5);
        }
    } else {
        batch.rect(bar, Rgba::hex(pal.accent).with_alpha(0.18), 0.0);
        if frac > 0.0 {
            batch.rect(Rect::new(bar.x, bar.y, bar.w * frac, bar.h), Rgba::hex(pal.accent), 0.0);
        }
    }
}

/// A progress bar in `at`, or the activity indicator centred in `at` (as wide as `at` is high or
/// wide, whichever is less) turned to `phase` seconds of the app's indicator clock. The spinner
/// asks for the next frame (`Motion::hold_frame`) only while it is drawn.
pub fn draw_progress(ui: &mut Ui, p: &Progress, at: Rect, phase: f32) {
    let pal = ui.pal();
    match p {
        Progress::Bar { frac } => draw_bar(ui.batch, pal, at, *frac),
        Progress::Spinner => {
            draw_activity(ui.batch, pal, phase, at.x + at.w * 0.5, at.y + at.h * 0.5, at.w.min(at.h));
            ui.motion.hold_frame();
        }
    }
}
