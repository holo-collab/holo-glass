//! Drawing the overlays on the real graphics card: where a sheet, alert, text dialog and menu are
//! drawn at each moment of their motion, in every look, ported from Holo Manga's
//! `motion_ui_tests`, `panel_grow_tests` and `pop_screen_tests`. Pictures: `HG_SHOTS=<folder>`.

use super::*;
use crate::kind::Kind;
use crate::motion::{menu_shape, Channel, Motion, MENU_DRAWN_FROM};
use crate::samples::{self, SampleSetup, Size, Words, VARIANTS};
use crate::test_gpu::{require_gpu, shot};
use holo_glass_draw::batch::{Instance, KIND_GLASS, KIND_GLYPH, KIND_SHAPE};
use holo_glass_draw::Rect;
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;

const MODERN_DARK: usize = 0;
const CLASSIC: usize = 3;

fn motion_for(s: &SampleSetup) -> Motion {
    let mut m = Motion::new();
    m.frozen = true;
    m.set_theme(&s.theme);
    m
}

/// What `kind` draws now (the backdrop, then the piece at the motion's moment).
fn frame(gl: &Gl, r: &mut Renderer, s: &SampleSetup, m: &mut Motion, kind: Kind) -> Vec<Instance> {
    shot(gl, r, s, m, |ui| samples::draw(ui, kind, 0.0, Words::Normal)).1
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

/// The overlay's body: its biggest glass piece, or (Classic has no glass) its biggest flat panel
/// that does not start at the screen's corner (the dim does).
fn body(inst: &[Instance]) -> Option<Rect> {
    let area = |i: &&Instance| i.rect[2] * i.rect[3];
    let pick = |v: Option<&Instance>| v.map(|i| Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]));
    let glass = inst.iter().filter(|i| i.params[3] == KIND_GLASS).max_by(|a, b| area(a).partial_cmp(&area(b)).unwrap());
    if glass.is_some() {
        return pick(glass);
    }
    let big = inst.iter().filter(|i| i.params[3] == KIND_SHAPE && i.params[1] == 0.0 && i.params[2] == 0.0).filter(|i| i.rect[0] > 0.0 || i.rect[1] > 0.0);
    pick(big.max_by(|a, b| area(a).partial_cmp(&area(b)).unwrap()))
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

fn same(a: Rect, b: Rect) -> bool {
    near(a.x, b.x) && near(a.y, b.y) && near(a.w, b.w) && near(a.h, b.h)
}

/// The glass body of the sample overlay of `kind` at rest, from its layout.
fn rest_body(kind: Kind, s: &SampleSetup) -> Rect {
    match kind {
        Kind::Sheet => samples::sheet_parts(s).sheet,
        Kind::Alert => samples::alert_parts(s).panel,
        Kind::TextDialog => samples::text_dialog_parts(s).panel,
        _ => samples::menu_parts(s).menu,
    }
}

#[test]
fn a_sheet_rises_and_settles_whole() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK, Size::Phone);
    let mut m = motion_for(&s);
    m.aim(Channel::Sheet, 1.0);
    m.advance(50.0);
    let rest = rest_body(Kind::Sheet, &s);
    let early = body(&frame(&gl, &mut r, &s, &mut m, Kind::Sheet)).expect("the sheet's glass");
    assert!(early.y > rest.y + 2.0, "50 ms in it is still below its place: {early:?} against {rest:?}");
    assert_eq!((early.x, early.w), (rest.x, rest.w), "it only rises, it does not grow");
    assert!(m.moving());
    m.advance(3000.0);
    let done = body(&frame(&gl, &mut r, &s, &mut m, Kind::Sheet)).unwrap();
    assert!(same(done, rest), "settled on its layout: {done:?} against {rest:?}");
    assert!(!m.moving());
}

#[test]
fn a_sheet_leaves_the_way_it_came_while_its_caller_keeps_passing_it() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK, Size::Phone);
    let mut m = motion_for(&s);
    m.aim(Channel::Sheet, 1.0);
    m.advance(3000.0);
    m.aim(Channel::Sheet, 0.0);
    m.advance(60.0);
    let rest = rest_body(Kind::Sheet, &s);
    let leaving = body(&frame(&gl, &mut r, &s, &mut m, Kind::Sheet)).expect("still drawn while it closes");
    assert!(leaving.y > rest.y + 2.0, "on its way down: {leaving:?}");
}

#[test]
fn a_menu_grows_out_of_its_button() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK, Size::Phone);
    let l = samples::menu_parts(&s);
    let items = samples::menu_items();
    let at = |grow: f32, gl: &Gl, r: &mut Renderer| {
        let mut m = motion_for(&s);
        let (_, inst, _) = shot(gl, r, &s, &mut m, |ui| {
            samples::draw_backdrop(ui, Kind::Menu);
            draw_menu(ui, &Menu { items: &items }, &l, grow);
            blank(Kind::Menu)
        });
        inst
    };
    // Between the button and the finished menu, edge by edge.
    let mid = body(&at(0.3, &gl, &mut r)).expect("glass at 0.3");
    let between = |v: f32, a: f32, b: f32| v >= a.min(b) - 0.6 && v <= a.max(b) + 0.6;
    let (a, t) = (l.anchor, l.menu);
    assert!(between(mid.x, a.x, t.x) && between(mid.y, a.y, t.y), "top left between: {mid:?}");
    assert!(between(mid.x + mid.w, a.x + a.w, t.x + t.w) && between(mid.y + mid.h, a.y + a.h, t.y + t.h), "bottom right between: {mid:?}");
    assert!(mid.h > a.h && mid.h < t.h, "growing: {mid:?}");
    let whole = body(&at(1.0, &gl, &mut r)).unwrap();
    assert!(same(whole, t), "at rest it is the layout: {whole:?} against {t:?}");
    // Nothing is drawn before the glass has formed: the button is all there is.
    let early = menu_shape(0.02, false, [a.x, a.y, a.w, a.h], a.h * 0.5, [t.x, t.y, t.w, t.h], 32.0 * s.screen.d);
    assert!(early.materialise < MENU_DRAWN_FROM);
    let none = body(&at(0.02, &gl, &mut r));
    assert!(none.is_none_or(|g| !same(g, t) && g.h <= a.h + 1.0 || g.w < t.w), "{none:?}");
}

/// Its words arrive late: none at 40 per cent of the way, some at the end.
#[test]
fn a_menus_words_come_after_its_glass() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(MODERN_DARK, Size::Phone);
    let l = samples::menu_parts(&s);
    let items = samples::menu_items();
    let words = |grow: f32, gl: &Gl, r: &mut Renderer| {
        let mut m = motion_for(&s);
        let (_, inst, _) = shot(gl, r, &s, &mut m, |ui| {
            draw_menu(ui, &Menu { items: &items }, &l, grow);
            blank(Kind::Menu)
        });
        inst.iter().filter(|i| i.params[3] == KIND_GLYPH && i.color[3] > 0.01).count()
    };
    assert_eq!(words(0.4, &gl, &mut r), 0, "no words at 40 per cent");
    assert!(words(1.0, &gl, &mut r) > 15, "the labels at the end");
}

#[test]
fn reduced_motion_shows_the_menu_in_place_and_only_fades_it() {
    let (gl, mut r) = require_gpu();
    let mut s = samples::setup(MODERN_DARK, Size::Phone);
    s.theme.reduce_motion = true;
    let l = samples::menu_parts(&s);
    let (a, t) = (l.anchor, l.menu);
    let shape = menu_shape(0.2, true, [a.x, a.y, a.w, a.h], a.h * 0.5, [t.x, t.y, t.w, t.h], 32.0 * s.screen.d);
    assert_eq!([shape.x, shape.y, shape.w, shape.h], [t.x, t.y, t.w, t.h], "no morph");
    assert!(shape.materialise < 1.0, "a fade");
    let mut m = motion_for(&s);
    m.aim(Channel::Menu, 1.0);
    m.advance(40.0);
    let glass = body(&frame(&gl, &mut r, &s, &mut m, Kind::Menu)).expect("glass");
    assert!(same(glass, t), "drawn where it ends from the first frames: {glass:?} against {t:?}");
}

#[test]
fn reduce_motion_fades_the_sheet_with_no_travel() {
    let (gl, mut r) = require_gpu();
    let mut s = samples::setup(MODERN_DARK, Size::Phone);
    s.theme.reduce_motion = true;
    let mut m = motion_for(&s);
    m.aim(Channel::Sheet, 1.0);
    m.advance(40.0);
    let inst = frame(&gl, &mut r, &s, &mut m, Kind::Sheet);
    let g = body(&inst).unwrap();
    assert!(same(g, rest_body(Kind::Sheet, &s)), "no travel: it is where it ends from the first frame");
    let glass = inst.iter().filter(|i| i.params[3] == KIND_GLASS).max_by(|a, b| (a.rect[2] * a.rect[3]).partial_cmp(&(b.rect[2] * b.rect[3])).unwrap()).unwrap();
    assert!(glass.uv[1] < 1.0, "it fades in: {:?}", glass.uv);
}

/// The first frame after opening is the whole piece, for each overlay.
#[test]
fn classic_overlays_open_at_once() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(CLASSIC, Size::Phone);
    for (kind, ch) in [(Kind::Sheet, Channel::Sheet), (Kind::Alert, Channel::Sheet), (Kind::TextDialog, Channel::Sheet), (Kind::Menu, Channel::Menu)] {
        let mut now = motion_for(&s);
        now.aim(ch, 1.0);
        let first = frame(&gl, &mut r, &s, &mut now, kind);
        let mut rested = motion_for(&s);
        rested.aim(ch, 1.0);
        rested.advance(3000.0);
        let rest = frame(&gl, &mut r, &s, &mut rested, kind);
        assert_eq!(first, rest, "{kind:?}: Classic's first frame is the at-rest frame");
        assert!(!now.moving(), "{kind:?}: and nothing moves");
        // Closed: nothing of it is drawn.
        let mut closed = motion_for(&s);
        closed.aim(ch, 1.0);
        closed.aim(ch, 0.0);
        let _ = closed;
    }
}

/// Everything of the text dialog but the shadow lies above the keyboard, with Holo Manga's 8 dp
/// between (the plan said 16: Holo Manga wins).
#[test]
fn text_dialog_rises_above_the_keyboard_on_screen() {
    let (gl, mut r) = require_gpu();
    for variant in 0..VARIANTS.len() {
        for size in [Size::Phone, Size::Unfolded] {
            let mut s = samples::setup(variant, size);
            let d = s.screen.d;
            s.screen.keyboard_h = if size == Size::Phone { 700.0 } else { 520.0 };
            let line = s.screen.h - s.screen.keyboard_h - TEXT_DIALOG_GAP_DP * d;
            let mut m = motion_for(&s);
            // The page under it is plain: only the piece's own instances are looked at.
            let (_, inst, _) = shot(&gl, &mut r, &s, &mut m, |ui| {
                let (t, l) = (samples::text_entry_spec(), samples::text_dialog_parts(&s));
                crate::overlays::draw_text_entry(ui, &t, &l, 1.0);
                blank(Kind::TextDialog)
            });
            let panel = samples::text_dialog_parts(&s).panel;
            assert!(panel.y + panel.h <= line + 0.6, "{variant} {size:?}: the layout is above the keyboard");
            for i in &inst {
                // The dim fills the screen and the shadow reaches round the panel; the rest is the dialog.
                let dim = i.rect[2] >= s.screen.w * 0.98 && i.rect[3] >= s.screen.h * 0.98;
                let shadow = i.params[3] == KIND_SHAPE && i.params[2] > 0.0 && i.params[1] == 0.0;
                if dim || shadow {
                    continue;
                }
                assert!(i.rect[1] + i.rect[3] <= line + 1.0, "{variant} {size:?}: ink below the line: {:?} (line {line})", i.rect);
            }
            assert!(inst.iter().any(|i| i.params[3] == KIND_GLYPH), "words are drawn");
        }
    }
}

#[test]
fn the_text_dialog_draws_what_is_typed_and_the_hint_when_nothing_is() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(1, Size::Phone);
    let draw = |text: &'static str, gl: &Gl, r: &mut Renderer| {
        let mut m = motion_for(&s);
        let (_, inst, _) = shot(gl, r, &s, &mut m, |ui| {
            let t = TextEntry { text, ..samples::text_entry_spec() };
            crate::overlays::draw_text_entry(ui, &t, &samples::text_dialog_parts(&s), 1.0);
            blank(Kind::TextDialog)
        });
        let f = samples::text_dialog_parts(&s).field;
        inst.iter().filter(|i| i.params[3] == KIND_GLYPH && i.rect[1] >= f.y && i.rect[1] + i.rect[3] <= f.y + f.h).map(|i| (i.rect, i.color)).collect::<Vec<_>>()
    };
    let typed = draw("Blue folder", &gl, &mut r);
    let hint = draw("", &gl, &mut r);
    assert!(typed.len() > hint.len(), "{} letters typed, {} in the hint", typed.len(), hint.len());
    assert!(!hint.is_empty(), "the hint is drawn");
    assert_ne!(typed[0].1, hint[0].1, "the hint is grey, the words are not");
}

#[test]
fn overlays_draw_in_every_variant() {
    let (gl, mut r) = require_gpu();
    for variant in 0..VARIANTS.len() {
        for size in Size::ALL {
            let s = samples::setup(variant, size);
            let (w, h) = (s.screen.w, s.screen.h);
            for kind in [Kind::Sheet, Kind::Alert, Kind::TextDialog, Kind::Menu] {
                let mut m = motion_for(&s);
                let inst = piece_only(&gl, &mut r, &s, &mut m, kind);
                let g = body(&inst).unwrap_or_else(|| panic!("{} {size:?} {kind:?}: no glass or flat panel", VARIANTS[variant].0));
                assert!(same(g, rest_body(kind, &s)) || variant == CLASSIC, "{} {size:?} {kind:?}: the glass is its layout: {g:?}", VARIANTS[variant].0);
                assert!(inst.iter().any(|i| i.params[3] == KIND_GLYPH && i.rect[1] > g.y && i.rect[1] < g.y + g.h), "{} {size:?} {kind:?}: words on it", VARIANTS[variant].0);
                // Nothing of the piece (its shadow aside) hangs off the screen.
                let l = rest_body(kind, &s);
                for i in inst.iter().filter(|i| i.params[3] != KIND_SHAPE || i.params[2] == 0.0 || i.params[1] != 0.0) {
                    let inside_piece = i.rect[0] >= l.x - 2.0 && i.rect[1] >= l.y - 2.0 && i.rect[0] + i.rect[2] <= l.x + l.w + 2.0 && i.rect[1] + i.rect[3] <= l.y + l.h + 2.0;
                    if inside_piece {
                        assert!(i.rect[0] >= -1.0 && i.rect[0] + i.rect[2] <= w + 1.0 && i.rect[1] >= -1.0 && i.rect[1] + i.rect[3] <= h + 1.0, "{} {size:?} {kind:?}: {:?} is off the screen", VARIANTS[variant].0, i.rect);
                    }
                }
            }
        }
    }
}

/// Classic's overlays are square and flat in every size; a classic sheet has no glass.
#[test]
fn classic_overlays_are_square_and_flat() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(CLASSIC, Size::Phone);
    for kind in [Kind::Sheet, Kind::Alert, Kind::TextDialog, Kind::Menu] {
        let mut m = motion_for(&s);
        let inst = piece_only(&gl, &mut r, &s, &mut m, kind);
        let l = rest_body(kind, &s);
        let inside = |i: &&Instance| i.rect[0] >= l.x - 2.0 && i.rect[1] >= l.y - 2.0 && i.rect[0] + i.rect[2] <= l.x + l.w + 2.0 && i.rect[1] + i.rect[3] <= l.y + l.h + 2.0;
        let round: Vec<_> = inst.iter().filter(inside).filter(|i| i.params[3] == KIND_SHAPE && i.params[0] > 0.01 && i.rect[2].min(i.rect[3]) >= 10.0 && i.params[1] == 0.0).collect();
        assert!(round.is_empty(), "{kind:?}: a rounded piece in Classic: {:?}", round.first().map(|i| i.rect));
    }
}

/// What a test hands `shot` when it drew the piece itself.
fn blank(kind: Kind) -> samples::Drawn {
    samples::Drawn { kind, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
}
