//! Drawing the buttons, switches, ticks, chips, segmented picker and slider in Modern and in
//! Classic. Copied from Holo Manga's `glass.rs` and `media_draw.rs` at cdd0338: every
//! `&AppState` and thread-local became the `Ui` (theme, screen, `Motion`) the caller passes in.

use super::{Button, ChipRow, Slider};
use crate::glass::{self, ctl_fill, draw_capsule, draw_check, draw_lens_rect, draw_lens_rect_blur, draw_mark, glass_ink, knob_shadow, lens_body, on_fill, MarkRest, MARK_LIFT_MIN};
use crate::glass_parts::{self as gp, Capsule};
use crate::icons::{draw_icon, Icon};
use crate::motion::sstep;
use crate::palette::{Palette, Role, READER, READER_SLIDER, READER_TRACK_ALPHA};
use crate::theme::Fill;
use crate::ui::Ui;
use crate::ui_parts::{label_baseline, ButtonKind};
use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};

/// What a round button shows: the three marks Holo Manga draws by hand, or any icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Back,
    Close,
    More,
    Icon(Icon),
}

/// How wide `text` is as the words of a button, a capsule or a chip of `role`, in pixels.
pub fn label_w(ui: &mut Ui, text: &str, role: Role) -> f32 {
    let (pal, d) = (ui.pal(), ui.d());
    ui.r.measure(text, pal.px(role, d), 240.0 * d, pal.weight(role))
}

/// What a button is filled with and the colour of its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonLook {
    /// `Some(colour)`: Apple's "Glass Prominent", a capsule filled with this colour. `None`: plain
    /// glass.
    pub fill: Option<u32>,
    pub words: u32,
}

/// The kit has two kinds of button, both glass capsules with the light rim: plain "Glass" (the
/// normal words, red words when destructive) and "Glass Prominent" (filled with the accent, or
/// with red when destructive, white words). It has no flat tinted button, so `Tinted` is plain
/// Glass: only the one main action of a screen is filled.
pub fn button_look(pal: &Palette, kind: ButtonKind, danger: bool) -> ButtonLook {
    match kind {
        ButtonKind::Primary => ButtonLook { fill: Some(if danger { pal.red } else { pal.main }), words: if danger { 0xFFFFFF } else { pal.on_main } },
        ButtonKind::Tinted | ButtonKind::Quiet => ButtonLook { fill: None, words: if danger { pal.red } else { pal.text } },
    }
}

/// Glass Prominent's body: the solid colour with the glass's own light rim kept round it.
pub fn draw_prominent_fill(batch: &mut Batch, pal: &Palette, d: f32, rect: Rect, colour: u32) {
    batch.rect(rect, Rgba::hex(colour), rect.h * 0.5);
    if pal.round && !pal.square {
        batch.outline(rect, Rgba::hex(0xFFFFFF).with_alpha(0.30), rect.h * 0.5, d);
    }
}

/// How a button's glass is filled: the real glass over the page when Frosted glass is on, the
/// plain glass colour with Frosted glass off.
fn button_fill(ui: &Ui) -> Fill {
    if ui.motion.lens_on() { Fill::Frost } else { Fill::Solid }
}

/// The body of a button whose words and icon the caller draws itself: a glass capsule with the
/// light rim, filled with `fill` (the accent, or red) when it is the main action.
pub fn draw_button_body(ui: &mut Ui, rect: Rect, fill: Option<u32>) {
    let (pal, d, f) = (ui.pal(), ui.d(), button_fill(ui));
    if !(fill.is_some() && (!pal.round || pal.square)) {
        draw_capsule(ui.batch, pal, d, rect, f, pal.bg);
    }
    if let Some(fill) = fill {
        draw_prominent_fill(ui.batch, pal, d, rect, fill);
    }
}

/// Centres a button label in `rect` at `role`'s size and ink, clipped to its inner width.
pub fn draw_button_label(ui: &mut Ui, rect: Rect, label: &str, role: Role, col: Rgba) {
    let (pal, d) = (ui.pal(), ui.d());
    glass::draw_button_label(ui.gl, ui.r, ui.batch, pal, d, rect, label, role, col);
}

/// A button: a glass capsule with the light rim; the main action is filled with the accent.
pub fn draw_button(ui: &mut Ui, b: &Button, rect: Rect) {
    let (pal, d) = (ui.pal(), ui.d());
    let look = button_look(pal, b.kind, b.danger);
    draw_button_body(ui, rect, look.fill);
    let role = if b.kind == ButtonKind::Primary || rect.h >= gp::BTN_MAIN_DP * d - 1.5 * d { Role::PrimaryButton } else { Role::Button };
    draw_button_label(ui, rect, b.label, role, Rgba::hex(look.words));
}

/// Neutral grey Secondary button of an alert or confirmation dialog (no glass, no rim).
pub fn draw_secondary_button(ui: &mut Ui, rect: Rect, label: &str) {
    let (pal, d) = (ui.pal(), ui.d());
    ui.batch.rect(rect, Rgba::hex(if glass::is_dark(pal) { 0x363639 } else { 0xE5E5EA }), rect.h * 0.5);
    let role = if rect.h >= gp::BTN_MAIN_DP * d - 1.5 * d { Role::PrimaryButton } else { Role::Button };
    draw_button_label(ui, rect, label, role, Rgba::hex(pal.text));
}

/// A button inside a list row or card: flat in Modern, standard box in Classic.
pub fn draw_nested_button(ui: &mut Ui, b: &Button, rect: Rect) {
    let (pal, d) = (ui.pal(), ui.d());
    let look = button_look(pal, b.kind, b.danger);
    glass::draw_nested_body(ui.batch, pal, d, rect, look.fill);
    let words = if look.fill.is_none() && b.danger { pal.error_text } else { look.words };
    let role = if b.kind == ButtonKind::Primary { Role::PrimaryButton } else { Role::Button };
    draw_button_label(ui, rect, b.label, role, Rgba::hex(words));
}

/// A round button: a glass capsule the height of `rect` with a mark in its middle.
pub fn draw_round_button(ui: &mut Ui, rect: Rect, glyph: Glyph, fill: Fill) {
    let (pal, d) = (ui.pal(), ui.d());
    draw_capsule(ui.batch, pal, d, rect, fill, pal.bg);
    draw_glyph(ui, rect, glyph);
}

pub(crate) fn draw_glyph(ui: &mut Ui, boxed: Rect, glyph: Glyph) {
    let (pal, d) = (ui.pal(), ui.d());
    let ink = glass_ink(pal, false);
    let (cx, cy) = (boxed.x + boxed.w * 0.5, boxed.y + boxed.h * 0.5);
    match glyph {
        Glyph::Back => glass::draw_back_chevron(ui.batch, cx, cy, d, ink),
        Glyph::Close => glass::draw_cross(ui.batch, cx, cy, d, ink),
        Glyph::More => glass::draw_dots(ui.batch, cx, cy, 20.0 * d, ink),
        Glyph::Icon(i) => draw_icon(ui.batch, i, cx, cy, 20.0 * d, ink, pal.round && !pal.square),
    }
}

/// One glass capsule holding two or three round buttons, one icon (or mark) in each.
pub fn draw_capsule_icons(ui: &mut Ui, c: &Capsule, icons: &[Glyph], fill: Fill) {
    let (pal, d) = (ui.pal(), ui.d());
    draw_capsule(ui.batch, pal, d, c.rect, fill, pal.bg);
    for (b, g) in c.boxes[..c.n].iter().zip(icons) {
        draw_glyph(ui, *b, *g);
    }
}

/// A text capsule: glass with its words centred in it.
pub fn draw_text_capsule(ui: &mut Ui, rect: Rect, label: &str, fill: Fill) {
    let (pal, d) = (ui.pal(), ui.d());
    draw_capsule(ui.batch, pal, d, rect, fill, pal.bg);
    let em = pal.px(Role::Button, d);
    let room = (rect.w - 2.0 * gp::TEXT_CAPSULE_PAD_DP * d).max(8.0);
    let w = ui.r.measure(label, em, room, pal.weight(Role::Button));
    let col = glass_ink(pal, false);
    ui.r.text(ui.gl, ui.batch, label, rect.x + (rect.w - w) * 0.5, label_baseline(rect.y, rect.h, em), em, room, col, pal.weight(Role::Button));
}

// ---- Switch and ticks ----

/// A switch. Modern's is Apple's: a track 64 by 28 that is green when on, with a white capsule
/// knob and a small mark on the free end of the track (a bar when on, a ring when off). Classic
/// keeps a flat track with a square knob at the free end.
pub fn draw_switch(ui: &mut Ui, sw: Rect, on: bool) {
    let (pal, d) = (ui.pal(), ui.d());
    let goal = if on { 1.0 } else { 0.0 };
    // Modern's knob slides from one end to the other with the tab mark's spring, the track
    // changing colour on the way (it is already at rest the first time the switch is seen).
    let t = if pal.round && !pal.square { ui.motion.knob_state(sw.x, sw.y, goal).0 } else { goal };
    let (on_c, off_c) = (Rgba::hex(pal.switch_on), Rgba::hex(pal.off).with_alpha(pal.off_alpha));
    let mix = |k: usize| off_c.0[k] + (on_c.0[k] - off_c.0[k]) * t.clamp(0.0, 1.0);
    let track_c = Rgba([mix(0), mix(1), mix(2), mix(3)]);
    let batch = &mut *ui.batch;
    if pal.square {
        glass::draw_square_switch(batch, pal, d, sw, t.clamp(0.0, 1.0));
        return;
    }
    if pal.round {
        draw_modern_switch(ui, sw, t, track_c);
        return;
    }
    batch.rect(sw, track_c, sw.h * 0.5);
    let (ox, ky, kr) = gp::switch_knob(sw, false, d);
    let (nx, _, _) = gp::switch_knob(sw, true, d);
    let kx = ox + (nx - ox) * t;
    batch.glow(Rect::new(kx - kr, ky - kr + 2.0 * d, kr * 2.0, kr * 2.0), Rgba::hex(0x000000).with_alpha(0.25), kr, 4.0 * d);
    batch.circle(kx, ky, kr, Rgba::hex(0xFFFFFF));
}

/// Modern's switch: a wide track with a white capsule knob, wider than tall. With Frosted glass
/// on, while the finger is on it and while the knob travels after a tap, the knob becomes a
/// clear glass lens, bigger than the track; then it settles back to the white capsule. The white
/// capsule and the lens share one outline all the way. With the glass off the knob swells and
/// settles the same way, staying white.
fn draw_modern_switch(ui: &mut Ui, sw: Rect, t: f32, track_c: Rgba) {
    let (pal, d) = (ui.pal(), ui.d());
    let lens = ui.motion.lens_on();
    let th = gp::GLASS_SWITCH_TRACK_H_DP * d;
    let cy = sw.y + sw.h * 0.5;
    ui.batch.rect(Rect::new(sw.x, cy - th * 0.5, sw.w, th), track_c, th * 0.5);
    let (kw, kh) = (gp::GLASS_SWITCH_KNOB_W_DP * d, gp::GLASS_SWITCH_KNOB_H_DP * d);
    let pad = gp::GLASS_SWITCH_PAD_DP * d;
    let (x_off, x_on) = (sw.x + pad + kw * 0.5, sw.x + sw.w - pad - kw * 0.5);
    let kx = x_off + (x_on - x_off) * t;
    // Apple's marks on the free end of the track: a thin bar when on, a small ring when off.
    let t = t.clamp(0.0, 1.0);
    if t > 0.01 {
        let (bw, bh) = (1.3 * d, 10.0 * d);
        ui.batch.rect(Rect::new(sw.x + (sw.w - 2.0 * pad - kw) * 0.5 + pad - bw * 0.5, cy - bh * 0.5, bw, bh), Rgba::hex(0xFFFFFF).with_alpha(0.85 * t), bw * 0.5);
    }
    if t < 0.99 {
        let s = 9.0 * d;
        let cx = sw.x + sw.w - pad - (sw.w - 2.0 * pad - kw) * 0.5;
        ui.batch.outline(Rect::new(cx - s * 0.5, cy - s * 0.5, s, s), Rgba::hex(pal.sub).with_alpha(0.9 * (1.0 - t)), s * 0.5, 1.6 * d);
    }
    let m = 6.0 * d;
    // The swell is the switch's own motion, with or without Frosted glass (Reduce motion stops it).
    let lift = ui.motion.lift_free((sw.x - m, sw.y - m, sw.w + 2.0 * m, sw.h + 2.0 * m), Some((sw.x, sw.y)), false);
    let (lw, lh) = (kw + (gp::GLASS_LENS_W_DP * d - kw) * lift, kh + (gp::GLASS_LENS_H_DP * d - kh) * lift);
    let r = Rect::new(kx - lw * 0.5, cy - lh * 0.5, lw, lh);
    // With the lens the white knob gives way to clear glass as it lifts; without, it stays white.
    let white = if lens { 1.0 - sstep(0.1, 0.6, lift) } else { 1.0 };
    if white > 0.002 {
        ui.batch.glow(Rect::new(r.x, r.y + 2.0 * d, r.w, r.h), Rgba::hex(0x000000).with_alpha(knob_shadow(pal) * white), r.h * 0.5, 4.0 * d);
        ui.batch.rect(r, Rgba::hex(0xFFFFFF).with_alpha(white), r.h * 0.5);
    }
    let glass = sstep(0.0, 0.5, lift);
    if lens {
        draw_lens_rect(ui.batch, pal, d, r, Rgba::hex(0xFFFFFF).with_alpha(0.10), lift, 0.8, glass);
    }
}

/// A tick: 24 round. Selected is the main fill with a white check; empty is a ring.
pub fn draw_tick(ui: &mut Ui, cx: f32, cy: f32, selected: bool) {
    let (pal, d) = (ui.pal(), ui.d());
    let s = gp::TICK_DP * d;
    let rect = Rect::new(cx - s * 0.5, cy - s * 0.5, s, s);
    if selected {
        ui.batch.rect(rect, Rgba::hex(pal.main), s * 0.5);
        draw_check(ui.batch, cx, cy, 14.0 * d, 2.1 * d, Rgba::hex(pal.on_main));
    } else {
        ui.batch.outline(rect, Rgba::hex(pal.ring).with_alpha(pal.ring_alpha), s * 0.5, 1.5 * d);
    }
}

// ---- Chips ----

/// A flat chip (Classic's): grey on its track fill, or tinted with the chosen colour and words.
fn draw_flat_chip(ui: &mut Ui, rect: Rect, label: &str, chosen: bool) {
    let (pal, d) = (ui.pal(), ui.d());
    ui.batch.rect(rect, if chosen { on_fill(pal) } else { ctl_fill(pal) }, rect.h * 0.5);
    let em = pal.px(Role::Chip, d);
    let col = Rgba::hex(if chosen { pal.accent } else { glass::chip_rest_ink(pal) });
    let room = (rect.w - 2.0 * gp::CHIP_PAD_DP * d).max(8.0);
    ui.r.text(ui.gl, ui.batch, label, rect.x + gp::CHIP_PAD_DP * d, label_baseline(rect.y, rect.h, em), em, room, col, pal.weight(Role::Chip));
}

/// Modern's chip: a small glass capsule with the light rim, the words in the normal colour; the
/// chosen one is filled with the main colour and has white words.
fn draw_glass_chip(ui: &mut Ui, rect: Rect, label: &str, chosen: bool) {
    let (pal, d) = (ui.pal(), ui.d());
    let fill = ui.theme.control_fill();
    draw_capsule(ui.batch, pal, d, rect, fill, pal.bg);
    let col = if chosen {
        draw_prominent_fill(ui.batch, pal, d, rect, pal.main);
        Rgba::hex(pal.on_main)
    } else {
        Rgba::hex(pal.text)
    };
    let em = pal.px(Role::Chip, d);
    let room = (rect.w - 2.0 * gp::CHIP_PAD_DP * d).max(8.0);
    ui.r.text(ui.gl, ui.batch, label, rect.x + gp::CHIP_PAD_DP * d, label_baseline(rect.y, rect.h, em), em, room, col, pal.weight(Role::Chip));
}

/// One chip in the look: glass in Modern, flat in Classic.
pub fn draw_chip(ui: &mut Ui, rect: Rect, label: &str, chosen: bool) {
    let pal = ui.pal();
    if pal.round && !pal.square {
        draw_glass_chip(ui, rect, label, chosen);
    } else {
        draw_flat_chip(ui, rect, label, chosen);
    }
}

/// The fade over the end of a chip row that ends at `right` (it covers `top..top + h`): the
/// page colour laid over the chips, growing to solid at the end.
pub fn draw_chip_fade(batch: &mut Batch, d: f32, right: f32, top: f32, h: f32, page: u32) {
    for (x, w, strength) in gp::chip_fade(right, d) {
        batch.rect(Rect::new(x, top, w, h), Rgba::hex(page).with_alpha(strength), 0.0);
    }
}

/// A row of chips, `chosen` the one marked; the chips outside the row are not drawn, and the
/// row's end fades out when the last chip runs past it.
pub fn draw_chips(ui: &mut Ui, row: &ChipRow, labels: &[&str], chosen: usize) {
    let (pal, d) = (ui.pal(), ui.d());
    for (i, (rect, label)) in row.rects.iter().zip(labels).enumerate() {
        if rect.x + rect.w <= 0.0 || rect.x >= row.right {
            continue;
        }
        draw_chip(ui, *rect, label, i == chosen);
    }
    if pal.round && row.fade {
        if let Some(first) = row.rects.first() {
            draw_chip_fade(ui.batch, d, row.right, first.y, first.h, pal.bg);
        }
    }
}

// ---- Segmented control ----

/// A segmented control on a plain track: the chosen part has a raised thumb. Words are 15
/// medium, in the normal text colour; the thumb alone marks the chosen one. The thumb slides to
/// the chosen part with the tab mark's spring (Modern), and turns to the glass lens while a
/// finger is on the control and while it travels.
pub fn draw_segmented(ui: &mut Ui, seg: &gp::Segmented, labels: &[&str], active: usize) {
    draw_segmented_optional(ui, seg, labels, Some(active));
}

/// The shared track with an optional active selection; actions without a thumb pass `None`.
pub fn draw_segmented_optional(ui: &mut Ui, seg: &gp::Segmented, labels: &[&str], active: Option<usize>) {
    let (pal, d) = (ui.pal(), ui.d());
    let em = pal.px(Role::TabLabel, d);
    ui.batch.rect(seg.track, ctl_fill(pal), seg.track.h * 0.5);
    let place = active.map(|active| if pal.round && !pal.square { ui.motion.knob_at(seg.track.x, seg.track.y, active as f32) } else { active as f32 }).unwrap_or(0.0);
    let t0 = seg.thumbs[0];
    let thumb = Rect::new(t0.x + place * t0.w, t0.y, t0.w, t0.h);
    let mut lens_lift = -1.0f32;
    let lift = if active.is_some() && pal.round && !pal.square && ui.motion.lens_on() {
        ui.motion.lift_mark_follow((seg.track.x, seg.track.y, seg.track.w, seg.track.h), Some((seg.track.x, seg.track.y)), false)
    } else {
        0.0
    };
    if active.is_some() {
        // The thumb has a small shadow of its own (the mockup's lift2): one shape, the same capsule
        // swelling into the lens and settling back. Classic is flat: no shadow.
        let shadow = (if pal.shadow_small > 0.2 { 0.30 } else { 0.14 }, 3.5, 8.0);
        let shadow = if pal.square { None } else { Some(shadow) };
        let rest = MarkRest { colour: Rgba::hex(pal.thumb).with_alpha(pal.thumb_alpha), dark: 0.0, alpha: pal.thumb_alpha, blur: holo_glass_draw::batch::LENS_BLUR, shadow };
        draw_mark(ui.batch, pal, d, thumb, lift, 1.0, lens_body(pal), &rest);
    }
    if lift > MARK_LIFT_MIN {
        lens_lift = lift;
    }
    for (i, label) in labels.iter().enumerate().take(seg.n) {
        let t = seg.thumbs[i];
        // The words take the chosen colour as the thumb arrives under them.
        let near = if active.is_some() { (1.0 - (place - i as f32).abs()).clamp(0.0, 1.0) } else { 0.0 };
        let (on_c, off_c) = (Rgba::hex(pal.text), Rgba::hex(if pal.round { pal.text } else { pal.sub }));
        let mix = |k: usize| off_c.0[k] + (on_c.0[k] - off_c.0[k]) * near;
        let room = (t.w - 8.0 * d).max(8.0);
        let tw = ui.r.measure(label, em, room, pal.weight(Role::TabLabel));
        let col = Rgba([mix(0), mix(1), mix(2), mix(3)]);
        let at = (t.x + (t.w - tw) * 0.5, label_baseline(t.y, t.h, em));
        if lens_lift < 0.0 {
            ui.r.text(ui.gl, ui.batch, label, at.0, at.1, em, room, col, pal.weight(Role::TabLabel));
            continue;
        }
        // Under the glass lens the chosen word is the page's own (the glass bends it while the
        // thumb is lifted); at rest the same word is laid crisp over the glass, so the two trade
        // places with the lift and the word is never drawn twice at full strength.
        let crisp = near * (1.0 - lens_lift.clamp(0.0, 1.0));
        ui.r.text(ui.gl, ui.batch, label, at.0, at.1, em, room, Rgba([col.0[0], col.0[1], col.0[2], col.0[3] * (1.0 - crisp)]), pal.weight(Role::TabLabel));
        if crisp > 0.004 {
            let from = ui.batch.len();
            ui.r.text(ui.gl, ui.batch, label, at.0, at.1, em, room, Rgba([col.0[0], col.0[1], col.0[2], col.0[3] * crisp]), pal.weight(Role::TabLabel));
            ui.batch.defer(from);
        }
    }
}

// ---- Slider ----

/// The handle at rest: Apple's slider knob, a white capsule 37 by 24.
const KNOB_W_DP: f32 = 37.0;
const KNOB_H_DP: f32 = 24.0;
/// The held knob's lens, in dp: a little bigger, still wider than tall.
const KNOB_LENS_W_DP: f32 = 46.0;
const KNOB_LENS_H_DP: f32 = 32.0;

/// A slider in the look: Modern's white capsule (or lens) handle over a white-at-34% track with
/// the accent blue filled part, or Classic's flat square handle in its blue on a dark track,
/// with nothing under it and nothing that grows. `touch` is the touch area (the track runs along
/// its middle).
pub fn draw_slider(ui: &mut Ui, touch: Rect, s: &Slider) {
    let (pal, d) = (ui.pal(), ui.d());
    let (frac, from_right) = (s.frac, s.from_right);
    let cy = touch.y + touch.h * 0.5;
    if !ui.theme.modern() {
        let batch = &mut *ui.batch;
        let track = Rect::new(touch.x, cy - 3.0 * d, touch.w, 6.0 * d);
        batch.rect(track, Rgba::hex(0x303030), 0.0);
        let kw = 12.0 * d;
        let len = (touch.w * frac.clamp(0.0, 1.0)).clamp(0.0, touch.w);
        let (fx, knob) = if from_right { (touch.x + touch.w - len, touch.x + touch.w - len) } else { (touch.x, touch.x + len) };
        if len > 0.0 {
            batch.rect(Rect::new(fx, track.y, len, track.h), Rgba::hex(pal.accent), 0.0);
        }
        let knob = knob.clamp(touch.x + kw * 0.5, (touch.x + touch.w - kw * 0.5).max(touch.x + kw * 0.5));
        batch.rect(Rect::new(knob - kw * 0.5, cy - 12.0 * d, kw, 24.0 * d), Rgba::hex(pal.accent), 0.0);
        return;
    }
    let track = Rect::new(touch.x, cy - 2.0 * d, touch.w, 4.0 * d);
    ui.batch.rect(track, Rgba::hex(0xFFFFFF).with_alpha(READER_TRACK_ALPHA), 2.0 * d);
    let edge = (KNOB_W_DP * 0.5 * d).min(touch.w * 0.5);
    let len = (touch.w * frac.clamp(0.0, 1.0)).max(0.0).clamp(edge, (touch.w - edge).max(edge));
    let len = if frac <= 0.0 { 0.0 } else { len };
    let (fx, knob) = if from_right { (touch.x + touch.w - len, touch.x + touch.w - len) } else { (touch.x, touch.x + len) };
    let knob = knob.clamp(touch.x + edge, (touch.x + touch.w - edge).max(touch.x + edge));
    if len > 0.0 {
        ui.batch.rect(Rect::new(fx, track.y, len, track.h), Rgba::hex(READER_SLIDER), 2.0 * d);
    }
    let lens = ui.motion.lens_on();
    // Frosted glass on: the knob is the white one at rest and turns to the same clear glass lens
    // as the switch's knob while it is held, then settles back. Without the glass it is the same
    // white capsule, growing a little while held.
    let lift = if lens {
        ui.motion.lift_with((touch.x, touch.y, touch.w, touch.h), None, s.held)
    } else if s.held {
        1.0
    } else {
        0.0
    };
    let (kw, kh) = if lens { (KNOB_LENS_W_DP, KNOB_LENS_H_DP) } else { (KNOB_W_DP + 4.0, KNOB_H_DP + 3.0) };
    let (w, h) = ((KNOB_W_DP + (kw - KNOB_W_DP) * lift) * d, (KNOB_H_DP + (kh - KNOB_H_DP) * lift) * d);
    let r = Rect::new(knob - w * 0.5, cy - h * 0.5, w, h);
    let white = 1.0 - if lens { sstep(0.1, 0.6, lift) } else { 0.0 };
    if white > 0.002 {
        ui.batch.glow(Rect::new(r.x, r.y + 2.0 * d, r.w, r.h), Rgba::hex(0x000000).with_alpha(0.25 * white), r.h * 0.5, 4.0 * d);
        ui.batch.rect(r, Rgba::hex(0xFFFFFF).with_alpha(white), r.h * 0.5);
    }
    if lens {
        let glass_a = sstep(0.0, 0.5, lift);
        draw_lens_rect_blur(ui.batch, &READER, d, r, Rgba::hex(0xFFFFFF).with_alpha(0.10), lift, 0.8, glass_a, 1.0);
    }
}
