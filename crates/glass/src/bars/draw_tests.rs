//! Drawing the bars on the real graphics card: the tab mark's slide, the search field growing out
//! of its button, toasts, progress and the headers, in every look, ported from Holo Manga's
//! `tab_mark_motion_tests`, `tab_mark_contrast_tests`, `message_pill_screen_tests` and
//! `loading_tests`. Pictures: `HG_SHOTS=<folder>`.

use super::draw::{draw_activity, draw_bar, ink, SPOKES};
use super::*;
use crate::kind::Kind;
use crate::motion::{Channel, Motion};
use crate::palette::{CLASSIC_DESK, MODERN_DARK, MODERN_LIGHT};
use crate::samples::{self, SampleSetup, Size, Words, VARIANTS};
use crate::test_gpu::{require_gpu, shot};
use holo_glass_draw::batch::{Batch, Instance, KIND_GLASS, KIND_GLYPH, KIND_SHAPE};
use holo_glass_draw::Rect;
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;

const MODERN_DARK_V: usize = 0;
const MODERN_LIGHT_V: usize = 1;
const SOLID_V: usize = 2;
const CLASSIC_V: usize = 3;

fn motion_for(s: &SampleSetup) -> Motion {
    let mut m = Motion::new();
    m.frozen = true;
    m.set_theme(&s.theme);
    m
}

fn blank(kind: Kind) -> samples::Drawn {
    samples::Drawn { kind, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
}

/// What the piece alone draws (after the sample picture or page).
fn piece_only(gl: &Gl, r: &mut Renderer, s: &SampleSetup, m: &mut Motion, kind: Kind) -> Vec<Instance> {
    let mut backdrop = 0;
    let (_, inst, _) = shot(gl, r, s, m, |ui| {
        let theme = ui.theme;
        ui.motion.set_theme(&theme);
        samples::draw_backdrop(ui, kind);
        backdrop = ui.batch.len();
        samples::draw_piece(ui, kind)
    });
    inst[backdrop..].to_vec()
}

fn is_shadow(i: &Instance) -> bool {
    i.params[3] == KIND_SHAPE && i.params[2] > 0.0 && i.params[1] == 0.0
}

/// The tab mark in a frame of the tab bar: the one non-shadow, non-word piece the size of a tab.
fn mark_of(inst: &[Instance], s: &SampleSetup) -> Option<Rect> {
    let it0 = crate::glass_parts::bar_item(samples::tab_bar_parts(s).bar, 0, 5, s.screen.d);
    inst.iter()
        .filter(|i| i.params[3] != KIND_GLYPH && !is_shadow(i))
        .filter(|i| (i.rect[3] - it0.h).abs() < it0.h * 0.1 && i.rect[2] > it0.w * 0.9 && i.rect[2] < it0.w * 2.0 && (i.rect[1] + i.rect[3] * 0.5 - (it0.y + it0.h * 0.5)).abs() < 6.0)
        .map(|i| Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]))
        .next()
}

fn centre_x(r: Rect) -> f32 {
    r.x + r.w * 0.5
}

fn column_centre(s: &SampleSetup, i: usize) -> f32 {
    centre_x(crate::glass_parts::bar_item(samples::tab_bar_parts(s).bar, i, 5, s.screen.d))
}

#[test]
fn the_tab_mark_slides_to_the_chosen_tab_and_stops() {
    let (gl, mut r) = require_gpu();
    for variant in [MODERN_DARK_V, MODERN_LIGHT_V, SOLID_V] {
        let s = samples::setup(variant, Size::Phone);
        let mut m = motion_for(&s);
        let at_rest = mark_of(&piece_only(&gl, &mut r, &s, &mut m, Kind::TabBar), &s).expect("the mark");
        assert!((centre_x(at_rest) - column_centre(&s, 2)).abs() < 0.6, "{variant}: first seen on its tab");
        assert!(!m.moving());
        m.aim(Channel::TabX, 4.0);
        let mut last = centre_x(at_rest);
        let mut travelled = 0;
        for _ in 0..40 {
            m.advance(1000.0 / 60.0);
            let now = mark_of(&piece_only(&gl, &mut r, &s, &mut m, Kind::TabBar), &s).expect("the mark stays one piece");
            assert!(centre_x(now) >= last - 0.05, "{variant}: it never goes back (overshoot aside): {last} to {}", centre_x(now));
            if centre_x(now) > last + 0.5 {
                travelled += 1;
            }
            last = centre_x(now);
            if last > column_centre(&s, 4) + 1.0 {
                break;
            }
        }
        assert!(travelled >= 4, "{variant}: it slides, frame by frame ({travelled} frames moved)");
        m.advance(2000.0);
        let done = mark_of(&piece_only(&gl, &mut r, &s, &mut m, Kind::TabBar), &s).unwrap();
        assert!((centre_x(done) - column_centre(&s, 4)).abs() < 0.6, "{variant}: on column four: {} against {}", centre_x(done), column_centre(&s, 4));
        assert!((done.w - at_rest.w).abs() < 0.6, "{variant}: the same width again, no stretch left");
        assert!(!m.moving(), "{variant}: nothing asks for another frame");
    }
}

#[test]
fn reduced_motion_puts_the_mark_on_its_tab_without_a_slide() {
    let (gl, mut r) = require_gpu();
    let mut s = samples::setup(MODERN_DARK_V, Size::Phone);
    s.theme.reduce_motion = true;
    let mut m = motion_for(&s);
    piece_only(&gl, &mut r, &s, &mut m, Kind::TabBar);
    m.aim(Channel::TabX, 4.0);
    m.advance(16.0);
    let first = mark_of(&piece_only(&gl, &mut r, &s, &mut m, Kind::TabBar), &s).expect("the mark");
    assert!((centre_x(first) - column_centre(&s, 4)).abs() < 0.6, "on the new tab at once: {} against {}", centre_x(first), column_centre(&s, 4));
    assert!((first.w - crate::glass_parts::bar_item(samples::tab_bar_parts(&s).bar, 0, 5, s.screen.d).w).abs() < 0.6, "and not stretched");
}

#[test]
fn classics_mark_is_on_its_tab_the_first_frame_and_square() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(CLASSIC_V, Size::Phone);
    let mut m = motion_for(&s);
    piece_only(&gl, &mut r, &s, &mut m, Kind::TabBar);
    m.aim(Channel::TabX, 4.0);
    let inst = piece_only(&gl, &mut r, &s, &mut m, Kind::TabBar);
    let mark = mark_of(&inst, &s).expect("the mark");
    assert!((centre_x(mark) - column_centre(&s, 4)).abs() < 0.6, "no slide in Classic");
    assert!(!m.moving());
}

/// One search frame at `grow`: the instances of the piece alone.
fn search_at(gl: &Gl, r: &mut Renderer, s: &SampleSetup, grow: f32) -> Vec<Instance> {
    let mut m = motion_for(s);
    let l = samples::search_parts(s);
    let f = SearchField { text: samples::values::SEARCH_TEXT, hint: samples::values::SEARCH_HINT, focused: false };
    shot(gl, r, s, &mut m, |ui| {
        samples::draw_backdrop(ui, Kind::SearchField);
        draw_search_field(ui, &f, &l, grow);
        blank(Kind::SearchField)
    })
    .1
}

#[test]
fn the_search_field_grows_from_its_button() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK_V, Size::Phone);
    let l = samples::search_parts(&s);
    let field_at = |grow: f32, gl: &Gl, r: &mut Renderer| -> Option<Rect> {
        // The field is the grey capsule: the widest plain, solid, rounded shape that is not the page.
        let page = holo_glass_draw::Rgba::hex(s.theme.palette().bg).premul();
        search_at(gl, r, &s, grow)
            .iter()
            .filter(|i| i.params[3] == KIND_SHAPE && i.params[1] == 0.0 && i.params[2] == 0.0 && i.params[0] > 1.0 && i.rect[3] > 30.0 && i.color[3] > 0.01 && i.color != page)
            .max_by(|a, b| a.rect[2].partial_cmp(&b.rect[2]).unwrap())
            .map(|i| Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]))
    };
    assert!(field_at(0.0, &gl, &mut r).is_none(), "closed: only the button");
    let mid = field_at(0.3, &gl, &mut r).expect("the field at 0.3");
    assert!(mid.w > l.button.w && mid.w < l.field.w, "growing: {mid:?}");
    assert!(mid.x + mid.w <= l.field.x + l.field.w + 1.0 && mid.x >= l.field.x - 1.0, "inside its final width");
    // The right ends stay together: the field grows out of the button toward the left.
    assert!((mid.x + mid.w - (l.button.x + l.button.w)).abs() < (l.field.x + l.field.w - (l.button.x + l.button.w)).abs() + 1.0);
    let whole = field_at(1.0, &gl, &mut r).expect("the field open");
    assert!((whole.x - l.field.x).abs() < 0.6 && (whole.w - l.field.w).abs() < 0.6 && (whole.h - l.field.h).abs() < 0.6, "open it is its layout: {whole:?} against {:?}", l.field);
    // The button's glass is under the growth and gone when open.
    let glass_at = |grow: f32, gl: &Gl, r: &mut Renderer| search_at(gl, r, &s, grow).iter().any(|i| i.params[3] == KIND_GLASS && i.color[3] > 0.0 && (i.rect[0] - l.button.x).abs() < 1.0);
    assert!(glass_at(0.0, &gl, &mut r), "the button is there closed");
    assert!(!glass_at(1.0, &gl, &mut r), "and not when the field is open");
}

#[test]
fn the_search_field_shows_its_text_and_a_cross_only_with_text() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_LIGHT_V, Size::Phone);
    let run = |text: &'static str, gl: &Gl, r: &mut Renderer| {
        let mut m = motion_for(&s);
        let l = crate::bars::search_layout(&s.screen, !text.is_empty(), 0.0);
        let f = SearchField { text, hint: "Search", focused: false };
        let inst = shot(gl, r, &s, &mut m, |ui| {
            samples::draw_backdrop(ui, Kind::SearchField);
            draw_search_field(ui, &f, &l, 1.0);
            blank(Kind::SearchField)
        })
        .1;
        let right = l.field.x + l.field.w - 44.0 * s.screen.d;
        let disc = inst.iter().filter(|i| i.params[3] == KIND_SHAPE && i.params[0] > 8.0 && i.rect[0] > right && (i.rect[2] - 18.0 * s.screen.d).abs() < 1.0).count();
        let letters = inst.iter().filter(|i| i.params[3] == KIND_GLYPH).count();
        (disc, letters)
    };
    let (disc, typed) = run("blue", &gl, &mut r);
    let (none, hint) = run("", &gl, &mut r);
    assert_eq!((disc, none), (1, 0), "the cross is there with text only");
    assert!(typed > 0 && hint > typed, "the hint ({hint} letters) is drawn when nothing is typed, the text ({typed}) when it is");
}

#[test]
fn reduced_motion_search_stays_in_place_and_only_fades() {
    let (gl, mut r) = require_gpu();
    let mut s = samples::setup(MODERN_DARK_V, Size::Phone);
    s.theme.reduce_motion = true;
    let l = samples::search_parts(&s);
    let inst = search_at(&gl, &mut r, &s, 0.3);
    let f = inst.iter().filter(|i| i.params[3] == KIND_SHAPE && i.params[1] == 0.0 && i.params[2] == 0.0 && i.rect[3] > 30.0 && i.color[3] > 0.0 && (i.rect[2] - l.field.w).abs() < 1.0).count();
    assert!(f >= 1, "the field is its final size from the first frame");
}

#[test]
fn a_spinner_keeps_frames_coming_only_while_shown() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK_V, Size::Phone);
    let mut m = motion_for(&s);
    let (spin, bar) = samples::progress_parts(&s);
    assert!(!m.moving());
    let frame = |p: Progress, at: Rect, gl: &Gl, r: &mut Renderer, m: &mut Motion| {
        m.begin_frame(1, 0.0);
        shot(gl, r, &s, m, |ui| {
            draw_progress(ui, &p, at, 0.0);
            blank(Kind::Progress)
        });
    };
    frame(Progress::Spinner, spin, &gl, &mut r, &mut m);
    assert!(m.moving(), "a spinner is on screen: the next frame is due");
    frame(Progress::Bar { frac: 0.4 }, bar, &gl, &mut r, &mut m);
    m.begin_frame(1, 0.0);
    assert!(!m.moving(), "a bar alone asks for nothing");
}

#[test]
fn the_spinner_turns_with_the_phase_the_app_gives() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK_V, Size::Phone);
    let (spin, _) = samples::progress_parts(&s);
    let at = |phase: f32, gl: &Gl, r: &mut Renderer| {
        let mut m = motion_for(&s);
        shot(gl, r, &s, &mut m, |ui| {
            draw_progress(ui, &Progress::Spinner, spin, phase);
            blank(Kind::Progress)
        })
        .0
    };
    assert_ne!(at(0.0, &gl, &mut r), at(0.13, &gl, &mut r), "one step on");
    assert_eq!(at(0.0, &gl, &mut r), at(1.0, &gl, &mut r), "a whole turn is the same picture");
}

#[test]
fn bars_draw_in_every_variant() {
    let (gl, mut r) = require_gpu();
    for variant in 0..VARIANTS.len() {
        for size in Size::ALL {
            let s = samples::setup(variant, size);
            let (w, h) = (s.screen.w, s.screen.h);
            for kind in [Kind::TopBar, Kind::TabBar, Kind::SearchField, Kind::Toast, Kind::Progress] {
                let mut m = motion_for(&s);
                let inst = piece_only(&gl, &mut r, &s, &mut m, kind);
                let name = format!("{} {size:?} {kind:?}", VARIANTS[variant].0);
                assert!(!inst.is_empty(), "{name}: nothing drawn");
                if kind != Kind::Progress {
                    assert!(inst.iter().any(|i| i.params[3] == KIND_GLYPH), "{name}: no words");
                }
                let (frame, _) = samples::frame(kind, &s);
                for i in inst.iter().filter(|i| !is_shadow(i) && i.params[3] != KIND_GLASS) {
                    assert!(i.rect[0] >= -1.0 && i.rect[0] + i.rect[2] <= w + 1.0 && i.rect[1] >= -1.0 && i.rect[1] + i.rect[3] <= h + 1.0, "{name}: {:?} is off the screen", i.rect);
                    // Every piece of the sample lies inside the layout's frame (the search field's
                    // button, drawn only while closed, is the one thing outside its open frame).
                    if kind != Kind::SearchField && kind != Kind::Progress {
                        let slack = 3.0;
                        assert!(i.rect[0] >= frame.x - slack && i.rect[0] + i.rect[2] <= frame.x + frame.w + slack && i.rect[1] >= frame.y - slack && i.rect[1] + i.rect[3] <= frame.y + frame.h + slack, "{name}: {:?} is outside the frame {frame:?}", i.rect);
                    }
                }
            }
        }
    }
}

/// The toast pill is one pill: the same height with and without its action, the same pill (place
/// and size) with Frosted glass off, and square in Classic.
#[test]
fn a_toast_with_and_without_an_action_is_the_same_glass_pill_and_classic_is_square() {
    let (gl, mut r) = require_gpu();
    let pill = |variant: usize, action: bool, gl: &Gl, r: &mut Renderer| -> (Rect, f32) {
        let s = samples::setup(variant, Size::Phone);
        let mut m = motion_for(&s);
        let t = samples::toast_spec(action);
        let pal = s.theme.palette();
        let em = pal.px(crate::palette::Role::Chip, s.screen.d);
        let tw = r.measure(t.text, em, 600.0, pal.weight(crate::palette::Role::Chip));
        let aw = r.measure("Undo", em, 200.0, pal.weight(crate::palette::Role::Chip));
        let (p, a) = samples::toast_parts_with(&s, action, tw, aw);
        let inst = shot(gl, r, &s, &mut m, |ui| {
            samples::draw_backdrop(ui, Kind::Toast);
            draw_toast(ui, &t, p, a, 1.0);
            blank(Kind::Toast)
        })
        .1;
        let g = inst.iter().filter(|i| i.rect[3] > p.h * 0.9 && i.rect[3] < p.h * 1.1 && (i.rect[2] - p.w).abs() < 1.0 && i.params[3] != KIND_GLYPH).last().expect("the pill");
        (Rect::new(g.rect[0], g.rect[1], g.rect[2], g.rect[3]), g.params[0])
    };
    let (plain, _) = pill(MODERN_DARK_V, false, &gl, &mut r);
    let (with, radius) = pill(MODERN_DARK_V, true, &gl, &mut r);
    assert_eq!(plain.h, with.h, "the same height");
    assert!(with.w > plain.w, "the action makes it wider");
    assert!(radius > with.h * 0.4, "round ends: {radius}");
    let (off, _) = pill(SOLID_V, true, &gl, &mut r);
    assert_eq!(off, with, "the same pill, same place and size, with Frosted glass off");
    let (_, classic_radius) = pill(CLASSIC_V, true, &gl, &mut r);
    assert_eq!(classic_radius, 0.0, "Classic's pill is square");
}

#[test]
fn toast_words_stay_inside_the_pill_and_the_action_in_its_button() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_LIGHT_V, Size::Phone);
    let long = samples::values::LONG;
    let t = Toast { text: long, action: Some("Undo") };
    let (p, a) = samples::toast_parts_with(&s, true, 300.0, 100.0);
    let mut m = motion_for(&s);
    let inst = shot(&gl, &mut r, &s, &mut m, |ui| {
        draw_toast(ui, &t, p, a, 1.0);
        blank(Kind::Toast)
    })
    .1;
    let a = a.unwrap();
    for g in inst.iter().filter(|i| i.params[3] == KIND_GLYPH) {
        let in_text = g.rect[0] >= p.x && g.rect[0] + g.rect[2] <= a.x + 1.0;
        let in_action = g.rect[0] >= a.x - 1.0 && g.rect[0] + g.rect[2] <= a.x + a.w + 1.0;
        assert!(in_text || in_action, "a letter outside both: {:?} (pill {p:?}, action {a:?})", g.rect);
    }
}

#[test]
fn the_top_bar_draws_its_back_title_and_buttons_inside_the_screen_and_the_title_room() {
    let (gl, mut r) = require_gpu();
    for variant in 0..VARIANTS.len() {
        let s = samples::setup(variant, Size::Phone);
        let text_w = {
            let mut m = motion_for(&s);
            let mut w = 0.0;
            shot(&gl, &mut r, &s, &mut m, |ui| {
                w = crate::controls::label_w(ui, samples::values::TOPBAR_OPENED_TEXT, crate::palette::Role::Button);
                blank(Kind::TopBar)
            });
            w
        };
        let parts = samples::top_bar_parts_with(&s, text_w);
        for (k, (spec, h)) in samples::top_bar_specs().iter().zip(parts.iter()).enumerate() {
            let long = TopBar { title: samples::values::LONG, ..*spec };
            let mut m = motion_for(&s);
            let inst = shot(&gl, &mut r, &s, &mut m, |ui| {
                draw_top_bar(ui, &long, h);
                blank(Kind::TopBar)
            })
            .1;
            let glyphs: Vec<_> = inst.iter().filter(|i| i.params[3] == KIND_GLYPH && i.rect[1] + i.rect[3] < h.cy + 30.0 && i.rect[0] < h.title_x + h.title_room).collect();
            assert!(!glyphs.is_empty());
            assert!(glyphs.iter().all(|g| g.rect[0] >= h.title_x - 1.0 && g.rect[0] + g.rect[2] <= h.title_x + h.title_room + 1.0), "{} header {k}: a letter of the long title is outside its room", VARIANTS[variant].0);
            assert_eq!(h.lead.is_some(), k == 1, "only the opened page has Back");
        }
    }
}

/// The bar's lens is painted in its place: the icons and words of the tabs lie over it, as Holo
/// Manga's header-marked controls do, and are not hidden by a lens painted after them.
#[test]
fn a_held_tab_mark_lies_under_the_icons_and_words() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK_V, Size::Phone);
    let mut m = motion_for(&s);
    let l = samples::tab_bar_parts(&s);
    let at = (l.bar.x + l.bar.w * 0.5, l.bar.y + l.bar.h * 0.5);
    m.place(Channel::TabX, 2.0);
    m.set_touch(Some(at));
    let mut batch = Batch::new();
    for _ in 0..12 {
        m.advance(1000.0 / 60.0);
        batch.clear();
        r.begin_frame();
        let mut ui = crate::ui::Ui { gl: &gl, r: &mut r, batch: &mut batch, theme: s.theme, screen: s.screen, motion: &mut m };
        samples::draw_backdrop(&mut ui, Kind::TabBar);
        draw_tab_bar(&mut ui, &TabBar { items: &samples::TAB_ITEMS, chosen: 2 }, &l);
    }
    let order = batch.in_draw_order().unwrap_or_else(|| batch.instances().to_vec());
    let lens = order.iter().rposition(|i| i.params[3] == KIND_GLASS).expect("the lens");
    let word = order.iter().rposition(|i| i.params[3] == KIND_GLYPH).expect("a word");
    assert!(lens < word, "the lens ({lens}) is painted before the last word ({word})");
}

#[test]
fn a_long_toast_wraps_inside_the_screen_and_its_pill_grows_upward() {
    let (gl, mut r) = require_gpu();
    for variant in [MODERN_DARK_V, CLASSIC_V] {
        for size in Size::ALL {
            let s = samples::setup(variant, size);
            let d = s.screen.d;
            let t = Toast { text: samples::values::LONG, action: Some("Undo") };
            let pal = s.theme.palette();
            let em = pal.px(crate::palette::Role::Chip, d);
            let tw = r.measure(t.text, em, 2000.0, pal.weight(crate::palette::Role::Chip));
            let aw = r.measure("Undo", em, 200.0, pal.weight(crate::palette::Role::Chip));
            let (pill, action) = toast_layout(&t, &s.screen, Some(samples::tab_bar_parts(&s).top()), tw, aw);
            let one = toast_layout(&Toast { text: "Hi", action: Some("Undo") }, &s.screen, Some(samples::tab_bar_parts(&s).top()), 40.0, aw).0;
            assert!(pill.x >= 16.0 * d - 0.5 && pill.x + pill.w <= s.screen.w - 16.0 * d + 0.5, "{variant} {size:?}: inside the sides: {pill:?}");
            assert!(pill.h > one.h && pill.y + pill.h == one.y + one.h, "{variant} {size:?}: taller, same foot");
            let mut m = motion_for(&s);
            let inst = shot(&gl, &mut r, &s, &mut m, |ui| {
                draw_toast(ui, &t, pill, action, 1.0);
                blank(Kind::Toast)
            })
            .1;
            let a = action.unwrap();
            for g in inst.iter().filter(|i| i.params[3] == KIND_GLYPH) {
                assert!(g.rect[0] >= pill.x && g.rect[0] + g.rect[2] <= pill.x + pill.w && g.rect[1] >= pill.y && g.rect[1] + g.rect[3] <= pill.y + pill.h, "{variant} {size:?}: a letter outside the pill: {:?} ({pill:?}, {a:?})", g.rect);
            }
        }
    }
}

// ---- the loading parts against the kit's measurements (no graphics card needed) ----

fn alpha(i: &Instance) -> f32 {
    i.color[3]
}

#[test]
fn the_kit_indicator_has_eight_spokes_at_sixty_percent_down_to_nine() {
    assert_eq!(SPOKES, 8);
    assert!((spoke_alpha(0) - 0.60).abs() < 1e-6, "the head");
    assert!((spoke_alpha(1) - 0.5255).abs() < 1e-3);
    assert!((spoke_alpha(7) - 0.09).abs() < 0.005, "the weakest, as the kit's {}", spoke_alpha(7));
    for age in 1..SPOKES {
        assert!(spoke_alpha(age) < spoke_alpha(age - 1), "each one behind is weaker");
    }
}

#[test]
fn the_head_steps_eight_times_a_second_and_comes_round_after_a_turn() {
    assert_eq!(head_step(0.0, 8.0), 0);
    assert_eq!(head_step(0.13, 8.0), 1);
    assert_eq!(head_step(0.99, 8.0), 7);
    assert_eq!(head_step(1.0, 8.0), 0);
    assert_eq!(head_step(1.0, 4.0), 4, "Classic's four steps a second");
}

#[test]
fn modern_draws_round_opaque_spokes_inside_its_size_in_the_kits_ink() {
    for (pal, want) in [(&MODERN_DARK, 0xEBEBF5u32), (&MODERN_LIGHT, 0x3C3C43)] {
        let mut b = Batch::new();
        let d = 70.0;
        draw_activity(&mut b, pal, 0.0, 100.0, 100.0, d);
        assert!(b.len() > SPOKES, "a spoke is a run of dots");
        assert_eq!(ink(pal), want);
        for i in b.instances() {
            assert!((alpha(i) - 1.0).abs() < 1e-4, "solid colour, so no bumps where dots overlap");
            let (x, y) = (i.rect[0] + i.rect[2] * 0.5, i.rect[1] + i.rect[3] * 0.5);
            let reach = ((x - 100.0).powi(2) + (y - 100.0).powi(2)).sqrt() + i.rect[2] * 0.5;
            assert!(reach <= d * 0.5 + 0.01, "inside the outer diameter");
            assert!(i.params[0] > 0.0, "round");
        }
    }
}

#[test]
fn the_head_spoke_is_the_brightest_and_it_moves_one_spoke_a_step() {
    let mut brightest = Vec::new();
    for step in 0..SPOKES {
        let mut b = Batch::new();
        draw_activity(&mut b, &MODERN_DARK, step as f32 / 8.0 + 0.01, 0.0, 0.0, 70.0);
        let best = b.instances().iter().max_by(|a, c| a.color[0].partial_cmp(&c.color[0]).unwrap()).unwrap();
        let (x, y) = (best.rect[0] + best.rect[2] * 0.5, best.rect[1] + best.rect[3] * 0.5);
        let ang = (y.atan2(x) + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
        brightest.push((ang / std::f32::consts::FRAC_PI_4).round() as usize % 8);
    }
    assert_eq!(brightest, vec![0, 1, 2, 3, 4, 5, 6, 7], "clockwise from the top, one spoke a step");
}

#[test]
fn classic_draws_eight_flat_square_blocks_and_nothing_round() {
    let mut b = Batch::new();
    draw_activity(&mut b, &CLASSIC_DESK, 0.3, 100.0, 100.0, 70.0);
    assert_eq!(b.len(), SPOKES);
    for i in b.instances() {
        assert_eq!(i.params[0], 0.0, "square corners");
        assert_eq!(i.rect[2], i.rect[3], "a square");
    }
}

#[test]
fn a_bar_with_nothing_done_is_its_track_alone_and_never_a_dot() {
    for pal in [&MODERN_DARK, &MODERN_LIGHT, &CLASSIC_DESK] {
        let mut b = Batch::new();
        draw_bar(&mut b, pal, Rect::new(10.0, 10.0, 200.0, 8.0), 0.0);
        assert_eq!(b.len(), 1, "the track only");
        let mut b = Batch::new();
        draw_bar(&mut b, pal, Rect::new(10.0, 10.0, 200.0, 8.0), 0.5);
        assert_eq!(b.len(), 2);
        assert!((b.instances()[1].rect[2] - 100.0).abs() < 0.01, "half of the width");
    }
}

#[test]
fn modern_bar_ends_are_fully_round_and_classics_square_and_a_tiny_fill_is_never_shorter_than_the_bar_is_high() {
    let mut b = Batch::new();
    draw_bar(&mut b, &MODERN_DARK, Rect::new(0.0, 0.0, 200.0, 8.0), 0.5);
    assert!(b.instances().iter().all(|i| (i.params[0] - 4.0).abs() < 0.01), "radius is half the height");
    let mut c = Batch::new();
    draw_bar(&mut c, &CLASSIC_DESK, Rect::new(0.0, 0.0, 200.0, 8.0), 0.5);
    assert!(c.instances().iter().all(|i| i.params[0] == 0.0));
    let mut t = Batch::new();
    draw_bar(&mut t, &MODERN_LIGHT, Rect::new(0.0, 0.0, 200.0, 8.0), 0.01);
    assert!(t.instances()[1].rect[2] >= 8.0);
}

// ---- the chosen tab's word stays readable over any page ----

fn lin(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn lum(c: [f32; 3]) -> f32 {
    0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
}

fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

#[test]
fn the_chosen_word_keeps_its_contrast_over_a_white_and_a_grey_page_in_both_themes() {
    use crate::glass::{draw_bar, draw_tab_mark, glass_ink};
    use crate::theme::{Fill, Look, Theme, ThemeMode};
    use holo_glass_draw::Rgba;
    let (gl, mut r) = require_gpu();
    const W: u32 = 480;
    const H: u32 = 240;
    const D: f32 = 2.0;
    for (name, dark) in [("dark", true), ("light", false)] {
        let theme = Theme { look: Look::Modern, mode: if dark { ThemeMode::Dark } else { ThemeMode::Light }, system_dark: dark, frosted: true, reduce_motion: false };
        let pal = theme.palette();
        for (pname, page) in [("white", 0xFFFFFFu32), ("grey", 0x808080), ("black", 0x101010)] {
            let mut m = Motion::new();
            m.frozen = true;
            m.set_theme(&theme);
            m.begin_frame(7700, 0.0);
            let bar = Rect::new(40.0, 80.0, 400.0, 64.0 * D);
            let mark = crate::glass_parts::bar_item(bar, 0, 5, D);
            let mut b = Batch::new();
            r.begin_frame();
            b.rect(Rect::new(0.0, 0.0, W as f32, H as f32), Rgba::hex(page), 0.0);
            draw_bar(&mut b, pal, D, bar, Fill::Frost, page);
            draw_tab_mark(&mut b, &mut m, pal, D, mark, mark, 1.0, false);
            r.draw(&gl, &b, (W as i32, H as i32));
            let img = gl.capture((W, H));
            let ink = glass_ink(pal, true).0;
            let ink = [ink[0], ink[1], ink[2]];
            let (mut lo, mut sum, mut n) = (f32::MAX, 0.0, 0.0);
            let cx = mark.x + mark.w * 0.5;
            for yy in (mark.y as u32 + 8..(mark.y + mark.h) as u32 - 8).step_by(3) {
                for xx in (mark.x as u32 + 10..(mark.x + mark.w) as u32 - 10).step_by(3) {
                    if (xx as f32 - cx).abs() < 22.0 {
                        continue;
                    }
                    let (rad, cy) = (mark.h * 0.5, mark.y + mark.h * 0.5);
                    let seg = (mark.w * 0.5 - rad).max(0.0);
                    let dx = ((xx as f32 - cx).abs() - seg).max(0.0);
                    if (dx * dx + (yy as f32 - cy).powi(2)).sqrt() > rad - 10.0 {
                        continue;
                    }
                    let i = ((yy * W + xx) * 4) as usize;
                    let px = [img[i] as f32 / 255.0, img[i + 1] as f32 / 255.0, img[i + 2] as f32 / 255.0];
                    let c = contrast(ink, px);
                    lo = lo.min(c);
                    sum += c;
                    n += 1.0;
                }
            }
            let mean = sum / n;
            assert!(lo >= 2.8 && mean >= 2.8, "{name} theme over a {pname} page: lowest {lo:.2}, mean {mean:.2} (want 2.8)");
        }
    }
}

#[allow(dead_code)]
fn _unused(_: Words) {}
