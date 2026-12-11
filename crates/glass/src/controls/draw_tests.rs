//! Drawing the controls on the real graphics card: the looks of the buttons, the switch and its
//! glass moment, chips, the segmented picker and the slider, ported from Holo Manga's
//! `kit_a_tests`, `glass_lens_tests` and `chip_screen_tests` to the kit's `Ui`. Pictures:
//! `HG_SHOTS=<folder>` saves them.

use super::*;
use crate::glass::MARK_LIFT_MIN;
use crate::kind::Kind;
use crate::motion::Motion;
use crate::glass_parts as gp;
use crate::palette::{Role, MODERN_DARK, MODERN_LIGHT};
use crate::samples::{self, SampleSetup, Size, Words, VARIANTS};
use crate::screen::Screen;
use crate::test_gpu::{require_gpu, save_png, shot};
use crate::theme::{Look, Theme, ThemeMode};
use crate::ui::Ui;
use holo_glass_draw::batch::{Batch, Instance, KIND_GLASS};
use holo_glass_draw::Rect;
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;

const D: f32 = 3.0;
const SCREEN: Screen = Screen { w: 1080.0, h: 2400.0, d: D, top_ins: 72.0, bot_ins: 48.0, keyboard_h: 0.0 };
const SW: Rect = Rect { x: 100.0, y: 100.0, w: 64.0 * D, h: 28.0 * D };
const SLIDER: Rect = Rect { x: 100.0, y: 100.0, w: 300.0 * D, h: 44.0 * D };

fn theme(look: Look, dark: bool, frosted: bool, reduce_motion: bool) -> Theme {
    Theme { look, mode: if dark { ThemeMode::Dark } else { ThemeMode::Light }, system_dark: dark, frosted, reduce_motion }
}

/// A fresh motion store that has taken the theme (the app does this when the theme changes).
fn motion_for(t: &Theme) -> Motion {
    let mut m = Motion::new();
    m.frozen = true;
    m.set_theme(t);
    m
}

/// What `f` draws on a screen at density 3, at `page` (the place springs find their controls by).
fn drawn(gl: &Gl, r: &mut Renderer, t: &Theme, motion: &mut Motion, page: u64, f: impl FnOnce(&mut Ui)) -> Batch {
    let mut batch = Batch::new();
    motion.begin_frame(page, 0.0);
    r.begin_frame();
    holo_glass_draw::batch::set_square(t.palette().square);
    {
        let mut ui = Ui { gl, r: &mut *r, batch: &mut batch, theme: *t, screen: SCREEN, motion };
        f(&mut ui);
    }
    holo_glass_draw::batch::set_square(false);
    batch
}

fn glass_pieces(b: &Batch) -> usize {
    b.instances().iter().filter(|i| i.params[3] == KIND_GLASS).count()
}

fn hash(b: &Batch) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    format!("{:?}", b.instances()).hash(&mut h);
    h.finish()
}

fn px(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2]]
}

// ---- Buttons ----

#[test]
fn every_modern_button_is_glass_and_only_the_main_one_is_filled_with_the_accent() {
    for (name, p) in [("dark", &MODERN_DARK), ("light", &MODERN_LIGHT)] {
        let l = button_look(p, ButtonKind::Primary, false);
        assert_eq!((l.fill, l.words), (Some(p.main), p.on_main), "{name}: Glass Prominent");
        for kind in [ButtonKind::Tinted, ButtonKind::Quiet] {
            let l = button_look(p, kind, false);
            assert_eq!((l.fill, l.words), (None, p.text), "{name} {kind:?}: plain Glass");
        }
        assert_eq!(button_look(p, ButtonKind::Quiet, true).words, p.red, "{name}: red words");
        let l = button_look(p, ButtonKind::Primary, true);
        assert_eq!((l.fill, l.words), (Some(p.red), 0xFFFFFF), "{name}: destructive main action is filled red");
    }
}

#[test]
fn a_filled_button_keeps_the_light_rim_of_glass() {
    let mut b = Batch::new();
    draw_prominent_fill(&mut b, &MODERN_DARK, D, Rect::new(10.0, 10.0, 300.0, 44.0 * D), MODERN_DARK.main);
    let inst = b.instances();
    assert!(inst.iter().any(|i| i.params[1] == 0.0 && (i.color[2] - 1.0).abs() < 0.01 && i.color[0] < 0.1), "the accent fill");
    assert!(inst.iter().any(|i| i.params[1] > 0.0 && i.color[3] > 0.1), "and a thin light rim round it");
}

fn one_button(gl: &Gl, r: &mut Renderer, t: &Theme, kind: ButtonKind, danger: bool) -> (Batch, Rect) {
    let mut m = motion_for(t);
    let rect = Rect::new(60.0, 60.0, 300.0, 44.0 * D);
    let b = drawn(gl, r, t, &mut m, 1, |ui| draw_button(ui, &Button { label: "Go", kind, danger, size: ButtonSize::Standard }, rect));
    (b, rect)
}

#[test]
fn a_button_draws_one_glass_capsule_and_its_words_inside_it() {
    let (gl, mut r) = require_gpu();
    for dark in [true, false] {
        let t = theme(Look::Modern, dark, true, false);
        for (kind, danger) in [(ButtonKind::Primary, false), (ButtonKind::Primary, true), (ButtonKind::Quiet, false), (ButtonKind::Tinted, false), (ButtonKind::Quiet, true)] {
            let (b, rect) = one_button(&gl, &mut r, &t, kind, danger);
            assert_eq!(glass_pieces(&b), 1, "{kind:?} danger={danger}: one capsule");
            let words: Vec<&Instance> = b.instances().iter().filter(|i| i.params[3] == holo_glass_draw::batch::KIND_GLYPH).collect();
            assert!(!words.is_empty(), "the label is drawn");
            for g in words {
                assert!(g.rect[0] >= rect.x && g.rect[0] + g.rect[2] <= rect.x + rect.w, "a letter inside the button: {:?}", g.rect);
            }
        }
    }
}

// ---- Switch ----

fn knob_of(b: &Batch) -> Option<Rect> {
    // The tallest white capsule wider than tall.
    b.instances()
        .iter()
        .filter(|i| i.params[3] != KIND_GLASS && i.params[1] == 0.0 && i.color[0] > 0.9 && i.color[2] > 0.9 && i.color[3] > 0.9 && i.rect[2] > i.rect[3] * 1.1)
        .max_by(|a, b| a.rect[3].total_cmp(&b.rect[3]))
        .map(|i| Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]))
}

fn knob_of_any(inst: &[Instance]) -> Option<Rect> {
    // A knob in any look: a box inside a switch-sized track (Classic's is a square, Modern's a capsule).
    inst.iter().filter(|i| i.params[3] != KIND_GLASS && i.rect[2] > 18.0 && i.rect[3] > 18.0 && i.rect[2] < 80.0 && i.rect[2] >= i.rect[3] * 0.85 && i.params[1] == 0.0 && i.color[3] > 0.5).map(|i| Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3])).next()
}

fn knob_x(b: &Batch) -> f32 {
    let k = knob_of(b).expect("a white knob");
    k.x + k.w * 0.5
}

#[test]
fn a_switch_knob_slides_and_settles_when_toggled() {
    let (gl, mut r) = require_gpu();
    // Frosted glass off keeps the knob white the whole way, so it can be followed.
    let t = theme(Look::Modern, true, false, false);
    let mut m = motion_for(&t);
    let (kw, pad) = (gp::GLASS_SWITCH_KNOB_W_DP * D, gp::GLASS_SWITCH_KNOB_H_DP * 0.0 + gp::GLASS_SWITCH_PAD_DP * D);
    let (x_off, x_on) = (SW.x + pad + kw * 0.5, SW.x + SW.w - pad - kw * 0.5);
    let at_rest = drawn(&gl, &mut r, &t, &mut m, 5, |ui| draw_switch(ui, SW, false));
    assert!((knob_x(&at_rest) - x_off).abs() < 0.5, "first seen: already at its place");
    assert!(!m.moving());
    let first = drawn(&gl, &mut r, &t, &mut m, 5, |ui| draw_switch(ui, SW, true));
    assert!((knob_x(&first) - x_off).abs() < 0.5, "the tap starts from where it was");
    assert!(m.moving(), "and the knob is on its way");
    m.advance(16.0);
    let mid = knob_x(&drawn(&gl, &mut r, &t, &mut m, 5, |ui| draw_switch(ui, SW, true)));
    assert!(mid > x_off + 0.5 && mid < x_on - 0.5, "after one frame it is between: {mid} in {x_off}..{x_on}");
    m.advance(2000.0);
    let done = drawn(&gl, &mut r, &t, &mut m, 5, |ui| draw_switch(ui, SW, true));
    assert!((knob_x(&done) - x_on).abs() < 0.5, "settled on the on place");
    assert!(!m.moving(), "nothing asks for another frame");
}

#[test]
fn classic_controls_are_square_and_still() {
    let (gl, mut r) = require_gpu();
    for size in [Size::Phone] {
        let s = samples::setup(3, size);
        for kind in [Kind::Button, Kind::Switch, Kind::Chips, Kind::Segmented, Kind::Slider] {
            let mut m = motion_for(&s.theme);
            let (_, instances, _) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
            // Shapes of the controls: filled boxes and outlines bigger than an icon's own strokes and
            // rings (those are drawn round in Classic too, as Holo Manga does).
            let round: Vec<&Instance> = instances.iter().filter(|i| i.params[3] == 0.0 && i.params[0] > 0.01 && i.rect[2].min(i.rect[3]) >= if i.params[1] == 0.0 { 8.0 } else { 30.0 }).collect();
            // The sample picture behind has round discs of its own; the controls are over them.
            let page = samples::frame(kind, &s).0;
            let inside = |i: &&&Instance| i.rect[0] >= page.x - 2.0 && i.rect[1] >= page.y - 2.0 && i.rect[0] + i.rect[2] <= page.x + page.w + 2.0 && i.rect[1] + i.rect[3] <= page.y + page.h + 2.0;
            let own: Vec<_> = round.iter().filter(inside).collect();
            assert!(own.is_empty(), "{kind:?}: Classic draws square, found {:?}", own.first());
            assert_eq!(glass_pieces_in(&instances, page), 0, "{kind:?}: Classic has no glass");
            assert!(!m.moving(), "{kind:?}: nothing moves");
        }
    }
    // Toggling a Classic switch: the knob is at its target in the first frame.
    let t = theme(Look::Classic, true, true, false);
    let mut m = motion_for(&t);
    let edge = |b: &Batch| {
        // The knob: the narrower square on the track's free end.
        let k = b.instances().iter().filter(|i| i.params[1] == 0.0 && i.rect[2] < SW.w * 0.6 && i.rect[2] > 20.0).last().expect("a knob");
        k.rect[0] + k.rect[2] * 0.5
    };
    let off = drawn(&gl, &mut r, &t, &mut m, 9, |ui| draw_switch(ui, SW, false));
    let on = drawn(&gl, &mut r, &t, &mut m, 9, |ui| draw_switch(ui, SW, true));
    assert!(edge(&on) > edge(&off) + SW.w * 0.3, "the knob is across at once");
    assert!(!m.moving());
}

fn glass_pieces_in(inst: &[Instance], area: Rect) -> usize {
    inst.iter().filter(|i| i.params[3] == KIND_GLASS && Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]).contains(area.x + area.w * 0.5, area.y + area.h * 0.5)).count()
}

/// What the switch drew before its glass moment existed, pinned from Holo Manga at cdd0338: the
/// lens off, held or not. Matching them says the copy draws the same pieces.
#[test]
fn without_the_lens_a_switch_draws_exactly_what_it_always_did() {
    const PINS: [(bool, bool, u64); 4] = [(false, false, 7530942873748715787), (false, true, 1613721348991470026), (true, false, 17506160390654900276), (true, true, 15122566536449314091)];
    let (gl, mut r) = require_gpu();
    for (k, (dark, on, pin)) in PINS.into_iter().enumerate() {
        let t = theme(Look::Modern, dark, false, false);
        let mut m = motion_for(&t);
        let sw = Rect { x: 100.0, y: 100.0, w: 64.0 * D, h: 28.0 * D };
        let rest = hash(&drawn(&gl, &mut r, &t, &mut m, 800 + k as u64, |ui| draw_switch(ui, sw, on)));
        m.set_touch(Some((sw.x + sw.w * 0.5, sw.y + sw.h * 0.5)));
        let held = hash(&drawn(&gl, &mut r, &t, &mut m, 900 + k as u64, |ui| draw_switch(ui, sw, on)));
        assert_eq!(rest, held, "dark={dark} on={on}: holding it changes nothing without the lens");
        assert_eq!(rest, pin, "dark={dark} on={on}: the same pixels as Holo Manga");
    }
}

#[test]
fn with_frosted_glass_off_the_knob_still_swells_while_held_in_plain_white_and_settles_back() {
    let (gl, mut r) = require_gpu();
    for dark in [false, true] {
        let t = theme(Look::Modern, dark, false, false);
        let mut m = motion_for(&t);
        let rest = knob_of(&drawn(&gl, &mut r, &t, &mut m, 1200, |ui| draw_switch(ui, SW, false))).unwrap().h;
        m.set_touch(Some((SW.x + SW.w * 0.5, SW.y + SW.h * 0.5)));
        let mut b = Batch::new();
        for _ in 0..40 {
            m.advance(1000.0 / 60.0);
            b = drawn(&gl, &mut r, &t, &mut m, 1200, |ui| draw_switch(ui, SW, false));
        }
        assert_eq!(glass_pieces(&b), 0, "no glass without Frosted glass");
        assert!(knob_of(&b).unwrap().h > rest * 1.2, "held, the white knob has swelled");
        m.set_touch(None);
        for _ in 0..180 {
            m.advance(1000.0 / 60.0);
            b = drawn(&gl, &mut r, &t, &mut m, 1200, |ui| draw_switch(ui, SW, false));
        }
        assert!((knob_of(&b).unwrap().h - rest).abs() < 0.01, "let go, it settles back");
        assert!(!m.moving(), "and nothing asks for frames");
    }
}

#[test]
fn a_held_switch_knob_turns_to_glass_and_is_white_again_at_rest() {
    let (gl, mut r) = require_gpu();
    for dark in [false, true] {
        let t = theme(Look::Modern, dark, true, false);
        let mut m = motion_for(&t);
        let rest = drawn(&gl, &mut r, &t, &mut m, 3100, |ui| draw_switch(ui, SW, false));
        assert_eq!(glass_pieces(&rest), 0, "a switch at rest draws no glass");
        let track_h = rest.instances()[0].rect[3];
        m.set_touch(Some((SW.x + SW.w * 0.5, SW.y + SW.h * 0.5)));
        let mut b = Batch::new();
        for _ in 0..40 {
            m.advance(1000.0 / 60.0);
            b = drawn(&gl, &mut r, &t, &mut m, 3100, |ui| draw_switch(ui, SW, false));
        }
        let lens = b.instances().iter().find(|i| i.params[3] == KIND_GLASS).expect("the knob turned to glass");
        assert!(lens.extra[2] < 0.5 && lens.params[2] > 0.5, "real glass, marked as a lens");
        assert!(lens.rect[3] > track_h * 1.2 && lens.rect[2] > lens.rect[3], "a capsule standing out of the track's height");
        let white = b.instances().iter().filter(|i| i.params[3] != KIND_GLASS && i.color[0] > 0.9 && i.color[1] > 0.9 && i.color[2] > 0.9 && i.color[3] > 0.2 && i.rect[2] > i.rect[3] * 1.2 && (i.rect[3] - lens.rect[3]).abs() > 0.5).count();
        assert_eq!(white, 0, "one edge: no second outline");
        m.set_touch(None);
        for _ in 0..180 {
            m.advance(1000.0 / 60.0);
            b = drawn(&gl, &mut r, &t, &mut m, 3100, |ui| draw_switch(ui, SW, false));
        }
        assert_eq!(glass_pieces(&b), 0, "settled: white again");
        assert!(!m.moving());
    }
}

#[test]
fn with_reduce_motion_the_switch_has_no_glass_moment() {
    let (gl, mut r) = require_gpu();
    let t = theme(Look::Modern, false, true, true);
    let mut m = motion_for(&t);
    m.set_touch(Some((SW.x + SW.w * 0.5, SW.y + SW.h * 0.5)));
    for on in [false, true, false] {
        m.advance(300.0);
        assert_eq!(glass_pieces(&drawn(&gl, &mut r, &t, &mut m, 1300, |ui| draw_switch(ui, SW, on))), 0);
    }
}

#[test]
fn the_on_track_is_apples_green_in_both_themes_and_the_track_has_its_marks() {
    let (gl, mut r) = require_gpu();
    for (dark, green) in [(true, 0x30D158_u32), (false, 0x34C759)] {
        for frosted in [true, false] {
            let t = theme(Look::Modern, dark, frosted, false);
            let mut m = motion_for(&t);
            let b = drawn(&gl, &mut r, &t, &mut m, 7000, |ui| draw_switch(ui, SW, true));
            let c = b.instances()[0].color;
            let q = |v: f32| (v * 255.0).round() as u32;
            let got = (q(c[0]) << 16) | (q(c[1]) << 8) | q(c[2]);
            let diff = |a: u32, b: u32| ((a >> 16) & 0xFF).abs_diff((b >> 16) & 0xFF) + ((a >> 8) & 0xFF).abs_diff((b >> 8) & 0xFF) + (a & 0xFF).abs_diff(b & 0xFF);
            assert!(diff(got, green) <= 3, "dark={dark} frosted={frosted}: {got:06X}");
        }
    }
    // A bar on the free end when on, a ring when off.
    let t = theme(Look::Modern, true, true, false);
    for on in [true, false] {
        let mut m = motion_for(&t);
        let b = drawn(&gl, &mut r, &t, &mut m, 7200, |ui| draw_switch(ui, SW, on));
        let rects: Vec<[f32; 4]> = b.instances().iter().map(|i| i.rect).collect();
        let (track, knob_w) = (rects[0], 36.0 * D);
        let marks: Vec<&[f32; 4]> = rects.iter().skip(1).filter(|r| r[2] < knob_w * 0.5 && r[3] < track[3] && r[0] >= track[0] && r[0] + r[2] <= track[0] + track[2]).collect();
        assert!(!marks.is_empty(), "on={on}: no mark on the track");
        let knob = rects.iter().skip(1).find(|r| r[2] > knob_w * 0.9).expect("the knob");
        let mid = track[0] + track[2] * 0.5;
        assert_eq!(marks[0][0] + marks[0][2] * 0.5 < mid, knob[0] > mid - knob[2] * 0.5, "on={on}: the mark sits on the free side");
    }
}

#[test]
fn a_tick_is_a_filled_disc_with_a_check_or_an_empty_ring() {
    let (gl, mut r) = require_gpu();
    let t = theme(Look::Modern, true, true, false);
    let mut m = motion_for(&t);
    let sel = drawn(&gl, &mut r, &t, &mut m, 1, |ui| draw_tick(ui, 100.0, 100.0, true));
    let empty = drawn(&gl, &mut r, &t, &mut m, 1, |ui| draw_tick(ui, 100.0, 100.0, false));
    assert!(sel.instances().len() >= 3 && sel.instances()[0].params[1] == 0.0, "a disc and the check strokes");
    assert_eq!(empty.instances().len(), 1);
    assert!(empty.instances()[0].params[1] > 0.0, "a ring: an outline");
}

// ---- Chips ----

fn one_chip(gl: &Gl, r: &mut Renderer, look: Look, frosted: bool, chosen: bool) -> Batch {
    let t = theme(look, true, frosted, false);
    let mut m = motion_for(&t);
    let pal = t.palette();
    let w = r.measure("Reading", pal.px(Role::Chip, D), 400.0, pal.weight(Role::Chip));
    let rect = gp::chip_rect(40.0, 40.0, w, D);
    drawn(gl, r, &t, &mut m, 1, |ui| draw_chip(ui, rect, "Reading", chosen))
}

fn outline_of(b: &Batch) -> Vec<([i32; 4], [i32; 2])> {
    let q = |v: f32| (v * 10.0).round() as i32;
    b.instances().iter().map(|i| ([q(i.rect[0]), q(i.rect[1]), q(i.rect[2]), q(i.rect[3])], [q(i.params[0]), q(i.params[1])])).collect()
}

fn chip_glass(b: &Batch) -> usize {
    b.instances().iter().filter(|i| i.params[3] == KIND_GLASS && (i.rect[3] - 36.0 * D).abs() < 0.6).count()
}

#[test]
fn a_chip_has_one_shape_in_modern_with_frosted_glass_on_or_off() {
    let (gl, mut r) = require_gpu();
    for chosen in [false, true] {
        let on = one_chip(&gl, &mut r, Look::Modern, true, chosen);
        let off = one_chip(&gl, &mut r, Look::Modern, false, chosen);
        assert_eq!(chip_glass(&on), 1, "a capsule with its rim");
        assert_eq!(chip_glass(&off), 1, "Frosted glass off: the same capsule in plain colour");
        assert_eq!(outline_of(&on), outline_of(&off), "the same places, sizes, corners and lines (chosen={chosen})");
    }
    assert_eq!(chip_glass(&one_chip(&gl, &mut r, Look::Classic, true, false)), 0, "Classic: flat");
    for chosen in [false, true] {
        let a = one_chip(&gl, &mut r, Look::Classic, true, chosen).instances().len();
        let b = one_chip(&gl, &mut r, Look::Classic, false, chosen).instances().len();
        assert_eq!(a, b, "Classic ignores the switch");
    }
}

#[test]
fn the_chosen_glass_chip_is_marked_with_the_accent_fill_and_the_others_are_not() {
    let (gl, mut r) = require_gpu();
    let tint = holo_glass_draw::Rgba::hex(MODERN_DARK.main).premul();
    let has_tint = |b: &Batch| b.instances().iter().any(|i| i.params[3] != KIND_GLASS && i.color == tint);
    let chosen = one_chip(&gl, &mut r, Look::Modern, true, true);
    let plain = one_chip(&gl, &mut r, Look::Modern, true, false);
    assert_eq!(chip_glass(&chosen), 1, "the chosen chip is glass too");
    assert!(has_tint(&chosen) && !has_tint(&plain));
    // A glass chip costs two more pieces than a flat one (the shadow and the light rim); the
    // chosen one two more again (its fill and the rim kept round it).
    let flat = one_chip(&gl, &mut r, Look::Classic, false, false).instances().len();
    let glass = plain.instances().len();
    assert_eq!(glass, flat + 2);
    assert_eq!(chosen.instances().len(), glass + 2);
}

#[test]
fn chips_scrolled_out_of_the_row_are_not_drawn_and_the_end_fades_when_cut() {
    let (gl, mut r) = require_gpu();
    let t = theme(Look::Modern, true, true, false);
    let mut m = motion_for(&t);
    let ws: Vec<f32> = (0..40).map(|_| 60.0 * D).collect();
    let row = chip_row(16.0 * D, 200.0, 1080.0 - 16.0 * D, &ws, 0.0, D);
    let labels: Vec<&str> = (0..40).map(|_| "Chip").collect();
    let b = drawn(&gl, &mut r, &t, &mut m, 2, |ui| draw_chips(ui, &row, &labels, 0));
    let n = chip_glass(&b);
    assert!((2..12).contains(&n), "forty chips, only the ones in view drawn: {n}");
    assert!(b.instances().iter().any(|i| i.params[3] != KIND_GLASS && i.rect[2] > 0.0 && (i.rect[0] + i.rect[2] - row.right).abs() < 1.0 && i.color[3] > 0.8), "the fade ends solid at the row's end");
    let far = chip_row(16.0 * D, 200.0, 1080.0 - 16.0 * D, &ws, 3000.0, D);
    let later = drawn(&gl, &mut r, &t, &mut m, 2, |ui| draw_chips(ui, &far, &labels, 0));
    assert!((1..12).contains(&chip_glass(&later)));
}

// ---- Segmented ----

fn segmented_board(gl: &Gl, r: &mut Renderer, t: &Theme, m: &mut Motion, active: usize, page: u64) -> Batch {
    let seg = gp::segmented(50.0, 50.0, 300.0 * D, 3, D);
    drawn(gl, r, t, m, page, |ui| draw_segmented(ui, &seg, &["Day", "Week", "Month"], active))
}

#[test]
fn at_rest_the_chosen_segment_is_a_flat_capsule_and_glass_only_while_touched() {
    let (gl, mut r) = require_gpu();
    for dark in [false, true] {
        let t = theme(Look::Modern, dark, true, false);
        let mut m = motion_for(&t);
        let b = segmented_board(&gl, &mut r, &t, &mut m, 0, 2000);
        assert_eq!(glass_pieces(&b), 0, "at rest the chosen segment is flat, not glass");
        let seg = gp::segmented(50.0, 50.0, 300.0 * D, 3, D);
        let thumb = b.instances().iter().find(|i| i.params[3] == 0.0 && (i.rect[2] - seg.thumbs[0].w).abs() < 1.0 && i.color[3] > 0.2 && i.params[0] > 0.0).expect("the lighter capsule");
        assert!((thumb.params[0] - thumb.rect[3] * 0.5).abs() < 1.0, "fully round ends");
        assert!(!m.moving());
        m.set_touch(Some((60.0, 60.0)));
        let mut held = Batch::new();
        for _ in 0..12 {
            m.advance(1000.0 / 60.0);
            held = segmented_board(&gl, &mut r, &t, &mut m, 0, 2000);
        }
        assert_eq!(glass_pieces(&held), 1, "touched: one glass thumb, painted late so it bends the words");
        m.set_touch(None);
        for _ in 0..120 {
            m.advance(1000.0 / 60.0);
            segmented_board(&gl, &mut r, &t, &mut m, 0, 2000);
        }
        assert!(!m.moving());
        assert_eq!(glass_pieces(&segmented_board(&gl, &mut r, &t, &mut m, 0, 2000)), 0);
    }
}

#[test]
fn the_thumb_slides_to_the_chosen_part_and_every_label_is_in_the_text_colour() {
    let (gl, mut r) = require_gpu();
    let t = theme(Look::Modern, true, false, false);
    let mut m = motion_for(&t);
    let seg = gp::segmented(50.0, 50.0, 300.0 * D, 3, D);
    let thumb_x = |b: &Batch| b.instances().iter().find(|i| i.params[3] == 0.0 && (i.rect[2] - seg.thumbs[0].w).abs() < 1.0 && i.params[0] > 0.0 && i.color[3] > 0.2).map(|i| i.rect[0]);
    let first = segmented_board(&gl, &mut r, &t, &mut m, 0, 2100);
    assert!((thumb_x(&first).unwrap() - seg.thumbs[0].x).abs() < 0.5);
    segmented_board(&gl, &mut r, &t, &mut m, 2, 2100);
    m.advance(16.0);
    let mid = thumb_x(&segmented_board(&gl, &mut r, &t, &mut m, 2, 2100)).unwrap();
    assert!(mid > seg.thumbs[0].x + 0.5 && mid < seg.thumbs[2].x - 0.5, "on its way: {mid}");
    m.advance(2000.0);
    let end = segmented_board(&gl, &mut r, &t, &mut m, 2, 2100);
    assert!((thumb_x(&end).unwrap() - seg.thumbs[2].x).abs() < 0.5);
    assert!(!m.moving());
    for g in end.instances().iter().filter(|i| i.params[3] == holo_glass_draw::batch::KIND_GLYPH && i.color[3] > 0.5) {
        let a = g.color[3];
        let c = |v: u32, sh: u32| ((v >> sh) & 0xFF) as f32 / 255.0;
        assert!((g.color[0] / a - c(MODERN_DARK.text, 16)).abs() < 0.03 && (g.color[2] / a - c(MODERN_DARK.text, 0)).abs() < 0.03, "a label is not in the text colour");
    }
    // Reduce motion: no slide at all.
    let t = theme(Look::Modern, true, true, true);
    let mut m = motion_for(&t);
    segmented_board(&gl, &mut r, &t, &mut m, 0, 2200);
    segmented_board(&gl, &mut r, &t, &mut m, 2, 2200);
    assert!((thumb_x(&segmented_board(&gl, &mut r, &t, &mut m, 2, 2200)).unwrap() - seg.thumbs[2].x).abs() < 0.5, "at once");
    assert!(MARK_LIFT_MIN > 0.0);
}

// ---- Slider ----

fn slider(gl: &Gl, r: &mut Renderer, t: &Theme, m: &mut Motion, held: bool, page: u64) -> Batch {
    drawn(gl, r, t, m, page, |ui| draw_slider(ui, SLIDER, &Slider { frac: 0.4, from_right: false, held }))
}

#[test]
fn without_the_lens_the_slider_draws_exactly_what_it_always_did() {
    // Pinned from Holo Manga at cdd0338: the lens off, held or not.
    const PINS: [(bool, u64); 2] = [(false, 17356741650944601644), (true, 4058422886589209243)];
    let (gl, mut r) = require_gpu();
    let t = theme(Look::Modern, true, false, false);
    let mut m = motion_for(&t);
    m.set_touch(Some((SLIDER.x + SLIDER.w * 0.4, SLIDER.y + SLIDER.h * 0.5)));
    for (k, (held, pin)) in PINS.into_iter().enumerate() {
        let b = slider(&gl, &mut r, &t, &mut m, held, 6000 + k as u64);
        assert_eq!(glass_pieces(&b), 0);
        assert_eq!(hash(&b), pin, "held {held}");
    }
}

#[test]
fn a_held_slider_knob_turns_to_a_glass_lens_and_goes_back_to_the_white_knob() {
    let (gl, mut r) = require_gpu();
    let t = theme(Look::Modern, true, true, false);
    let mut m = motion_for(&t);
    let rest = slider(&gl, &mut r, &t, &mut m, false, 6100);
    assert_eq!(glass_pieces(&rest), 0, "at rest the knob is the plain white one");
    let mut held = rest;
    for _ in 0..40 {
        m.advance(1000.0 / 60.0);
        held = slider(&gl, &mut r, &t, &mut m, true, 6100);
    }
    let lens = held.instances().iter().find(|i| i.params[3] == KIND_GLASS).expect("the knob turned to glass while held");
    assert!(lens.extra[2] < 0.5 && lens.params[2] > 0.5, "real glass, marked as a lens");
    assert!(lens.rect[2] > 30.0 * D && lens.rect[3] > 24.0 * D, "bigger than the resting knob");
    let cx = lens.rect[0] + lens.rect[2] * 0.5;
    assert!((cx - (SLIDER.x + SLIDER.w * 0.4)).abs() < 1.0, "centred on the value: {cx}");
    for _ in 0..120 {
        m.advance(1000.0 / 60.0);
        slider(&gl, &mut r, &t, &mut m, false, 6100);
    }
    assert_eq!(glass_pieces(&slider(&gl, &mut r, &t, &mut m, false, 6100)), 0, "back to the white knob");
    assert!(!m.moving());
}

#[test]
fn the_slider_knob_is_apples_white_capsule_37_by_24_and_the_fill_is_the_accent() {
    let (gl, mut r) = require_gpu();
    let t = theme(Look::Modern, true, true, false);
    let mut m = motion_for(&t);
    let b = slider(&gl, &mut r, &t, &mut m, false, 6200);
    let knob = knob_of(&b).expect("a white capsule knob");
    assert!((knob.w - 37.0 * D).abs() < 0.5 && (knob.h - 24.0 * D).abs() < 0.5, "{knob:?}");
    assert!(b.instances().iter().any(|i| i.params[3] != KIND_GLASS && i.rect[1] > SLIDER.y && (i.color[2] - 1.0).abs() < 0.01 && i.color[0] < 0.1 && i.rect[3] < 6.0 * D), "the blue filled part");
    // Classic: a flat square handle and a flat track, nothing that grows.
    let t = theme(Look::Classic, true, true, false);
    let mut m = motion_for(&t);
    m.set_touch(Some((SLIDER.x + SLIDER.w * 0.4, SLIDER.y + SLIDER.h * 0.5)));
    let held = slider(&gl, &mut r, &t, &mut m, true, 6300);
    let rest = slider(&gl, &mut r, &t, &mut m, false, 6300);
    assert_eq!(held.instances().len(), rest.instances().len());
    assert!(held.instances().iter().all(|i| i.params[0] == 0.0 && i.params[3] != KIND_GLASS));
}

// ---- Every control in every variant, with pictures ----

#[test]
fn controls_draw_in_every_variant() {
    let (gl, mut r) = require_gpu();
    for kind in [Kind::Button, Kind::Switch, Kind::Chips, Kind::Segmented, Kind::Slider] {
        for variant in 0..VARIANTS.len() {
            let s = samples::setup(variant, Size::Phone);
            let mut m = motion_for(&s.theme);
            let (img, instances, drawn) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
            let own = instances.iter().filter(|i| i.rect[0] >= drawn.frame.x - 2.0 && i.rect[0] + i.rect[2] <= drawn.frame.x + drawn.frame.w + 2.0 && i.rect[1] >= drawn.frame.y - 2.0 && i.rect[1] + i.rect[3] <= drawn.frame.y + drawn.frame.h + 2.0).count();
            assert!(own >= 3, "{kind:?} {}: only {own} pieces inside its frame", VARIANTS[variant].0);
            let glyphs = instances.iter().filter(|i| i.params[3] == holo_glass_draw::batch::KIND_GLYPH).count();
            let name = format!("{kind:?} {}", VARIANTS[variant].0);
            match kind {
                Kind::Button => assert!(glyphs >= 12, "{name}: the words of the four buttons and the text capsule: {glyphs}"),
                Kind::Chips => assert!(glyphs >= 15, "{name}: five chips with words: {glyphs}"),
                Kind::Segmented => assert!(glyphs >= 9, "{name}: three labels: {glyphs}"),
                Kind::Switch => assert!(knob_of_any(&instances).is_some(), "{name}: a knob"),
                _ => assert!(instances.iter().any(|i| i.params[3] != KIND_GLASS && i.rect[3] < 6.0 * s.screen.d && i.rect[2] > 100.0 && i.rect[1] > drawn.frame.y - 1.0 && i.rect[1] < drawn.frame.y + drawn.frame.h), "{name}: the track"),
            }
            let w = s.screen.w as u32;
            let (fx, fy) = (drawn.frame.x as u32, drawn.frame.y as u32);
            let corner = px(&img, w, 2, 2);
            assert!((fy..fy + drawn.frame.h as u32).step_by(3).any(|y| (fx..fx + drawn.frame.w as u32).step_by(3).any(|x| px(&img, w, x, y) != corner)), "{name}: something is drawn in the frame");
            save_png(&format!("{}-{}", kind.name(), VARIANTS[variant].0), s.screen.w as u32, s.screen.h as u32, &img);
        }
    }
}

/// The measured button parts lie inside the room the layout-only frame gives them.
#[test]
fn measured_button_parts_lie_inside_the_sample_frame() {
    let (gl, mut r) = require_gpu();
    for variant in [0, 3] {
        for size in Size::ALL {
            let s: SampleSetup = samples::setup(variant, size);
            let mut m = motion_for(&s.theme);
            let (_, _, _) = shot(&gl, &mut r, &s, &mut m, |ui| {
                let parts = samples::button_parts_with(&s, &mut |t, role| label_w(ui, t, role));
                let (frame, _) = samples::frame(Kind::Button, &s);
                for p in parts {
                    assert!(p.x >= frame.x - 0.5 && p.y >= frame.y - 0.5 && p.x + p.w <= frame.x + frame.w + 0.5 && p.y + p.h <= frame.y + frame.h + 0.5, "{p:?} outside {frame:?}");
                }
                samples::Drawn { kind: Kind::Button, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
            });
        }
    }
}


// ---- Pictures of every control in every state ----

mod pictures {
    use super::*;
    use crate::icons::{Icon, LineIcon};
    use holo_glass_platform::render::GlassPress;

    /// The three looks the boards show: Modern light, Modern dark and Classic (the variant index).
    pub const LOOKS: [(&str, usize); 3] = [("modern-light", 1), ("modern-dark", 0), ("classic", 3)];

    fn save_crop(name: &str, img: &[u8], s: &SampleSetup, area: Rect) {
        let Ok(dir) = std::env::var("HG_SHOTS") else { return };
        std::fs::create_dir_all(&dir).expect("HG_SHOTS folder");
        let m = 12.0 * s.screen.d;
        let (w, h) = (s.screen.w as u32, s.screen.h as u32);
        let x0 = (area.x - m).max(0.0) as u32;
        let y0 = (area.y - m).max(0.0) as u32;
        let x1 = ((area.x + area.w + m) as u32).min(w);
        let y1 = ((area.y + area.h + m) as u32).min(h);
        let full = image::RgbaImage::from_raw(w, h, img.to_vec()).expect("picture size");
        image::imageops::crop_imm(&full, x0, y0, x1 - x0, y1 - y0).to_image().save(format!("{dir}/{name}.png")).expect("save png");
    }

    /// Draws the sample page and then `piece` (after `held`: a finger down at that point for a
    /// while) and returns the picture and the piece's frame.
    fn take(gl: &Gl, r: &mut Renderer, s: &SampleSetup, kind: Kind, held: Option<(f32, f32)>, piece: &dyn Fn(&mut Ui)) -> Vec<u8> {
        let mut m = motion_for(&s.theme);
        let modern = s.theme.palette().round && !s.theme.palette().square;
        let blank = Drawn0;
        let go = |m: &mut Motion, r: &mut Renderer, down: Option<(f32, f32)>| {
            shot(gl, r, s, m, |ui| {
                ui.r.press = match down {
                    Some(at) if modern => ui.motion.glass_press(at, true, ui.screen.d),
                    _ => GlassPress { scale: 1.0, ..GlassPress::default() },
                };
                samples::draw_backdrop(ui, kind);
                piece(ui);
                blank.drawn()
            })
            .0
        };
        let mut img = go(&mut m, r, None);
        if let Some(at) = held {
            m.set_touch(Some(at));
            if modern {
                m.press(true, true);
            }
            for _ in 0..16 {
                m.advance(1000.0 / 60.0);
                img = go(&mut m, r, Some(at));
            }
        }
        img
    }

    struct Drawn0;
    impl Drawn0 {
        fn drawn(&self) -> samples::Drawn {
            samples::Drawn { kind: Kind::Button, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
        }
    }

    fn centre(r: Rect) -> (f32, f32) {
        (r.x + r.w * 0.5, r.y + r.h * 0.5)
    }

    #[test]
    fn control_pictures_in_every_look_and_state() {
        let (gl, mut r) = require_gpu();
        for (look, variant) in pictures::LOOKS {
            let s = samples::setup(variant, Size::Phone);
            let d = s.screen.d;
            let sample = |kind: Kind| move |ui: &mut Ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                let _ = samples::draw_piece(ui, kind);
            };
            // Button.
            let parts = samples::button_parts(&s);
            let frame = samples::frame(Kind::Button, &s).0;
            let img = take(&gl, &mut r, &s, Kind::Button, None, &sample(Kind::Button));
            save_crop(&format!("button-{look}-resting"), &img, &s, frame);
            // Measured parts for the finger: the primary button is the first part.
            let img = take(&gl, &mut r, &s, Kind::Button, Some(centre(parts[0])), &sample(Kind::Button));
            save_crop(&format!("button-{look}-pressed"), &img, &s, frame);
            let danger = |ui: &mut Ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                let rect = Rect::new(frame.x, frame.y, 300.0 * d, 48.0 * d);
                draw_button(ui, &Button { label: "Delete all", kind: ButtonKind::Primary, danger: true, size: ButtonSize::Main }, rect);
                let cap = capsule(frame.x + 150.0 * d, frame.y + 88.0 * d, 2, d);
                draw_capsule_icons(ui, &cap, &[Glyph::Close, Glyph::Icon(Icon::Line(LineIcon::Gear))], ui.theme.control_fill());
            };
            let img = take(&gl, &mut r, &s, Kind::Button, None, &danger);
            save_crop(&format!("button-{look}-danger-main"), &img, &s, Rect::new(frame.x, frame.y, 300.0 * d, 120.0 * d));
            // Switch and ticks.
            let sw = samples::switch_parts(&s);
            let frame = samples::frame(Kind::Switch, &s).0;
            let img = take(&gl, &mut r, &s, Kind::Switch, None, &sample(Kind::Switch));
            save_crop(&format!("switch-{look}-resting"), &img, &s, frame);
            let img = take(&gl, &mut r, &s, Kind::Switch, Some(centre(sw[1])), &sample(Kind::Switch));
            save_crop(&format!("switch-{look}-held"), &img, &s, frame);
            // Chips.
            let row = samples::chips_parts(&s);
            let frame = samples::frame(Kind::Chips, &s).0;
            let img = take(&gl, &mut r, &s, Kind::Chips, None, &sample(Kind::Chips));
            save_crop(&format!("chips-{look}-resting"), &img, &s, frame);
            let img = take(&gl, &mut r, &s, Kind::Chips, Some(centre(row.rects[1])), &sample(Kind::Chips));
            save_crop(&format!("chips-{look}-pressed"), &img, &s, frame);
            let third = |ui: &mut Ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                let row = samples::chips_parts_with(&s, &mut |t, role| label_w(ui, t, role));
                draw_chips(ui, &row, &samples::values::CHIPS, 2);
            };
            let img = take(&gl, &mut r, &s, Kind::Chips, None, &third);
            save_crop(&format!("chips-{look}-selected-third"), &img, &s, frame);
            // Segmented.
            let frame = samples::frame(Kind::Segmented, &s).0;
            let img = take(&gl, &mut r, &s, Kind::Segmented, None, &sample(Kind::Segmented));
            save_crop(&format!("segmented-{look}-resting"), &img, &s, frame);
            let img = take(&gl, &mut r, &s, Kind::Segmented, Some(centre(frame)), &sample(Kind::Segmented));
            save_crop(&format!("segmented-{look}-held"), &img, &s, frame);
            let third = |ui: &mut Ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                draw_segmented(ui, &samples::segmented_parts(&s), &samples::values::SEGMENTS, 2);
            };
            let img = take(&gl, &mut r, &s, Kind::Segmented, None, &third);
            save_crop(&format!("segmented-{look}-selected-third"), &img, &s, frame);
            // Slider.
            let touch = samples::slider_parts(&s);
            let knob_at = (touch.x + touch.w * samples::values::SLIDER_FRAC, touch.y + touch.h * 0.5);
            let img = take(&gl, &mut r, &s, Kind::Slider, None, &sample(Kind::Slider));
            save_crop(&format!("slider-{look}-resting"), &img, &s, touch);
            let held = |ui: &mut Ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                draw_slider(ui, samples::slider_parts(&s), &Slider { frac: samples::values::SLIDER_FRAC, from_right: false, held: true });
            };
            let img = take(&gl, &mut r, &s, Kind::Slider, Some(knob_at), &held);
            save_crop(&format!("slider-{look}-held"), &img, &s, touch);
        }
    }
}

/// The row's end fades into the page colour: on the plain page the last column is the page and
/// there is no hard edge anywhere inside the fade or after it.
#[test]
fn the_chip_rows_end_fades_into_the_page_colour_with_no_hard_edge() {
    let (gl, mut r) = require_gpu();
    for variant in [0, 1, 3] {
        let s = samples::setup(variant, Size::Phone);
        let (d, w) = (s.screen.d, s.screen.w as u32);
        let mut m = motion_for(&s.theme);
        let (img, _, _) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, Kind::Chips, 0.0, Words::Normal));
        let bg = s.theme.palette().bg;
        let page = [(bg >> 16) as i32, (bg >> 8 & 0xFF) as i32, (bg & 0xFF) as i32];
        let row = samples::chips_parts(&s);
        assert!(row.fade, "the sample's last chip runs past the row's end");
        let (y0, h) = (row.rects[0].y, row.rects[0].h);
        let name = VARIANTS[variant].0;
        let col = |x: u32, y: u32| {
            let p = px(&img, w, x, y);
            [p[0] as i32, p[1] as i32, p[2] as i32]
        };
        let dist = |a: [i32; 3], b: [i32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<i32>();
        let right = row.right as u32;
        // Rows of pixels through the chips, clear of their words: near the top and near the foot.
        for y in [y0 + 5.0 * d, y0 + h - 5.0 * d] {
            let y = y as u32;
            // From the start of the fade to the screen's edge, neighbours differ by a small step only.
            let from = right - (gp::CHIP_FADE_DP * d) as u32;
            let mut worst = 0;
            for x in from..w - 1 {
                worst = worst.max(dist(col(x, y), col(x + 1, y)));
            }
            assert!(worst <= 40, "{name}: a hard edge of {worst} inside the fade, row y={y}");
            // At the end of the fade the page colour, to within the last slice's sliver.
            assert!(dist(col(right - 1, y), page) <= 12, "{name}: the fade's last column {:?} is not the page {page:?}", col(right - 1, y));
        }
    }
}
