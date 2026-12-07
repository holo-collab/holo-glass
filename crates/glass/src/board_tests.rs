//! Pictures of every overlay and bar in every look and state, and 5-frame strips of the motion in
//! Modern: `HG_SHOTS=<folder> cargo test -p holo-glass board` saves them. They also run in the
//! normal suite, where they check that each state differs from the others as it should and that
//! nothing is blank, cut or off the screen.

use crate::controls::{draw_capsule_icons, Glyph};
use crate::glass_parts as gp;
use crate::kind::Kind;
use crate::motion::{Channel, Motion};
use crate::overlays::{draw_menu, Menu};
use crate::samples::{self, SampleSetup, Size, VARIANTS};
use crate::test_gpu::{require_gpu, shot};
use crate::ui::Ui;
use holo_glass_draw::{Rect, Rgba};
use holo_glass_platform::render::{GlassPress, Renderer};
use holo_glass_platform::Gl;

/// The three looks the boards show: Modern light, Modern dark and Classic (the variant index).
const LOOKS: [(&str, usize); 3] = [("modern-light", 1), ("modern-dark", 0), ("classic", 3)];
/// The two Modern looks the motion strips show.
const MODERN: [(&str, usize); 2] = [("modern-light", 1), ("modern-dark", 0)];
/// Milliseconds after the change at which the five frames of a strip are taken.
const OPEN_AT: [f32; 5] = [25.0, 60.0, 110.0, 180.0, 3000.0];
const CLOSE_AT: [f32; 5] = [20.0, 45.0, 80.0, 120.0, 170.0];

fn motion_for(s: &SampleSetup) -> Motion {
    let mut m = Motion::new();
    m.frozen = true;
    m.set_theme(&s.theme);
    m
}

fn blank() -> samples::Drawn {
    samples::Drawn { kind: Kind::Button, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x0, y0) = (a.x.min(b.x), a.y.min(b.y));
    let (x1, y1) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// A made-up keyboard: a plain block with rows of keys, only so a picture shows the room it takes.
fn draw_keyboard(ui: &mut Ui) {
    let (w, h, d, kb) = (ui.screen.w, ui.screen.h, ui.d(), ui.screen.keyboard_h);
    if kb <= 0.0 {
        return;
    }
    let dark = ui.theme.dark();
    let (base, key) = if dark { (0x1C1C1F, 0x3A3A3D) } else { (0xD3D5DB, 0xFFFFFF) };
    ui.batch.rect(Rect::new(0.0, h - kb, w, kb), Rgba::hex(base), 0.0);
    let (rows, cols) = (4, 10);
    let pad = 6.0 * d;
    let (kw, kh) = ((w - pad * (cols as f32 + 1.0)) / cols as f32, (kb - ui.screen.bot_ins - pad * (rows as f32 + 1.0)) / rows as f32);
    for row in 0..rows {
        for col in 0..cols {
            ui.batch.rect(Rect::new(pad + col as f32 * (kw + pad), h - kb + pad + row as f32 * (kh + pad), kw, kh), Rgba::hex(key), 6.0 * d);
        }
    }
}

/// What a picture is made of: the page, then `piece`.
struct Take<'a> {
    kind: Kind,
    /// A finger held down here for a while before the picture.
    held: Option<(f32, f32)>,
    /// Frames to step before the picture (60 Hz), after `prepare` has aimed things.
    prepare: &'a dyn Fn(&mut Motion),
    steps_ms: f32,
    piece: &'a dyn Fn(&mut Ui),
}

fn take(gl: &Gl, r: &mut Renderer, s: &SampleSetup, t: &Take) -> Vec<u8> {
    let mut m = motion_for(s);
    let modern = s.theme.palette().round && !s.theme.palette().square;
    let go = |m: &mut Motion, r: &mut Renderer, down: Option<(f32, f32)>| {
        shot(gl, r, s, m, |ui| {
            ui.r.press = match down {
                Some(at) if modern => ui.motion.glass_press(at, true, ui.screen.d),
                _ => GlassPress { scale: 1.0, ..GlassPress::default() },
            };
            samples::draw_backdrop(ui, t.kind);
            (t.piece)(ui);
            draw_keyboard(ui);
            blank()
        })
        .0
    };
    // The first frame places whatever sits at rest (the tab mark on its tab).
    let _ = go(&mut m, r, None);
    (t.prepare)(&mut m);
    let mut img;
    if let Some(at) = t.held {
        m.set_touch(Some(at));
        if modern {
            m.press(true, true);
        }
        img = go(&mut m, r, Some(at));
        for _ in 0..16 {
            m.advance(1000.0 / 60.0);
            img = go(&mut m, r, Some(at));
        }
    } else {
        // In frames of 60 Hz up to `steps_ms`, so a spring is stepped as the phone steps it.
        let mut left = t.steps_ms;
        img = go(&mut m, r, None);
        while left > 0.0 {
            let step = left.min(1000.0 / 60.0);
            m.advance(step);
            left -= step;
            if left <= 0.0 || m.moving() {
                img = go(&mut m, r, None);
            }
        }
    }
    img
}

fn save_crop(name: &str, img: &[u8], s: &SampleSetup, area: Rect) {
    let Ok(dir) = std::env::var("HG_SHOTS") else { return };
    std::fs::create_dir_all(&dir).expect("HG_SHOTS folder");
    let m = 28.0 * s.screen.d;
    let (w, h) = (s.screen.w as u32, s.screen.h as u32);
    let x0 = (area.x - m).max(0.0) as u32;
    let y0 = (area.y - m).max(0.0) as u32;
    let x1 = ((area.x + area.w + m) as u32).min(w);
    let y1 = ((area.y + area.h + m) as u32).min(h);
    let full = image::RgbaImage::from_raw(w, h, img.to_vec()).expect("picture size");
    image::imageops::crop_imm(&full, x0, y0, x1 - x0, y1 - y0).to_image().save(format!("{dir}/{name}.png")).expect("save png");
}

fn hash(img: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    img.hash(&mut h);
    h.finish()
}

fn nothing(_: &mut Motion) {}

fn sample_piece(kind: Kind) -> impl Fn(&mut Ui) {
    move |ui| {
        let theme = ui.theme;
        ui.motion.set_theme(&theme);
        let _ = samples::draw_piece(ui, kind);
    }
}

/// One still picture of `kind` in every look; returns the three pictures' hashes.
fn stills(gl: &Gl, r: &mut Renderer, state: &str, name: &str, kind: Kind, setup: &dyn Fn(&mut SampleSetup), held: &dyn Fn(&SampleSetup) -> Option<(f32, f32)>, area: &dyn Fn(&SampleSetup) -> Rect, piece: &dyn Fn(&SampleSetup) -> Box<dyn Fn(&mut Ui)>) -> Vec<u64> {
    let mut hashes = Vec::new();
    for (look, variant) in LOOKS {
        let mut s = samples::setup(variant, Size::Phone);
        setup(&mut s);
        let img = take(gl, r, &s, &Take { kind, held: held(&s), prepare: &nothing, steps_ms: 0.0, piece: &*piece(&s) });
        let a = area(&s);
        save_crop(&format!("{name}-{state}-{look}"), &img, &s, a);
        hashes.push(hash(&img));
    }
    hashes
}

fn default_piece(kind: Kind) -> impl Fn(&SampleSetup) -> Box<dyn Fn(&mut Ui)> {
    move |_| Box::new(sample_piece(kind))
}

fn no_setup(_: &mut SampleSetup) {}

fn no_hold(_: &SampleSetup) -> Option<(f32, f32)> {
    None
}

/// A strip of five frames of a motion in the two Modern looks.
#[allow(clippy::too_many_arguments)]
fn strip(gl: &Gl, r: &mut Renderer, name: &str, dir: &str, kind: Kind, at: [f32; 5], prepare: &dyn Fn(&mut Motion), area: &dyn Fn(&SampleSetup) -> Rect, piece: &dyn Fn(&SampleSetup) -> Box<dyn Fn(&mut Ui)>) {
    // The strips are for looking at: the motion itself is checked by the draw tests of the pieces.
    if std::env::var("HG_SHOTS").is_err() {
        return;
    }
    for (look, variant) in MODERN {
        let s = samples::setup(variant, Size::Phone);
        let mut frames = Vec::new();
        for ms in at {
            let img = take(gl, r, &s, &Take { kind, held: None, prepare, steps_ms: ms, piece: &*piece(&s) });
            frames.push(hash(&img));
            save_crop(&format!("{name}-strip-{dir}-{look}-{}", frames.len()), &img, &s, area(&s));
        }
        let mut uniq = frames.clone();
        uniq.sort();
        uniq.dedup();
        assert!(uniq.len() >= 4, "{name} {dir} {look}: the frames of a motion differ from each other ({} different of 5)", uniq.len());
    }
}

fn distinct(hashes: &[u64]) -> bool {
    let mut h = hashes.to_vec();
    h.sort();
    h.dedup();
    h.len() == hashes.len()
}

// ---- the overlays ----

#[test]
fn board_overlays_in_every_look_and_state() {
    let (gl, mut r) = require_gpu();
    let (gl, r) = (&gl, &mut r);
    let area_of = |kind: Kind| move |s: &SampleSetup| samples::frame(kind, s).0;
    let whole = |s: &SampleSetup| Rect::new(0.0, 0.0, s.screen.w, s.screen.h);

    // Sheet: resting, the Cancel button held. (Its rows have no pressed look in Holo Manga: a
    // finger on a row leaves the picture as it was.)
    let resting = stills(gl, r, "resting", "sheet", Kind::Sheet, &no_setup, &no_hold, &area_of(Kind::Sheet), &default_piece(Kind::Sheet));
    let cancel = |s: &SampleSetup| samples::sheet_parts(s).cancel.map(centre);
    let held = stills(gl, r, "cancel-held", "sheet", Kind::Sheet, &no_setup, &cancel, &area_of(Kind::Sheet), &default_piece(Kind::Sheet));
    let row = |s: &SampleSetup| samples::sheet_parts(s).rows.get(1).map(|r| centre(*r));
    let row_held = stills(gl, r, "row-held", "sheet", Kind::Sheet, &no_setup, &row, &area_of(Kind::Sheet), &default_piece(Kind::Sheet));
    assert!(distinct(&resting) && distinct(&held), "the three looks differ");
    assert_ne!(resting[..2], held[..2], "Modern's held Cancel lights up");
    assert_eq!(resting, row_held, "a finger on a sheet row changes nothing, as in Holo Manga");

    // Alert: with the red action, with the ordinary action, and as a notice with one button.
    let a = stills(gl, r, "resting", "alert", Kind::Alert, &no_setup, &no_hold, &area_of(Kind::Alert), &default_piece(Kind::Alert));
    let plain = |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        let s = *s;
        Box::new(move |ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            let al = crate::overlays::Alert { danger: false, ..samples::alert_spec() };
            crate::overlays::draw_alert(ui, &al, &samples::alert_parts(&s), 1.0);
        })
    };
    let b = stills(gl, r, "plain-action", "alert", Kind::Alert, &no_setup, &no_hold, &area_of(Kind::Alert), &plain);
    let notice = |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        let s = *s;
        Box::new(move |ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            let al = crate::overlays::Alert { title: "Saved", go: "OK", cancel: None, danger: false, message: "Your list is up to date.", ..samples::alert_spec() };
            let l = crate::overlays::alert_layout(&al, &s.screen);
            crate::overlays::draw_alert(ui, &al, &l, 1.0);
        })
    };
    let notice_area = |s: &SampleSetup| {
        let al = crate::overlays::Alert { title: "Saved", go: "OK", cancel: None, danger: false, message: "Your list is up to date.", ..samples::alert_spec() };
        crate::overlays::alert_layout(&al, &s.screen).panel
    };
    let c = stills(gl, r, "notice", "alert", Kind::Alert, &no_setup, &no_hold, &notice_area, &notice);
    assert!(distinct(&a) && distinct(&b) && distinct(&c));
    assert_ne!(a[1], b[1], "the red action and the ordinary one differ");

    // Text dialog: keyboard down, keyboard up, hint only, an error line.
    let t0 = stills(gl, r, "resting", "text-dialog", Kind::TextDialog, &no_setup, &no_hold, &area_of(Kind::TextDialog), &default_piece(Kind::TextDialog));
    let keys = |s: &mut SampleSetup| s.screen.keyboard_h = 720.0;
    let kb_area = |s: &SampleSetup| union(samples::text_dialog_parts(s).panel, Rect::new(0.0, s.screen.h - s.screen.keyboard_h, s.screen.w, s.screen.keyboard_h));
    let t1 = stills(gl, r, "keyboard-up", "text-dialog", Kind::TextDialog, &keys, &no_hold, &kb_area, &default_piece(Kind::TextDialog));
    let hint = |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        let s = *s;
        Box::new(move |ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            let t = crate::overlays::TextEntry { text: "", ..samples::text_entry_spec() };
            crate::overlays::draw_text_entry(ui, &t, &samples::text_dialog_parts(&s), 1.0);
        })
    };
    let t2 = stills(gl, r, "hint", "text-dialog", Kind::TextDialog, &no_setup, &no_hold, &area_of(Kind::TextDialog), &hint);
    let error = |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        let s = *s;
        Box::new(move |ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            let t = crate::overlays::TextEntry { error: true, message: "That name is already taken.", ..samples::text_entry_spec() };
            crate::overlays::draw_text_entry(ui, &t, &samples::text_dialog_parts(&s), 1.0);
        })
    };
    let t3 = stills(gl, r, "error", "text-dialog", Kind::TextDialog, &no_setup, &no_hold, &area_of(Kind::TextDialog), &error);
    assert!(distinct(&t0) && distinct(&t1) && distinct(&t2) && distinct(&t3));
    assert_ne!(t0[0], t1[0], "the dialog moves up with the keyboard");

    // Menu hung from a button near each edge of the screen.
    let places: [(&str, fn(&SampleSetup) -> Rect); 4] = [
        ("top-right", |s| {
            let d = s.screen.d;
            gp::capsule(s.screen.w - gp::SIDE_DP * d, gp::header_cy(s.screen.top_ins, d), 1, d).rect
        }),
        ("top-left", |s| {
            let d = s.screen.d;
            let c = gp::capsule(gp::SIDE_DP * d + 44.0 * d, gp::header_cy(s.screen.top_ins, d), 1, d).rect;
            Rect::new(gp::SIDE_DP * d, c.y, 44.0 * d, c.h)
        }),
        ("bottom-right", |s| {
            let d = s.screen.d;
            let top = samples::tab_bar_parts(s).top();
            gp::capsule(s.screen.w - gp::SIDE_DP * d, top - 60.0 * d, 1, d).rect
        }),
        ("bottom-left", |s| {
            let d = s.screen.d;
            let top = samples::tab_bar_parts(s).top();
            Rect::new(gp::SIDE_DP * d, top - 60.0 * d - 22.0 * d, 44.0 * d, 44.0 * d)
        }),
    ];
    for (place, anchor) in places {
        let menu_at = move |s: &SampleSetup| {
            let items = samples::menu_items();
            let bar_top = Some(samples::tab_bar_parts(s).top());
            crate::overlays::menu_layout(&Menu { items: &items }, anchor(s), samples::values::MENU_W_DP * s.screen.d, &s.screen, bar_top)
        };
        let area = move |s: &SampleSetup| {
            let l = menu_at(s);
            union(l.anchor, l.menu)
        };
        let piece = move |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
            let s = *s;
            Box::new(move |ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                let items = samples::menu_items();
                let l = menu_at(&s);
                // The button the menu hangs from, drawn first.
                let cap = gp::Capsule { rect: l.anchor, boxes: [l.anchor, l.anchor, l.anchor], n: 1 };
                draw_capsule_icons(ui, &cap, &[Glyph::More], ui.theme.control_fill());
                draw_menu(ui, &Menu { items: &items }, &l, 1.0);
                // The menu never covers its own button.
                assert!(l.menu.y >= l.anchor.y + l.anchor.h || l.menu.y + l.menu.h <= l.anchor.y, "{place}: the menu covers its button: {:?} over {:?}", l.menu, l.anchor);
                assert!(l.menu.x >= 0.0 && l.menu.x + l.menu.w <= s.screen.w && l.menu.y >= s.screen.top_ins, "{place}: the menu is on screen");
            })
        };
        let h = stills(gl, r, place, "menu", Kind::Menu, &no_setup, &no_hold, &area, &piece);
        assert!(distinct(&h), "{place}");
    }

    // The motion, five frames at a time in Modern: open, then close.
    let aim = |ch: Channel, to: f32| move |m: &mut Motion| m.aim(ch, to);
    for (name, kind, ch) in [("sheet", Kind::Sheet, Channel::Sheet), ("alert", Kind::Alert, Channel::Sheet), ("text-dialog", Kind::TextDialog, Channel::Sheet), ("menu", Kind::Menu, Channel::Menu)] {
        let area: &dyn Fn(&SampleSetup) -> Rect = if kind == Kind::Sheet || kind == Kind::Menu { &area_of(kind) } else { &whole };
        let area = |s: &SampleSetup| if kind == Kind::Menu { union(samples::menu_anchor(s), samples::menu_parts(s).menu) } else if kind == Kind::Sheet { Rect::new(0.0, samples::sheet_parts(s).sheet.y - 30.0 * s.screen.d, s.screen.w, s.screen.h) } else { area(s) };
        strip(gl, r, name, "open", kind, OPEN_AT, &aim(ch, 1.0), &area, &default_piece(kind));
        let close = move |m: &mut Motion| {
            m.aim(ch, 1.0);
            m.advance(3000.0);
            m.aim(ch, 0.0);
        };
        strip(gl, r, name, "close", kind, CLOSE_AT, &close, &area, &default_piece(kind));
    }
}

// ---- the bars ----

#[test]
fn board_bars_in_every_look_and_state() {
    let (gl, mut r) = require_gpu();
    let (gl, r) = (&gl, &mut r);
    let area_of = |kind: Kind| move |s: &SampleSetup| samples::frame(kind, s).0;

    // Top bar: resting and the first icon held.
    let a = stills(gl, r, "resting", "top-bar", Kind::TopBar, &no_setup, &no_hold, &area_of(Kind::TopBar), &default_piece(Kind::TopBar));
    let icon = |s: &SampleSetup| Some(centre(samples::top_bar_parts(s)[0].boxes[0]));
    let b = stills(gl, r, "icon-held", "top-bar", Kind::TopBar, &no_setup, &icon, &area_of(Kind::TopBar), &default_piece(Kind::TopBar));
    assert!(distinct(&a));
    assert_ne!(a[..2], b[..2], "Modern's held header button lights up");

    // Top bar scrolled: the busy picture under the bar, only its glass (and no page names) over it.
    let scrolled = |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        let s = *s;
        Box::new(move |ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            let (w, h, d) = (ui.screen.w, ui.screen.h, ui.d());
            samples::page::sample_page(ui.batch, w, h, d);
            let text_w = crate::controls::label_w(ui, samples::values::TOPBAR_OPENED_TEXT, crate::palette::Role::Button);
            for (spec, h) in samples::top_bar_specs().iter().zip(samples::top_bar_parts_with(&s, text_w).iter()) {
                crate::bars::draw_top_bar_scrolled(ui, spec, h);
            }
        })
    };
    let sc = stills(gl, r, "scrolled", "top-bar", Kind::TopBar, &no_setup, &no_hold, &area_of(Kind::TopBar), &scrolled);
    assert!(distinct(&sc));
    assert_ne!(sc[..2], a[..2], "the scrolled header differs from the resting one");

    // Tab bar: resting, a finger on the bar (the mark lifts into its glass), another tab chosen.
    let a = stills(gl, r, "resting", "tab-bar", Kind::TabBar, &no_setup, &no_hold, &area_of(Kind::TabBar), &default_piece(Kind::TabBar));
    let finger = |s: &SampleSetup| Some(centre(crate::glass_parts::bar_item(samples::tab_bar_parts(s).bar, 2, 5, s.screen.d)));
    let b = stills(gl, r, "held", "tab-bar", Kind::TabBar, &no_setup, &finger, &area_of(Kind::TabBar), &default_piece(Kind::TabBar));
    let first = |_: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        Box::new(|ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            ui.motion.place(Channel::TabX, 0.0);
            let t = crate::bars::TabBar { items: &samples::TAB_ITEMS, chosen: 0 };
            let l = crate::bars::tab_bar_layout(5, &ui.screen);
            crate::bars::draw_tab_bar(ui, &t, &l);
        })
    };
    let c = stills(gl, r, "first-tab", "tab-bar", Kind::TabBar, &no_setup, &no_hold, &area_of(Kind::TabBar), &first);
    assert!(distinct(&a) && distinct(&c));
    assert_ne!(a[0], c[0], "the mark is on the first tab");
    assert_ne!(a[..2], b[..2], "the held mark is a lens");

    // Search field: closed (just the button), open with the hint, open with text and the keyboard up.
    let closed = |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        let s = *s;
        Box::new(move |ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            let f = crate::bars::SearchField { text: "", hint: samples::values::SEARCH_HINT, focused: false };
            crate::bars::draw_search_field(ui, &f, &samples::search_parts(&s), 0.0);
        })
    };
    let search_area = |s: &SampleSetup| {
        let l = samples::search_parts(s);
        Rect::new(0.0, 0.0, s.screen.w, l.field.y + l.field.h + 12.0 * s.screen.d)
    };
    let s0 = stills(gl, r, "closed", "search-field", Kind::SearchField, &no_setup, &no_hold, &search_area, &closed);
    let hinted = |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
        let s = *s;
        Box::new(move |ui| {
            let theme = ui.theme;
            ui.motion.set_theme(&theme);
            let l = crate::bars::search_layout(&s.screen, false, 0.0);
            let f = crate::bars::SearchField { text: "", hint: samples::values::SEARCH_HINT, focused: true };
            crate::bars::draw_search_field(ui, &f, &l, 1.0);
        })
    };
    let s1 = stills(gl, r, "open-hint", "search-field", Kind::SearchField, &no_setup, &no_hold, &search_area, &hinted);
    let keys = |s: &mut SampleSetup| s.screen.keyboard_h = 720.0;
    let s2 = stills(gl, r, "open-text-keyboard-up", "search-field", Kind::SearchField, &keys, &no_hold, &|s: &SampleSetup| Rect::new(0.0, 0.0, s.screen.w, s.screen.h), &default_piece(Kind::SearchField));
    assert!(distinct(&s0) && distinct(&s1) && distinct(&s2));

    // Toast over the tab bar, with and without an action, and a long message.
    let toast_piece = |action: bool, text: &'static str| {
        move |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
            let s = *s;
            Box::new(move |ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                ui.motion.place(Channel::TabX, samples::values::TAB_CHOSEN as f32);
                let tabs = crate::bars::TabBar { items: &samples::TAB_ITEMS, chosen: samples::values::TAB_CHOSEN };
                crate::bars::draw_tab_bar(ui, &tabs, &samples::tab_bar_parts(&s));
                let t = crate::bars::Toast { text, action: action.then_some(samples::values::TOAST_ACTION) };
                let (pal, d) = (ui.pal(), ui.d());
                let em = pal.px(crate::palette::Role::Chip, d);
                let tw = ui.r.measure(text, em, 600.0 * d, pal.weight(crate::palette::Role::Chip));
                let aw = ui.r.measure(samples::values::TOAST_ACTION, em, 200.0 * d, pal.weight(crate::palette::Role::Chip));
                let (pill, act) = crate::bars::toast_layout(&t, &s.screen, Some(samples::tab_bar_parts(&s).top()), tw, aw);
                let form = samples::sample_form(ui, Channel::Toast);
                crate::bars::draw_toast(ui, &t, pill, act, form);
            })
        }
    };
    let toast_area = |s: &SampleSetup| Rect::new(0.0, samples::tab_bar_parts(s).top() - 80.0 * s.screen.d, s.screen.w, 80.0 * s.screen.d + samples::tab_bar_parts(s).bar.h);
    let with = stills(gl, r, "with-action", "toast", Kind::Toast, &no_setup, &no_hold, &toast_area, &toast_piece(true, samples::values::TOAST_TEXT));
    let without = stills(gl, r, "no-action", "toast", Kind::Toast, &no_setup, &no_hold, &toast_area, &toast_piece(false, samples::values::TOAST_TEXT));
    let long = stills(gl, r, "long-with-action", "toast", Kind::Toast, &no_setup, &no_hold, &toast_area, &toast_piece(true, samples::values::LONG));
    assert!(distinct(&with) && distinct(&without) && distinct(&long));
    assert_ne!(with, without);

    // Progress at a few values, and the spinner a step on.
    let prog = |frac: f32, phase: f32| {
        move |s: &SampleSetup| -> Box<dyn Fn(&mut Ui)> {
            let s = *s;
            Box::new(move |ui| {
                let theme = ui.theme;
                ui.motion.set_theme(&theme);
                let (spin, bar) = samples::progress_parts(&s);
                crate::bars::draw_progress(ui, &crate::bars::Progress::Spinner, spin, phase);
                crate::bars::draw_progress(ui, &crate::bars::Progress::Bar { frac }, bar, 0.0);
            })
        }
    };
    let prog_area = |s: &SampleSetup| {
        let (spin, bar) = samples::progress_parts(s);
        union(spin, bar)
    };
    let mut seen = Vec::new();
    for (state, frac, phase) in [("empty", 0.0, 0.0), ("forty", 0.4, 0.0), ("full", 1.0, 0.0), ("forty-spinner-later", 0.4, 0.3)] {
        let h = stills(gl, r, state, "progress", Kind::Progress, &no_setup, &no_hold, &prog_area, &prog(frac, phase));
        assert!(distinct(&h), "{state}");
        seen.push(h);
    }
    assert!(distinct(&[seen[0][1], seen[1][1], seen[2][1], seen[3][1]]), "the four progress states differ");

    // Motion strips: the tab mark's slide, the search field growing, the toast forming and leaving.
    let slide = |m: &mut Motion| m.aim(Channel::TabX, 4.0);
    let bar_area = |s: &SampleSetup| samples::tab_bar_parts(s).bar;
    strip(gl, r, "tab-bar", "slide", Kind::TabBar, [20.0, 50.0, 90.0, 150.0, 3000.0], &slide, &bar_area, &default_piece(Kind::TabBar));
    let grow = |m: &mut Motion| m.aim(Channel::Search, 1.0);
    strip(gl, r, "search-field", "open", Kind::SearchField, OPEN_AT, &grow, &search_area, &default_piece(Kind::SearchField));
    let shrink = |m: &mut Motion| {
        m.aim(Channel::Search, 1.0);
        m.advance(3000.0);
        m.aim(Channel::Search, 0.0);
    };
    strip(gl, r, "search-field", "close", Kind::SearchField, CLOSE_AT, &shrink, &search_area, &default_piece(Kind::SearchField));
    let form = |m: &mut Motion| m.aim(Channel::Toast, 1.0);
    strip(gl, r, "toast", "open", Kind::Toast, OPEN_AT, &form, &toast_area, &toast_piece(true, samples::values::TOAST_TEXT));
    let leave = |m: &mut Motion| {
        m.aim(Channel::Toast, 1.0);
        m.advance(3000.0);
        m.aim(Channel::Toast, 0.0);
    };
    strip(gl, r, "toast", "close", Kind::Toast, CLOSE_AT, &leave, &toast_area, &toast_piece(true, samples::values::TOAST_TEXT));
    let _ = VARIANTS.len();
}
