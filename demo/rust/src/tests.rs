//! The demo's screens, checked with no window. Touches go through `DemoApp::touch`, the same way
//! the phone's do; pictures go through `DemoApp::draw` on the real card.

use crate::app::{DemoApp, Field, FieldRequest, Overlay, TouchKind};
use crate::screens::{Control, Tab};
use crate::shots;
use holo_glass::motion::Channel;
use holo_glass::theme::{Look, ThemeMode};
use holo_glass_draw::batch::{Batch, KIND_GLYPH};
use holo_glass_draw::Rect;

/// A Sony Xperia's screen: 1080 by 2520 at 2.625 pixels to the dp.
const W: f32 = 1080.0;
const H: f32 = 2520.0;
const D: f32 = 2.625;

fn app() -> DemoApp {
    let mut a = DemoApp::new(D);
    a.resize(W, H);
    a.set_insets(30.0 * D, 24.0 * D);
    a.set_system(false, false);
    a
}

struct Clock(i64);

impl Clock {
    fn new() -> Clock {
        Clock(1_000_000_000)
    }

    /// 120 Hz frames until nothing is asked for; false if still going after `secs` seconds.
    fn settle(&mut self, a: &mut DemoApp, secs: f32) -> bool {
        for _ in 0..(secs * 120.0) as usize {
            self.0 += 8_333_333;
            if !a.step_frame(self.0) {
                return true;
            }
        }
        false
    }

    fn frames(&mut self, a: &mut DemoApp, n: usize) {
        for _ in 0..n {
            self.0 += 8_333_333;
            a.step_frame(self.0);
        }
    }
}

fn centre(r: Rect) -> (f32, f32) {
    (r.x + r.w * 0.5, r.y + r.h * 0.5)
}

fn tap(a: &mut DemoApp, x: f32, y: f32) {
    a.touch(TouchKind::Down, x, y);
    a.touch(TouchKind::Up, x, y);
}

fn go_tab(a: &mut DemoApp, t: Tab) {
    let (x, y) = centre(a.tab_cell(t.index()));
    tap(a, x, y);
}

/// Drags the page by `dy` pixels (up is negative) in small steps, as a finger does.
fn drag(a: &mut DemoApp, x: f32, y: f32, dy: f32) {
    a.touch(TouchKind::Down, x, y);
    let steps = 12;
    for i in 1..=steps {
        a.touch(TouchKind::Move, x, y + dy * i as f32 / steps as f32);
    }
    a.touch(TouchKind::Up, x, y + dy);
}

/// Scrolls the page, as a finger does, until the control shows between the header and the tab bar.
fn reveal(a: &mut DemoApp, c: Control) {
    let bar_top = a.bar_top();
    for _ in 0..30 {
        let r = a.control_rect(c).unwrap_or_else(|| panic!("no control {c:?}"));
        let (_, y) = centre(r);
        if c == Control::SearchButton || c == Control::Display || (y > 96.0 * D && y < bar_top - 20.0 * D) {
            return;
        }
        let dy = if y >= bar_top - 20.0 * D { -(H * 0.12) } else { H * 0.12 };
        drag(a, W * 0.5, H * 0.5, dy);
    }
    panic!("could not bring {c:?} into view");
}

/// The four display settings live in the Display sheet (the gear in the title bar opens it).
fn is_setting(c: Control) -> bool {
    matches!(c, Control::Look(_) | Control::Theme(_) | Control::Frosted | Control::ReduceMotion)
}

/// Where a setting's control lies in the Display sheet (opened and closed again), if it has one now.
fn setting_rect(a: &mut DemoApp, c: Control) -> Option<Rect> {
    let g = a.control_rect(Control::Display).expect("the gear");
    let (x, y) = centre(g);
    tap(a, x, y);
    assert_eq!(a.overlay(), Some(Overlay::Display));
    let r = a.control_rect(c);
    a.back();
    r
}

fn tap_control(a: &mut DemoApp, c: Control) {
    if is_setting(c) {
        let (x, y) = centre(a.control_rect(Control::Display).expect("the gear"));
        tap(a, x, y);
        assert_eq!(a.overlay(), Some(Overlay::Display));
        let (x, y) = centre(a.control_rect(c).unwrap_or_else(|| panic!("the Display sheet lacks {c:?}")));
        tap(a, x, y);
        a.back();
        return;
    }
    reveal(a, c);
    let r = a.control_rect(c).unwrap_or_else(|| panic!("no control {c:?} on {:?}", a.tab()));
    let (x, y) = centre(r);
    tap(a, x, y);
}

fn scroll_to_end(a: &mut DemoApp) {
    for _ in 0..12 {
        drag(a, W * 0.5, H * 0.55, -H * 0.4);
    }
}

#[test]
fn a_new_app_needs_one_frame_then_rests() {
    let mut a = DemoApp::new(D);
    a.resize(W, H);
    a.set_insets(30.0 * D, 24.0 * D);
    assert!(a.needs_frame(), "a new app must ask for its first frame");
    let mut clock = Clock::new();
    assert!(clock.settle(&mut a, 2.0), "still asking for frames after two seconds");
    assert!(!a.needs_frame());
}

#[test]
fn tapping_a_tab_moves_the_mark_and_frames_stop_after() {
    let mut a = app();
    let mut clock = Clock::new();
    assert!(clock.settle(&mut a, 2.0));
    go_tab(&mut a, Tab::ALL[3]);
    assert!(a.needs_frame(), "a tap on a tab must ask for frames");
    assert!(clock.settle(&mut a, 2.0), "the mark never came to rest");
    assert_eq!(a.tab(), Tab::ALL[3]);
    assert!(!a.needs_frame());
}

#[test]
fn back_with_nothing_open_is_not_used() {
    let mut a = app();
    assert!(!a.back());
}

#[test]
fn every_tab_opens_its_screen() {
    let mut a = app();
    for t in Tab::ALL {
        go_tab(&mut a, t);
        assert_eq!(a.tab(), t);
        // The gear is on every screen and opens the Display sheet with the four settings.
        assert!(a.control_rect(Control::Display).is_some(), "{t:?} lacks the gear");
        for c in [Control::Look(0), Control::Look(1), Control::Theme(0), Control::Theme(2), Control::Frosted, Control::ReduceMotion] {
            assert!(setting_rect(&mut a, c).is_some(), "{t:?} lacks {c:?}");
        }
        let own = match t {
            Tab::Buttons => Control::PlainButton(0),
            Tab::Lists => Control::OpenList,
            Tab::Sheets => Control::Rename,
            Tab::Menus => Control::MenuButton,
            Tab::Bars => return_bars(),
            Tab::Fields => Control::Slider,
            Tab::Toasts => Control::StopSpinner,
        };
        if t != Tab::Bars {
            assert!(a.control_rect(own).is_some(), "{t:?} lacks {own:?}");
        }
    }
}

fn return_bars() -> Control {
    Control::Look(0)
}

#[test]
fn classic_hides_the_theme_choice_and_turns_dark() {
    let mut a = app();
    assert!(!a.theme().dark(), "the phone is in light mode");
    assert!(setting_rect(&mut a, Control::Theme(0)).is_some());
    tap_control(&mut a, Control::Look(1));
    assert_eq!(a.theme().look, Look::Classic);
    assert!(a.theme().dark(), "Classic is dark only");
    assert!(setting_rect(&mut a, Control::Theme(0)).is_none(), "Classic has no Theme choice");
    tap_control(&mut a, Control::Look(0));
    assert_eq!(a.theme().look, Look::Modern);
    assert!(!a.theme().dark());
    assert!(setting_rect(&mut a, Control::Theme(1)).is_some());
    tap_control(&mut a, Control::Theme(2));
    assert_eq!(a.model().mode, ThemeMode::Dark);
    assert!(a.theme().dark());
}

#[test]
fn reduce_motion_reaches_the_kit() {
    let mut clock = Clock::new();
    // The switch starts at the phone's own setting.
    let mut a = DemoApp::new(D);
    a.resize(W, H);
    a.set_insets(30.0 * D, 24.0 * D);
    a.set_system(false, true);
    assert!(a.theme().reduce_motion && a.motion().reduced, "the phone asks for less motion, so the switch starts on");

    let mut a = app();
    assert!(!a.motion().reduced);
    go_tab(&mut a, Tab::Sheets);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::ReduceMotion);
    assert!(a.theme().reduce_motion, "the switch turned it on");
    assert!(a.motion().reduced, "the kit's motion store heard about it");
    tap_control(&mut a, Control::OpenSheet);
    // Opening runs to the end and rests; the picture test shows it only fades.
    assert!(clock.settle(&mut a, 2.0));
    assert!(a.motion().form(Channel::Sheet) > 0.999);
}

#[test]
fn an_outside_tap_closes_the_sheet_and_back_does_too() {
    let mut clock = Clock::new();
    let mut a = app();
    go_tab(&mut a, Tab::Sheets);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::OpenSheet);
    assert_eq!(a.overlay(), Some(Overlay::Sheet));
    assert!(clock.settle(&mut a, 2.0));
    let sheet = a.modal_rect().expect("the sheet has a shape");
    tap(&mut a, sheet.x + sheet.w * 0.5, sheet.y * 0.5);
    assert_eq!(a.overlay(), None, "a tap outside the sheet closes it");
    assert!(clock.settle(&mut a, 2.0));
    tap_control(&mut a, Control::OpenSheet);
    assert_eq!(a.overlay(), Some(Overlay::Sheet));
    assert!(a.back(), "Back is used when a sheet is open");
    assert_eq!(a.overlay(), None);
    assert!(!a.back(), "and not used when nothing is");
}

#[test]
fn a_tap_while_the_sheet_closes_reaches_the_page() {
    let mut clock = Clock::new();
    let mut a = app();
    go_tab(&mut a, Tab::Sheets);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::OpenSheet);
    clock.settle(&mut a, 2.0);
    let sheet = a.modal_rect().unwrap();
    tap(&mut a, sheet.x + sheet.w * 0.5, sheet.y * 0.5);
    // The sheet is still on its way down when the next tap lands on the page.
    clock.frames(&mut a, 3);
    assert!(a.motion().form(Channel::Sheet) > 0.05, "the sheet should still be closing");
    let before = a.theme().frosted;
    tap_control(&mut a, Control::Frosted);
    assert_eq!(a.theme().frosted, !before, "the tap must reach the page switch");
}

#[test]
fn turning_the_phone_keeps_an_open_sheet_whole() {
    let mut clock = Clock::new();
    for (tab, ctl, which) in [
        (Tab::Sheets, Control::OpenSheet, Overlay::Sheet),
        (Tab::Sheets, Control::OpenAlert, Overlay::Alert),
        (Tab::Sheets, Control::Rename, Overlay::Rename),
        (Tab::Lists, Control::OpenList, Overlay::List),
        (Tab::Menus, Control::MenuButton, Overlay::Menu),
    ] {
        let mut a = app();
        go_tab(&mut a, tab);
        clock.settle(&mut a, 2.0);
        tap_control(&mut a, ctl);
        assert_eq!(a.overlay(), Some(which));
        clock.settle(&mut a, 2.0);
        let upright = a.modal_rect().unwrap();
        a.resize(H, W);
        clock.settle(&mut a, 2.0);
        let sideways = a.modal_rect().unwrap();
        assert!(sideways.x >= 0.0 && sideways.y >= 0.0 && sideways.x + sideways.w <= H + 0.5 && sideways.y + sideways.h <= W + 0.5, "{which:?} sideways {sideways:?}");
        a.resize(W, H);
        clock.settle(&mut a, 2.0);
        assert_eq!(a.modal_rect().unwrap(), upright, "{which:?} must come back the same");
    }
}

#[test]
fn every_screen_rests_after_use() {
    let mut clock = Clock::new();
    for t in Tab::ALL {
        let mut a = app();
        go_tab(&mut a, t);
        clock.settle(&mut a, 2.0);
        let ids: Vec<Control> = a.controls().into_iter().map(|(c, _)| c).collect();
        assert!(ids.len() >= 1, "{t:?} has only {} controls", ids.len());
        for c in ids {
            // The Classic look hides the Theme choice, so a control may be gone by its turn.
            if a.control_rect(c).is_none() {
                continue;
            }
            tap_control(&mut a, c);
            clock.settle(&mut a, 1.0);
            if a.overlay().is_some() {
                a.back();
            }
            // The look went back to Modern for the next control.
            if a.theme().look == Look::Classic {
                tap_control(&mut a, Control::Look(0));
            }
        }
        assert!(clock.settle(&mut a, 6.0), "{t:?} still asks for frames 6 s after the last tap");
        assert!(!a.needs_frame());
    }
}

/// How many letters of a picture lie inside `r`.
fn glyphs_in(batch: &Batch, r: Rect) -> usize {
    batch.instances().iter().filter(|i| i.params[3] == KIND_GLYPH && r.contains(i.rect[0] + i.rect[2] * 0.5, i.rect[1] + i.rect[3] * 0.5)).count()
}

fn request(a: &mut DemoApp, f: Field) -> Option<FieldRequest> {
    let mut last = None;
    while let Some(r) = a.take_field_request() {
        if r.field == f {
            last = Some(r);
        }
    }
    last
}

#[test]
fn pieces_of_different_sizes_in_one_row_share_a_centre_line() {
    let mut a = app();
    let parts: Vec<Rect> = (0..7).filter_map(|i| a.control_rect(Control::PlainButton(i))).collect();
    assert!(parts.len() >= 4);
    let first_row: Vec<&Rect> = parts.iter().filter(|p| (p.y + p.h * 0.5 - (parts[0].y + parts[0].h * 0.5)).abs() < 40.0 * D).collect();
    assert!(first_row.len() >= 3, "the first row holds several pieces");
    let c0 = first_row[0].y + first_row[0].h * 0.5;
    for p in &first_row {
        assert!((p.y + p.h * 0.5 - c0).abs() < 0.6, "{p:?} is not on the row's centre line {c0}");
    }
    assert!(first_row.iter().any(|p| (p.h - first_row[0].h).abs() > 1.0), "the sizes differ on purpose");
}

#[test]
fn typing_the_first_letter_keeps_the_keyboard_up() {
    let mut clock = Clock::new();
    let mut a = app();
    go_tab(&mut a, Tab::Fields);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::SearchButton);
    assert!(clock.settle(&mut a, 2.0));
    let _ = request(&mut a, Field::Search);
    // The first letter makes the clear button appear, which moves the line: the
    // phone's line is placed again, and the keyboard must not be asked to go.
    a.text_changed(Field::Search, "b");
    let req = request(&mut a, Field::Search).expect("the line is placed again");
    assert!(req.show && req.focus, "the keyboard must stay up while typing: {req:?}");
}

#[test]
fn typing_reaches_the_search_field_and_the_dialog() {
    let (gl, mut r) = shots::require_gpu();
    let mut clock = Clock::new();
    let mut batch = Batch::new();
    let mut a = app();
    go_tab(&mut a, Tab::Fields);
    clock.settle(&mut a, 2.0);
    // The magnifier at the top opens the field.
    tap_control(&mut a, Control::SearchButton);
    assert!(clock.settle(&mut a, 2.0));
    a.draw(&gl, &mut r, &mut batch);
    let field = holo_glass::bars::search_layout(&a.screen(), false, 0.0).field;
    let empty = glyphs_in(&batch, field);
    a.text_changed(Field::Search, "blue");
    a.draw(&gl, &mut r, &mut batch);
    assert!(glyphs_in(&batch, field) >= 4 && glyphs_in(&batch, field) != empty, "typing 'blue' must change the field's letters ({} -> {})", empty, glyphs_in(&batch, field));
    let req = request(&mut a, Field::Search).expect("the phone's search line is asked for");
    assert!(req.show && req.rect.w > 100.0 && req.rect.h > 20.0, "{req:?}");
    assert!(req.rect.x >= 0.0 && req.rect.x + req.rect.w <= W && req.rect.y >= 0.0 && req.rect.y + req.rect.h <= H);
    assert!(req.text_ink != req.hint_ink);

    go_tab(&mut a, Tab::Sheets);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::Rename);
    assert!(clock.settle(&mut a, 2.0));
    a.draw(&gl, &mut r, &mut batch);
    let panel = a.modal_rect().unwrap();
    let before = glyphs_in(&batch, panel);
    a.text_changed(Field::Dialog, "Blue folder two");
    a.draw(&gl, &mut r, &mut batch);
    assert!(glyphs_in(&batch, panel) > before, "typing into the dialog must add letters");
    let req = request(&mut a, Field::Dialog).expect("the dialog's line is asked for");
    assert!(req.show && req.rect.x >= panel.x && req.rect.x + req.rect.w <= panel.x + panel.w && req.rect.y >= panel.y && req.rect.y + req.rect.h <= panel.y + panel.h, "{req:?} not in {panel:?}");
    // The phone draws the words in its own typing line: the picture leaves them out.
    a.set_native_text(true);
    a.draw(&gl, &mut r, &mut batch);
    assert!(glyphs_in(&batch, a.modal_rect().unwrap()) < before, "with the phone's typing line the field's words are not drawn twice");
}

#[test]
fn reduced_motion_only_fades_the_sheet() {
    let (gl, mut r) = shots::require_gpu();
    let mut batch = Batch::new();
    let mut clock = Clock::new();
    let rects_at = |a: &mut DemoApp, clock: &mut Clock, frames: usize, batch: &mut Batch, r: &mut holo_glass_platform::render::Renderer| {
        clock.frames(a, frames);
        a.draw(&gl, r, batch);
        batch.instances().iter().map(|i| i.rect).collect::<Vec<_>>()
    };
    let mut a = app();
    go_tab(&mut a, Tab::Sheets);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::ReduceMotion);
    tap_control(&mut a, Control::OpenSheet);
    let one = rects_at(&mut a, &mut clock, 2, &mut batch, &mut r);
    let two = rects_at(&mut a, &mut clock, 3, &mut batch, &mut r);
    assert_eq!(one, two, "with Reduce motion the sheet stays put while it fades in");

    let mut a = app();
    go_tab(&mut a, Tab::Sheets);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::OpenSheet);
    let one = rects_at(&mut a, &mut clock, 2, &mut batch, &mut r);
    let two = rects_at(&mut a, &mut clock, 3, &mut batch, &mut r);
    assert_ne!(one, two, "without it the sheet rises");
}

#[test]
fn classic_never_moves() {
    let mut clock = Clock::new();
    let mut a = app();
    go_tab(&mut a, Tab::Sheets);
    clock.settle(&mut a, 2.0);
    tap_control(&mut a, Control::Look(1));
    clock.settle(&mut a, 1.0);
    tap_control(&mut a, Control::OpenSheet);
    assert_eq!(a.motion().form(Channel::Sheet), 1.0, "Classic opens whole at once");
    tap_control(&mut a, Control::OpenAlert);
}

#[test]
fn scrolled_to_the_end_nothing_sits_under_the_tab_bar() {
    let mut clock = Clock::new();
    for (t, classic) in Tab::ALL.into_iter().flat_map(|t| [(t, false), (t, true)]) {
        let mut a = app();
        if classic {
            tap_control(&mut a, Control::Look(1));
        }
        go_tab(&mut a, t);
        clock.settle(&mut a, 2.0);
        scroll_to_end(&mut a);
        let bar_top = a.bar_top();
        let all = a.controls();
        assert!(all.len() >= 1, "{t:?} has only {} controls", all.len());
        for (c, r) in all {
            assert!(r.y + r.h <= bar_top - 16.0 * D + 0.5, "{t:?}: {c:?} at {r:?} is not 16 dp above the tab bar (top {bar_top})");
        }
    }
}

#[test]
fn controls_keep_16_dp_from_the_edges() {
    let mut a = app();
    for t in Tab::ALL {
        go_tab(&mut a, t);
        let all = a.controls();
        assert!(all.len() >= 1, "{t:?} has only {} controls", all.len());
        for (c, r) in all {
            // The chip row runs to the page's edge by design (it fades out there).
            if matches!(c, Control::Chip(_)) {
                continue;
            }
            assert!(r.x >= 16.0 * D - 0.5 && r.x + r.w <= W - 16.0 * D + 0.5, "{t:?}: {c:?} {r:?} is closer than 16 dp to a side");
        }
    }
}

/// Every screen in every look, saved to `$HG_SHOTS` when it is set (the scratch folder), and
/// looked at by a person.
#[test]
fn screen_pictures() {
    let (gl, mut r) = shots::require_gpu();
    let dir = std::env::var("HG_SHOTS").ok();
    let mut batch = Batch::new();
    let mut clock = Clock::new();
    let variants = [("modern-dark", true, true, false), ("modern-light", false, true, false), ("modern-dark-solid", true, false, false), ("classic", true, true, true)];
    for (name, dark, frosted, classic) in variants {
        let setup = |t: Tab, clock: &mut Clock| {
            let mut a = DemoApp::new(D);
            a.resize(W, H);
            a.set_insets(30.0 * D, 24.0 * D);
            a.set_system(dark, false);
            if classic {
                tap_control(&mut a, Control::Look(1));
            }
            if !frosted {
                tap_control(&mut a, Control::Frosted);
            }
            go_tab(&mut a, t);
            clock.settle(&mut a, 2.0);
            a
        };
        let mut shoot = |a: &mut DemoApp, label: &str| {
            let px = shots::render(a, &gl, &mut r, &mut batch);
            assert!(px.iter().any(|&b| b != 0), "{label} is blank");
            if let Some(d) = &dir {
                shots::save_png(d, &format!("demo-{label}-{name}"), W as u32, H as u32, &px);
            }
        };
        for t in Tab::ALL {
            let mut a = setup(t, &mut clock);
            shoot(&mut a, &format!("{}", t.label().to_lowercase()));
            scroll_to_end(&mut a);
            clock.settle(&mut a, 2.0);
            shoot(&mut a, &format!("{}-end", t.label().to_lowercase()));
        }
        // Each overlay opened.
        let mut open = |t: Tab, c: Control, label: &str, shoot: &mut dyn FnMut(&mut DemoApp, &str), keyboard: f32, typed: Option<(Field, &str)>| {
            let mut a = setup(t, &mut clock);
            tap_control(&mut a, c);
            if keyboard > 0.0 {
                a.set_keyboard(keyboard);
            }
            if let Some((f, text)) = typed {
                a.text_changed(f, text);
            }
            clock.settle(&mut a, 2.0);
            shoot(&mut a, label);
        };
        open(Tab::Buttons, Control::Display, "display", &mut shoot, 0.0, None);
        open(Tab::Sheets, Control::OpenSheet, "sheet", &mut shoot, 0.0, None);
        open(Tab::Sheets, Control::OpenAlert, "alert", &mut shoot, 0.0, None);
        open(Tab::Sheets, Control::OneButtonAlert, "notice", &mut shoot, 0.0, None);
        open(Tab::Sheets, Control::Rename, "rename", &mut shoot, 0.0, None);
        open(Tab::Sheets, Control::Rename, "rename-keyboard", &mut shoot, 760.0, Some((Field::Dialog, "Blue folder two")));
        open(Tab::Lists, Control::OpenList, "list", &mut shoot, 0.0, None);
        open(Tab::Menus, Control::MenuButton, "menu", &mut shoot, 0.0, None);
        open(Tab::Fields, Control::SearchButton, "search", &mut shoot, 760.0, Some((Field::Search, "blue")));
        open(Tab::Toasts, Control::ShowMessageAction, "toast", &mut shoot, 0.0, None);
        open(Tab::Toasts, Control::StartSpinner, "spinner", &mut shoot, 0.0, None);
    }
}

#[test]
fn the_page_under_the_title_is_all_pieces_and_the_display_sheet_holds_the_settings() {
    for t in Tab::ALL {
        for classic in [false, true] {
            let mut a = app();
            if classic {
                tap_control(&mut a, Control::Look(1));
            }
            go_tab(&mut a, t);
            // The gear is a round 44 dp button at the right of the title bar (on Fields, left of the magnifier).
            let g = a.control_rect(Control::Display).unwrap();
            assert!((g.w - 44.0 * D).abs() < 0.5 && g.y >= 0.0 && g.y + g.h <= crate::screens::content_top(&a.screen()), "{t:?}: {g:?}");
            if t != Tab::Fields {
                assert!((g.x + g.w - (W - 16.0 * D)).abs() < 0.5, "{t:?}: the gear sits at the right edge: {g:?}");
            } else {
                let m = a.control_rect(Control::SearchButton).unwrap();
                assert!(g.x + g.w <= m.x, "the gear sits left of the magnifier");
            }
            // The sheet's controls each sit in their own full-width row, inside the sheet, none overlapping.
            let (x, y) = centre(g);
            tap(&mut a, x, y);
            let sheet = a.modal_rect().unwrap();
            let rows: Vec<Rect> = a.controls().into_iter().filter(|(c, _)| is_setting(*c)).map(|(_, r)| r).collect();
            assert!(rows.len() >= 4);
            for r in &rows {
                assert!(r.x >= sheet.x && r.x + r.w <= sheet.x + sheet.w && r.y >= sheet.y && r.y + r.h <= sheet.y + sheet.h, "{r:?} outside {sheet:?}");
            }
            a.back();
        }
    }
}

#[test]
fn a_plain_tap_in_the_gesture_strip_works_but_a_drag_from_it_is_the_systems() {
    for classic in [false, true] {
        let mut a = app();
        // The phone says its Back strip is 30 dp each side (wider than the last tab's centre).
        a.set_gesture_insets(30.0 * D, 30.0 * D);
        if classic {
            tap_control(&mut a, Control::Look(1));
        }
        for i in [6usize, 0, 3] {
            let (x, y) = centre(a.tab_cell(i));
            if i != 3 && classic {
                assert!(x < 30.0 * D || x > W - 30.0 * D, "the last and first tab centres lie in the strip in Classic ({x})");
            }
            tap(&mut a, x, y);
            assert_eq!(a.tab().index(), i, "classic={classic}: a tap on tab {i} at x={x} must select it");
        }
        // A drag that starts in the strip does not scroll the page.
        let before = a.scroll();
        drag(&mut a, 5.0 * D, H * 0.5, -H * 0.3);
        assert_eq!(a.scroll(), before, "a drag from the strip is the system's");
        drag(&mut a, W * 0.5, H * 0.5, -H * 0.3);
        assert!(a.scroll() > before, "a drag in the middle scrolls");
    }
}

#[test]
fn classic_has_a_solid_strip_to_the_foot_and_messages_stand_16_dp_clear() {
    let mut clock = Clock::new();
    for classic in [false, true] {
        let mut a = app();
        go_tab(&mut a, Tab::Toasts);
        if classic {
            tap_control(&mut a, Control::Look(1));
            let cell = a.tab_cell(2);
            assert!((cell.y + cell.h - H).abs() < 0.5, "Classic's strip runs to the screen's foot");
        }
        clock.settle(&mut a, 2.0);
        tap_control(&mut a, Control::ShowMessageAction);
        let pill = a.toast_rect().expect("a message is up");
        assert!(pill.y + pill.h <= a.bar_top() - 16.0 * D + 0.5, "classic={classic}: the message touches the tab bar ({pill:?}, bar {})", a.bar_top());
    }
}
