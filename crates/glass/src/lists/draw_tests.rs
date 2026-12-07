//! Drawing grouped rows and the shared list on the real graphics card: the gaps in a card's
//! corners (ported from Holo Manga's `corner_gap_tests`), a value's place, the current row's
//! bar, rows cut by the list's edge. Pictures: `HG_SHOTS=<folder>` saves them.

use super::*;
use crate::glass_parts as gp;
use crate::glass::on_fill;
use crate::icons::{Icon, LineIcon};
use crate::kind::Kind;
use crate::motion::Motion;
use crate::samples::{self, Drawn, SampleSetup, Size, Words, VARIANTS};
use crate::test_gpu::{require_gpu, save_png, shot};
use holo_glass_draw::batch::{Instance, KIND_GLASS, KIND_GLYPH};
use holo_glass_draw::{Rect, Rgba};

fn blank(s: &SampleSetup) -> Drawn {
    Drawn { kind: Kind::Rows, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }.with(s)
}

impl Drawn {
    fn with(self, _s: &SampleSetup) -> Drawn {
        self
    }
}

fn motion_for(s: &SampleSetup) -> Motion {
    let mut m = Motion::new();
    m.frozen = true;
    m.set_theme(&s.theme);
    m
}

fn glyphs(inst: &[Instance]) -> Vec<&Instance> {
    inst.iter().filter(|i| i.params[3] == KIND_GLYPH && i.color[3] > 0.05).collect()
}

// ---- Corner gaps (ported from Holo Manga's corner_gap_tests.rs) ----

const R_DP: f32 = 26.0;

#[derive(Clone, Copy, Debug)]
enum Corner {
    TL,
    TR,
    BL,
    BR,
}

#[derive(Clone, Copy, Debug)]
struct Gaps {
    h: f32,
    v: f32,
    diag: f32,
}

fn sdf(card: Rect, rad: f32, x: f32, y: f32) -> f32 {
    let (cx, cy) = (card.x + card.w * 0.5, card.y + card.h * 0.5);
    let (qx, qy) = ((x - cx).abs() - (card.w * 0.5 - rad), (y - cy).abs() - (card.h * 0.5 - rad));
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad
}

fn px_at(img: &[u8], w: u32, x: f32, y: f32) -> [u8; 3] {
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    [img[i], img[i + 1], img[i + 2]]
}

fn corner_gaps(img: &[u8], w: u32, card: Rect, d: f32, fill: [u8; 3], corner: Corner) -> Gaps {
    let ink = |x: f32, y: f32| {
        let p = px_at(img, w, x, y);
        (0..3).map(|i| (p[i] as i32 - fill[i] as i32).abs()).sum::<i32>() > 36
    };
    let rad = R_DP * d;
    let win = 64.0 * d;
    let (sx, sy) = match corner {
        Corner::TL => (1.0, 1.0),
        Corner::TR => (-1.0, 1.0),
        Corner::BL => (1.0, -1.0),
        Corner::BR => (-1.0, -1.0),
    };
    let (ox, oy) = (if sx > 0.0 { card.x } else { card.x + card.w }, if sy > 0.0 { card.y } else { card.y + card.h });
    let (mut min_h, mut min_v) = (f32::MAX, f32::MAX);
    let mut dy = 1.0;
    while dy < win {
        let mut dx = 1.0;
        while dx < win {
            let (x, y) = (ox + sx * dx, oy + sy * dy);
            if sdf(card, rad, x, y) < -2.0 && ink(x, y) {
                min_h = min_h.min(dx);
                min_v = min_v.min(dy);
            }
            dx += 1.0;
        }
        dy += 1.0;
    }
    let k = std::f32::consts::FRAC_1_SQRT_2;
    let (px0, py0) = (ox + sx * (rad - rad * k), oy + sy * (rad - rad * k));
    let mut diag = f32::MAX;
    let mut s = 2.0;
    while s < rad * 2.0 {
        let (x, y) = (px0 + sx * k * s, py0 + sy * k * s);
        if sdf(card, rad, x, y) < -2.0 && ink(x, y) {
            diag = s;
            break;
        }
        s += 0.5;
    }
    Gaps { h: min_h / d, v: min_v / d, diag: diag / d }
}

fn card_fill(s: &SampleSetup) -> [u8; 3] {
    let c = s.theme.palette().card;
    [(c >> 16) as u8, (c >> 8) as u8, c as u8]
}

/// A card on the plain page, drawn at the phone size; returns the picture and the drawn card
/// rectangle (which stops a dp short of the rows' end, as Holo Manga's does).
fn plain_card(gl: &holo_glass_platform::Gl, r: &mut holo_glass_platform::render::Renderer, s: &SampleSetup, card: &Card) -> (Vec<u8>, Rect) {
    let mut m = motion_for(s);
    let d = s.screen.d;
    let mut rect = Rect::default();
    let (img, _, _) = shot(gl, r, s, &mut m, |ui| {
        let pal = ui.pal();
        ui.batch.rect(Rect::new(0.0, 0.0, s.screen.w, s.screen.h), Rgba::hex(pal.bg), 0.0);
        let theme = ui.theme;
        let lines = measure_desc_lines(ui.r, card, s.screen.w, &theme, d);
        let ends = end_button_widths(ui.r, card, &theme, d);
        let l = card_layout(card, 0.0, 120.0, s.screen.w, &lines, &ends, d);
        rect = Rect::new(l.card.x, l.card.y, l.card.w, l.card.h - d);
        draw_card(ui, card, &l);
        blank(s)
    });
    (img, rect)
}

#[test]
fn rows_keep_one_gap_in_the_cards_corners() {
    let (gl, mut r) = require_gpu();
    for variant in [0, 1] {
        let s = samples::setup(variant, Size::Phone);
        let d = s.screen.d;
        let w = s.screen.w as u32;
        let tag = VARIANTS[variant].0;
        // Holo Manga's More card: two rows with an icon and a switch each.
        let rows = [
            Row { title: "First switch", desc: "", lead: Lead::Icon(Icon::Line(LineIcon::Gear)), end: End::Switch(true) },
            Row { title: "Second switch", desc: "", lead: Lead::Icon(Icon::Line(LineIcon::Palette)), end: End::Switch(false) },
        ];
        let card = Card { label: None, rows: &rows, note: None };
        let (img, rect) = plain_card(&gl, &mut r, &s, &card);
        let fill = card_fill(&s);
        for (c, name) in [(Corner::TL, "icon TL"), (Corner::BL, "icon BL")] {
            let g = corner_gaps(&img, w, rect, d, fill, c);
            eprintln!("rows {name} {tag}: h {:.1} v {:.1} diag {:.1}", g.h, g.v, g.diag);
            // The 24 dp icon box is 16 dp from the left and from the top; its drawing is smaller,
            // so the ink is never nearer than that.
            assert!(g.h >= 15.0 && g.v >= 15.0, "{name} {tag}: {g:?}");
        }
        for (c, name) in [(Corner::TR, "switch TR"), (Corner::BR, "switch BR")] {
            let g = corner_gaps(&img, w, rect, d, fill, c);
            eprintln!("rows {name} {tag}: h {:.1} v {:.1} diag {:.1}", g.h, g.v, g.diag);
            // 56 high: the 28 dp switch is 14 from the top and bottom, 16 from the right edge
            // and 16 from the curve.
            // (Holo Manga checks this on the dark page: the light page's knob shadow is ink too.)
            if variant == 0 {
                assert!((g.h - 16.0).abs() <= 1.0 && (g.diag - 16.0).abs() <= 1.0 && (g.v - 14.0).abs() <= 1.0, "{name} {tag}: {g:?}");
            } else {
                assert!((g.h - 16.0).abs() <= 1.0 && g.v >= 10.0, "{name} {tag}: {g:?}");
            }
        }
        // The Rows sample's own first and last rows: the icon at the top left, the tick at the
        // bottom right (its 44 dp end box is centred 26 dp from the edge, the 24 dp tick 14 from it).
        let rows = samples::rows_spec();
        let card = Card { label: None, rows: &rows, note: None };
        let (img, rect) = plain_card(&gl, &mut r, &s, &card);
        let tl = corner_gaps(&img, w, rect, d, fill, Corner::TL);
        let br = corner_gaps(&img, w, rect, d, fill, Corner::BR);
        eprintln!("rows sample TL {tag}: {tl:?}; BR {br:?}");
        assert!(tl.h >= 15.0 && tl.v >= 15.0, "{tag}: sample icon {tl:?}");
        assert!((br.h - 14.0).abs() <= 1.0 && br.v >= 15.0 && br.diag >= 14.0, "{tag}: sample tick {br:?}");
    }
}

#[test]
fn a_value_row_puts_its_words_left_of_the_chevron() {
    let (gl, mut r) = require_gpu();
    for variant in [0, 1, 3] {
        let s = samples::setup(variant, Size::Phone);
        let d = s.screen.d;
        let rows = [Row { title: "Size", desc: "", lead: Lead::None, end: End::Value("Medium") }];
        let card = Card { label: None, rows: &rows, note: None };
        let mut m = motion_for(&s);
        let mut row = Rect::default();
        let mut end = Rect::default();
        let (_, inst, _) = shot(&gl, &mut r, &s, &mut m, |ui| {
            let l = card_layout(&card, 0.0, 120.0, s.screen.w, &[0], &[], d);
            row = l.rows[0].0;
            end = l.rows[0].1.end.unwrap();
            draw_card(ui, &card, &l);
            blank(&s)
        });
        let g: Vec<&Instance> = glyphs(&inst).into_iter().filter(|g| g.rect[1] >= row.y && g.rect[1] + g.rect[3] <= row.y + row.h).collect();
        assert!(g.len() >= 8, "the title and the value are drawn: {}", g.len());
        let chev_left = end.x + end.w - 12.0 * d - 6.5 * d;
        let right = g.iter().map(|i| i.rect[0] + i.rect[2]).fold(0.0, f32::max);
        let gap = (chev_left - right) / d;
        assert!((5.0..=11.0).contains(&gap), "{}: the words end {gap} dp before the chevron", VARIANTS[variant].0);
        // The title stays left of the value.
        let value_left = g.iter().map(|i| i.rect[0]).filter(|&x| x > row.x + row.w * 0.5).fold(f32::MAX, f32::min);
        assert!(value_left > row.x + 16.0 * d + 60.0, "the value begins well right of the title");
    }
}

#[test]
fn a_row_button_and_a_note_and_a_label_are_drawn_inside_the_card_column() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(0, Size::Phone);
    let d = s.screen.d;
    let rows = [Row { title: "Backup", desc: "Keeps a copy on this device.", lead: Lead::None, end: End::Button("Run") }];
    let card = Card { label: Some("Data"), rows: &rows, note: Some("A short note under the card.") };
    let mut m = motion_for(&s);
    let (_, inst, _) = shot(&gl, &mut r, &s, &mut m, |ui| {
        let theme = ui.theme;
        let lines = measure_desc_lines(ui.r, &card, s.screen.w, &theme, d);
        assert_eq!(lines, vec![1]);
        let ends = end_button_widths(ui.r, &card, &theme, d);
        assert!(ends[0] > 0.0);
        let l = card_layout(&card, 0.0, 120.0, s.screen.w, &lines, &ends, d);
        draw_card(ui, &card, &l);
        blank(&s)
    });
    assert!(inst.iter().any(|i| i.params[3] == KIND_GLASS), "the button is glass");
    for g in glyphs(&inst) {
        assert!(g.rect[0] >= 0.0 && g.rect[0] + g.rect[2] <= s.screen.w, "letters stay on the screen");
    }
}

// ---- The shared list ----

fn on_fill_premul(s: &SampleSetup) -> [f32; 4] {
    on_fill(s.theme.palette()).premul_arr()
}

trait PremulArr {
    fn premul_arr(&self) -> [f32; 4];
}

impl PremulArr for Rgba {
    fn premul_arr(&self) -> [f32; 4] {
        let p = self.premul();
        [p[0], p[1], p[2], p[3]]
    }
}

/// The scroll (as a share of the way) that puts `at` pixels of rows above the list's top.
fn scroll_frac(s: &SampleSetup, at_rows: f32) -> f32 {
    let l = samples::list_parts(s);
    (at_rows * l.row_h / l.max_scroll).clamp(0.0, 1.0)
}

#[test]
fn the_current_list_row_is_highlighted_inset_alike_on_four_sides() {
    let (gl, mut r) = require_gpu();
    for variant in 0..VARIANTS.len() {
        let s = samples::setup(variant, Size::Phone);
        let (d, l) = (s.screen.d, samples::list_parts(&s));
        let mut m = motion_for(&s);
        // Scroll so the current row sits in the middle of the list.
        let frac = scroll_frac(&s, samples::values::LIST_CURRENT as f32 - 3.0);
        let scroll = frac * l.max_scroll;
        let (_, inst, drawn) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, Kind::List, frac, Words::Normal));
        let row = Rect::new(l.frame.list.x, l.frame.list.y + samples::values::LIST_CURRENT as f32 * l.row_h - scroll, l.frame.list.w, l.row_h);
        let want = on_fill_premul(&s);
        let bar = inst
            .iter()
            .find(|i| i.params[3] != KIND_GLASS && i.extra[3] == 1.0 && (0..4).all(|k| (i.color[k] - want[k]).abs() < 0.01))
            .unwrap_or_else(|| panic!("{}: the current row's bar", VARIANTS[variant].0));
        let (left, top) = (bar.rect[0] - row.x, bar.rect[1] - row.y);
        let (right, bottom) = (row.x + row.w - (bar.rect[0] + bar.rect[2]), row.y + row.h - (bar.rect[1] + bar.rect[3]));
        let want_in = gp::LIST_HL_INSET_DP * d;
        for (name, v) in [("left", left), ("top", top), ("right", right), ("bottom", bottom)] {
            assert!((v - want_in).abs() <= 0.75 * d, "{}: the bar is {} dp in from the {name}", VARIANTS[variant].0, v / d);
        }
        let hl = drawn.highlight_row.expect("the sample says where the bar is");
        assert!((hl.x - bar.rect[0]).abs() < 0.5 && (hl.y - bar.rect[1]).abs() < 0.5, "the sample's note of it is right");
    }
}

#[test]
fn list_rows_cut_by_the_edge_are_drawn_cut_not_dropped() {
    let (gl, mut r) = require_gpu();
    for variant in [0, 3] {
        let s = samples::setup(variant, Size::Phone);
        let l = samples::list_parts(&s);
        let list = l.frame.list;
        let mut m = motion_for(&s);
        // Half a row up: the first row shows its lower half, the last in view its upper part.
        let frac = scroll_frac(&s, 2.5);
        let (_, inst, _) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, Kind::List, frac, Words::Normal));
        let g = glyphs(&inst);
        let (top, foot) = (list.y, list.y + list.h);
        assert!(g.iter().all(|i| !(i.rect[1] < top - 0.5 && i.rect[1] + i.rect[3] > top + 0.5)), "no letter runs over the top edge");
        assert!(g.iter().all(|i| !(i.rect[1] < foot - 0.5 && i.rect[1] + i.rect[3] > foot + 0.5)), "no letter runs over the foot");
        // The half row at the top: its name is centred 0.5 row above the top edge's row... its
        // lower half holds letters under the edge.
        assert!(g.iter().any(|i| i.rect[1] >= top - 0.5 && i.rect[1] < top + l.row_h * 0.5), "the cut row's letters are there");
        // The foot cuts through the middle of a row: its name is cut there, not dropped.
        let scroll = 2.0 * l.row_h + (0.5 * l.row_h - list.h % l.row_h).rem_euclid(l.row_h);
        let (_, inst, _) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, Kind::List, scroll / l.max_scroll, Words::Normal));
        let g = glyphs(&inst);
        assert!(g.iter().all(|i| !(i.rect[1] < foot - 0.5 && i.rect[1] + i.rect[3] > foot + 0.5)), "no letter runs over the foot");
        assert!(g.iter().any(|i| (i.rect[1] + i.rect[3] - foot).abs() < 0.5 && i.rect[3] > 2.0), "a letter cut at the foot is there");
    }
}

#[test]
fn a_heading_row_has_no_divider_and_its_words_start_on_the_rows_left_edge() {
    let (gl, mut r) = require_gpu();
    let s = samples::setup(0, Size::Phone);
    let l = samples::list_parts(&s);
    let mut m = motion_for(&s);
    let (_, inst, drawn) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, Kind::List, 0.0, Words::Normal));
    let list = l.frame.list;
    let x = drawn.rows_x.unwrap();
    // Row 1 is a heading ("Earlier"): no one-pixel divider crosses its top or its foot.
    let heading = Rect::new(list.x, list.y + l.row_h, list.w, l.row_h);
    let dividers = |y: f32| inst.iter().filter(|i| i.params[3] != KIND_GLASS && i.rect[3] <= 2.0 * s.screen.d && i.rect[2] > 100.0 && (i.rect[1] - y).abs() < 1.0 && i.color[3] > 0.0).count();
    assert_eq!(dividers(heading.y), 0, "none above a heading");
    assert_eq!(dividers(heading.y + heading.h), 0, "none under it");
    assert!(dividers(list.y + 3.0 * l.row_h) >= 1, "an ordinary row has one");
    let first = glyphs(&inst).into_iter().filter(|g| g.rect[1] >= heading.y && g.rect[1] + g.rect[3] <= heading.y + heading.h).map(|g| g.rect[0]).fold(f32::MAX, f32::min);
    assert!((first - x).abs() < 3.0 * s.screen.d, "the heading's first letter at {first}, the rows' edge {x}");
}

#[test]
fn lists_draw_in_every_variant() {
    let (gl, mut r) = require_gpu();
    for kind in [Kind::Rows, Kind::List] {
        for variant in 0..VARIANTS.len() {
            for size in Size::ALL {
                let s = samples::setup(variant, size);
                let mut m = motion_for(&s);
                let (img, inst, drawn) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
                let name = format!("{kind:?} {} {size:?}", VARIANTS[variant].0);
                let inside = |i: &&Instance| i.rect[0] >= drawn.frame.x - 1.0 && i.rect[0] + i.rect[2] <= drawn.frame.x + drawn.frame.w + 1.0 && i.rect[1] >= drawn.frame.y - 1.0 && i.rect[1] + i.rect[3] <= drawn.frame.y + drawn.frame.h + 1.0;
                let g = glyphs(&inst);
                assert!(g.len() >= 20, "{name}: the words: {}", g.len());
                // Letters inside the piece's frame only (a card's label and note are on its
                // text line, in the frame's column).
                if kind == Kind::List {
                    assert!(g.iter().all(|i| inside(&i)), "{name}: a letter outside the panel");
                }
                if size == Size::Phone {
                    save_png(&format!("{}-{}", kind.name(), VARIANTS[variant].0), s.screen.w as u32, s.screen.h as u32, &img);
                }
            }
        }
    }
}

// ---- Pictures of the lists in every look and state ----

mod pictures {
    use super::*;

    fn save_crop(name: &str, img: &[u8], s: &SampleSetup, area: Rect) {
        let Ok(dir) = std::env::var("HG_SHOTS") else { return };
        std::fs::create_dir_all(&dir).expect("HG_SHOTS folder");
        let m = 10.0 * s.screen.d;
        let (w, h) = (s.screen.w as u32, s.screen.h as u32);
        let (x0, y0) = ((area.x - m).max(0.0) as u32, (area.y - m).max(0.0) as u32);
        let (x1, y1) = (((area.x + area.w + m) as u32).min(w), ((area.y + area.h + m) as u32).min(h));
        let full = image::RgbaImage::from_raw(w, h, img.to_vec()).expect("picture size");
        image::imageops::crop_imm(&full, x0, y0, x1 - x0, y1 - y0).to_image().save(format!("{dir}/{name}.png")).expect("save png");
    }

    #[test]
    fn list_pictures_in_every_look_and_state() {
        if std::env::var("HG_SHOTS").is_err() {
            return;
        }
        let (gl, mut r) = require_gpu();
        for (look, variant) in [("modern-light", 1), ("modern-dark", 0), ("classic", 3)] {
            let s = samples::setup(variant, Size::Phone);
            let d = s.screen.d;
            // The rows sample: label, card, note.
            let l = samples::rows_parts(&s);
            let area = Rect::new(0.0, l.label.unwrap().y - 4.0 * d, s.screen.w, l.bottom() - l.label.unwrap().y + 8.0 * d);
            let mut m = motion_for(&s);
            let (img, _, _) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, Kind::Rows, 0.0, Words::Normal));
            save_crop(&format!("rows-{look}-resting"), &img, &s, area);
            // A card of every other end part: a chevron, a value, a button, a tick off.
            let rows = [
                Row { title: "Account", desc: "", lead: Lead::Icon(Icon::Line(LineIcon::Gear)), end: End::Chevron },
                Row { title: "Language", desc: "", lead: Lead::None, end: End::Value("English") },
                Row { title: "Backup", desc: "Keeps a copy on this device.", lead: Lead::None, end: End::Button("Run") },
                Row { title: "Compact view", desc: "", lead: Lead::None, end: End::Tick(false) },
            ];
            let card = Card { label: Some("Other ends"), rows: &rows, note: None };
            let mut m = motion_for(&s);
            let mut area = Rect::default();
            let (img, _, _) = shot(&gl, &mut r, &s, &mut m, |ui| {
                samples::page::sample_page(ui.batch, s.screen.w, s.screen.h, d);
                let theme = ui.theme;
                let lines = measure_desc_lines(ui.r, &card, s.screen.w, &theme, d);
                let ends = end_button_widths(ui.r, &card, &theme, d);
                let l = card_layout(&card, 0.0, 200.0, s.screen.w, &lines, &ends, d);
                area = Rect::new(0.0, l.label.unwrap().y - 4.0 * d, s.screen.w, l.bottom() - l.label.unwrap().y + 8.0 * d);
                draw_card(ui, &card, &l);
                blank(&s)
            });
            save_crop(&format!("rows-{look}-other-ends"), &img, &s, area);
            // The list: at the top, scrolled to the current row, and cut half a row.
            let lp = samples::list_parts(&s);
            for (name, frac) in [("top", 0.0), ("current", scroll_frac(&s, samples::values::LIST_CURRENT as f32 - 3.0)), ("cut-half", scroll_frac(&s, 2.5))] {
                let mut m = motion_for(&s);
                let (img, _, _) = shot(&gl, &mut r, &s, &mut m, |ui| samples::draw(ui, Kind::List, frac, Words::Normal));
                save_crop(&format!("list-{look}-{name}"), &img, &s, lp.frame.panel);
            }
            // A list hung under a button.
            let anchor = samples::menu_anchor(&s);
            let words = samples::ListWords::new();
            let line = |i: usize| words.line(i);
            let list = List { title: "Items", count: "40 items", rows: 12, line: &line, scroll: 0.0 };
            let place = ListPlace::Hung { anchor };
            let hl = list_layout(&list, place, &s.screen);
            let mut m = motion_for(&s);
            let (img, _, _) = shot(&gl, &mut r, &s, &mut m, |ui| {
                samples::page::sample_page(ui.batch, s.screen.w, s.screen.h, d);
                draw_list(ui, &list, &hl, place, 1.0);
                blank(&s)
            });
            save_crop(&format!("list-{look}-hung"), &img, &s, hl.frame.panel);
        }
    }
}
