//! The drawing base on the real graphics card: the harness, the Ui context, the glass and text
//! helpers over the busy sample picture, and a board of pictures to look at
//! (`HG_SHOTS=<folder>` saves them).

use crate::glass::{draw_capsule, glass_surface};
use crate::icons::{draw_icon, Icon, LineIcon, TabShape};
use crate::motion::Motion;
use crate::samples::{self, Drawn, Size, Words, VARIANTS};
use crate::test_gpu::{require_gpu, save_png, shot};
use crate::text::{draw_row_text, draw_section_label, wrap_note, wrap_two};
use holo_glass_draw::{Rect, Rgba};
use holo_glass_platform::fonts::Weight;

fn px(img: &[u8], w: u32, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * w + x) * 4) as usize;
    [img[i], img[i + 1], img[i + 2]]
}

#[test]
fn the_ui_hands_out_the_look_and_the_density() {
    let (gl, mut r) = require_gpu();
    for variant in 0..VARIANTS.len() {
        let s = samples::setup(variant, Size::Phone);
        let mut motion = Motion::new();
        let (_, _, drawn) = shot(&gl, &mut r, &s, &mut motion, |ui| {
            assert_eq!(ui.d(), 2.0);
            assert_eq!(format!("{:?}", ui.pal()), format!("{:?}", s.theme.palette()));
            Drawn { kind: crate::kind::Kind::Button, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
        });
        assert_eq!(drawn.kind, crate::kind::Kind::Button);
    }
}

#[test]
fn every_kind_draws_a_panel_over_the_sample_picture_in_every_variant() {
    let (gl, mut r) = require_gpu();
    for variant in 0..VARIANTS.len() {
        for size in Size::ALL {
            let s = samples::setup(variant, size);
            for kind in crate::kind::Kind::ALL {
                let mut motion = Motion::new();
                let (img, instances, drawn) = shot(&gl, &mut r, &s, &mut motion, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
                let (frame, radius) = samples::frame(kind, &s);
                assert_eq!((drawn.kind, drawn.frame, drawn.radius), (kind, frame, radius));
                // The busy picture alone is dozens of pieces; the plain page (what Holo Manga
                // draws the switch, chips, segmented picker and rows on) is one.
                let busy = samples::backdrop(kind) == samples::Backdrop::Picture;
                assert!(instances.len() > if busy { 40 } else { 2 }, "{kind:?}: only {} instances", instances.len());
                let (w, h) = (s.screen.w as u32, s.screen.h as u32);
                assert_eq!(img.len() as u32, w * h * 4);
                // The picture is not one flat colour.
                let a = px(&img, w, 3, 3);
                // Looked for where the piece is: a thin one (the progress bar, the spinner) on a plain
                // page is smaller than a coarse grid over the whole screen would catch.
                let f = drawn.frame;
                let (x0, x1, y0, y1) = (f.x.max(0.0) as u32, ((f.x + f.w) as u32).min(w - 1), f.y.max(0.0) as u32, ((f.y + f.h) as u32).min(h - 1));
                assert!((y0..=y1).step_by(2).any(|y| (x0..=x1).step_by(2).any(|x| px(&img, w, x, y) != a)), "{kind:?} drew a blank picture");
            }
        }
    }
}

#[test]
fn glass_over_the_busy_picture_hides_its_stripes_in_modern_and_stays_flat_in_classic() {
    let (gl, mut r) = require_gpu();
    for (variant, (name, look, _, frosted)) in VARIANTS.iter().enumerate() {
        let s = samples::setup(variant, Size::Phone);
        let mut motion = Motion::new();
        let panel = Rect::new(60.0, 500.0, 660.0, 520.0);
        let (img, _, _) = shot(&gl, &mut r, &s, &mut motion, |ui| {
            samples::page::sample_page(ui.batch, s.screen.w, s.screen.h, s.screen.d);
            let (pal, d) = (ui.pal(), ui.d());
            glass_surface(ui.batch, pal, d, panel, 52.0, ui.theme.control_fill(), pal.bg, true);
            Drawn { kind: crate::kind::Kind::Sheet, frame: panel, radius: 52.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
        });
        // Down a column in the middle of the panel: the page's 12 px stripes are dimmed by 0.18
        // black every 12 px; behind frosted glass that variation melts, behind flat colour it is gone.
        let x = 390;
        let lum: Vec<f32> = (540..980).map(|y| px(&img, s.screen.w as u32, x, y)).map(|p| p[0] as f32 * 0.3 + p[1] as f32 * 0.59 + p[2] as f32 * 0.11).collect();
        let wiggle: f32 = lum.windows(2).map(|p| (p[1] - p[0]).abs()).sum::<f32>() / lum.len() as f32;
        assert!(wiggle < 6.0, "{name} ({look:?}, frosted {frosted}): the stripes show through ({wiggle})");
    }
}

#[test]
fn the_row_text_helpers_wrap_with_the_real_font_and_draw_inside_their_room() {
    let (gl, mut r) = require_gpu();
    // Capital W is much wider than the average letter.
    let text = "WWWWWWWW MMMMMMMM WWWW";
    let w = 195.0 * 2.0 * 0.6;
    let (lines, split) = wrap_two(&mut r, text, 26.0, w, Weight::Regular);
    assert_eq!(lines, 2, "the real font needs two lines");
    assert!(split > 0 && split < text.len());
    assert!(r.measure(text[..split].trim_end(), 26.0, w * 4.0, Weight::Regular) <= w);
    let note = wrap_note(&mut r, "one two three four five six seven eight nine ten", 26.0, 200.0, Weight::Regular, 3);
    assert_eq!(note.len(), 3);
    assert_eq!(note[0].0, 0);
    // A row's name and grey line, and a group's label, land inside their room.
    let s = samples::setup(1, Size::Phone);
    let mut motion = Motion::new();
    let (_, instances, _) = shot(&gl, &mut r, &s, &mut motion, |ui| {
        let (pal, d) = (ui.pal(), ui.d());
        draw_section_label(ui.gl, ui.r, ui.batch, pal, d, "General", 40.0, 100.0, 300.0);
        draw_row_text(ui.gl, ui.r, ui.batch, pal, d, 40.0, 200.0, 300.0, "Appearance", "A grey line that is far too long for the room it is given in", 1, 0);
        Drawn { kind: crate::kind::Kind::Rows, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
    });
    let glyphs: Vec<_> = instances.iter().filter(|i| i.params[3] == holo_glass_draw::batch::KIND_GLYPH).collect();
    assert!(glyphs.len() > 20, "{} glyphs", glyphs.len());
    assert!(glyphs.iter().all(|i| i.rect[0] >= 39.0 && i.rect[0] + i.rect[2] <= 40.0 + 300.0 + 2.0), "a glyph is outside its room");
}

/// A made-up board: glass over the busy picture in a look, with capsules, icons and words on it.
fn board_cell(gl: &holo_glass_platform::Gl, r: &mut holo_glass_platform::render::Renderer, variant: usize) -> (Vec<u8>, u32, u32) {
    let s = samples::setup(variant, Size::Phone);
    let mut motion = Motion::new();
    let (img, _, _) = shot(gl, r, &s, &mut motion, |ui| {
        let (w, h, d) = (ui.screen.w, ui.screen.h, ui.d());
        samples::page::sample_page(ui.batch, w, h, d);
        let (pal, fill) = (ui.pal(), ui.theme.control_fill());
        let panel = Rect::new(40.0 * d / 2.0, 380.0, w - 40.0 * d, 760.0);
        glass_surface(ui.batch, pal, d, panel, 26.0 * d, fill, pal.bg, true);
        // A tab-bar like capsule at the foot with the five tab shapes.
        let bar = Rect::new(16.0 * d, h - 100.0 * d, w - 32.0 * d, 64.0 * d);
        draw_capsule(ui.batch, pal, d, bar, ui.theme.bar_fill(), pal.bg);
        let round = ui.theme.modern();
        let tabs = [TabShape::Books, TabShape::Bell, TabShape::Clock, TabShape::Compass, TabShape::Dots];
        for (i, t) in tabs.iter().enumerate() {
            let cx = bar.x + bar.w * (i as f32 + 0.5) / 5.0;
            let col = if i == 2 { Rgba::hex(pal.accent) } else { Rgba::hex(pal.text) };
            draw_icon(ui.batch, Icon::Tab(*t), cx, bar.y + bar.h * 0.5, 26.0 * d, col, round);
        }
        // Line icons in a row inside the panel.
        let icons = [LineIcon::Gear, LineIcon::Trash, LineIcon::Lock, LineIcon::Copy, LineIcon::Search, LineIcon::Play];
        for (i, l) in icons.iter().enumerate() {
            let cx = panel.x + 60.0 * d + i as f32 * 48.0 * d;
            draw_icon(ui.batch, Icon::Line(*l), cx, panel.y + 120.0 * d, 24.0 * d, Rgba::hex(pal.text), round);
        }
        // Capsules.
        for i in 0..3 {
            let c = Rect::new(panel.x + 24.0 * d + i as f32 * 110.0 * d, panel.y + 170.0 * d, 100.0 * d, 40.0 * d);
            glass_surface(ui.batch, pal, d, c, 20.0 * d, ui.theme.control_fill(), pal.bg, false);
        }
        draw_section_label(ui.gl, ui.r, ui.batch, pal, d, "General", panel.x + 24.0 * d, panel.y + 40.0 * d, panel.w);
        draw_row_text(ui.gl, ui.r, ui.batch, pal, d, panel.x + 24.0 * d, panel.y + 250.0 * d, panel.w - 48.0 * d, "Appearance", "Follows the system unless you choose a look.", 1, 0);
        Drawn { kind: crate::kind::Kind::Sheet, frame: panel, radius: 26.0 * d, list: None, heading_x: None, rows_x: None, highlight_row: None }
    });
    (img, s.screen.w as u32, s.screen.h as u32)
}


#[test]
fn the_board_shows_glass_over_the_busy_picture_in_modern_light_modern_dark_and_classic() {
    let (gl, mut r) = require_gpu();
    // Variants: 1 Modern light, 0 Modern dark, 3 Classic.
    let cells: Vec<_> = [1usize, 0, 3].iter().map(|&v| board_cell(&gl, &mut r, v)).collect();
    let (cw, ch) = (cells[0].1, cells[0].2);
    let gap = 24u32;
    let bw = cw * 3 + gap * 4;
    let bh = ch + gap * 2;
    let mut board = vec![255u8; (bw * bh * 4) as usize];
    for (n, (img, w, h)) in cells.iter().enumerate() {
        let x0 = gap + n as u32 * (cw + gap);
        for y in 0..*h {
            let (src, dst) = ((y * w * 4) as usize, (((y + gap) * bw + x0) * 4) as usize);
            board[dst..dst + (*w * 4) as usize].copy_from_slice(&img[src..src + (*w * 4) as usize]);
        }
    }
    save_png("board", bw, bh, &board);
    // The first picture a fresh renderer draws has its row text (black, on the light panel).
    let (img, w, _) = &cells[0];
    let darkest = (904..940).flat_map(|y| (88..300).map(move |x| (x, y))).map(|(x, y)| px(img, *w, x, y)).map(|p| p[0] as u32 + p[1] as u32 + p[2] as u32).min().unwrap();
    assert!(darkest < 150, "the first picture lost its row text (darkest {darkest})");
    // The three pictures differ from each other, and each has glass (the panel's middle is not the sample picture).
    assert_ne!(cells[0].0, cells[1].0);
    assert_ne!(cells[1].0, cells[2].0);
}
