use super::*;
use crate::glass_parts as gp;
use crate::icons::{Icon, LineIcon};
use crate::kind::Kind;
use crate::samples::{self, Size, VARIANTS};

fn phone() -> Screen {
    samples::setup(0, Size::Phone).screen
}

#[test]
fn sheet_rows_and_cancel_are_hit_and_outside_is_none() {
    let s = phone();
    let rows = ["One", "Two", "Three"];
    let sheet = Sheet { title: "Sort by", rows: &rows, chosen: Some(0), cancel: Some("Cancel") };
    let l = sheet_layout(&sheet, &s);
    assert_eq!(l.rows.len(), 3);
    for (i, r) in l.rows.iter().enumerate() {
        assert_eq!(l.hit(r.x + r.w * 0.5, r.y + r.h * 0.5), Some(SheetHit::Row(i)));
    }
    let c = l.cancel.unwrap();
    assert_eq!(l.hit(c.x + c.w * 0.5, c.y + c.h * 0.5), Some(SheetHit::Cancel));
    assert_eq!(l.hit(l.grab.x + 1.0, l.grab.y + 1.0), Some(SheetHit::Inside));
    assert_eq!(l.hit(l.sheet.x + l.sheet.w * 0.5, l.sheet.y - 5.0), None);
    assert_eq!(l.hit(l.sheet.x - 1.0, l.sheet.y + 20.0), None);
    assert_eq!(l.shape(), l.sheet);
    let none = Sheet { cancel: None, ..sheet };
    assert!(sheet_layout(&none, &s).cancel.is_none());
}

/// Holo Manga's sheets never drop rows and never scroll: the sheet is as tall as its rows
/// (`gp::sheet`), so a long one runs up past the top of the window. (Only the list part scrolls,
/// and that is the `lists` piece.) The kit keeps every row, laid out as Holo Manga lays them.
#[test]
fn a_sheet_taller_than_the_screen_keeps_every_row_as_holo_manga_does() {
    let names: Vec<String> = (1..=20).map(|i| format!("Row {i}")).collect();
    let rows: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
    let sheet = Sheet { title: "Long", rows: &rows, chosen: None, cancel: Some("Cancel") };
    for size in [Size::Phone, Size::Landscape, Size::Unfolded] {
        let s = samples::setup(0, size).screen;
        let d = s.d;
        let l = sheet_layout(&sheet, &s);
        assert_eq!(l.rows.len(), 20, "{size:?}: rows dropped");
        let lift = if s.bot_ins > 32.0 * d { s.bot_ins } else { 0.0 };
        let want = gp::sheet(s.w, s.h - lift, 20.0 * SHEET_ROW_DP * d, d);
        assert_eq!(l.sheet, want, "{size:?}: the sheet is gp::sheet over every row");
        for (i, r) in l.rows.iter().enumerate() {
            assert_eq!(r.y, gp::sheet_rows_top(want, d) + i as f32 * SHEET_ROW_DP * d, "{size:?}: row {i}");
            assert_eq!(l.hit(r.x + r.w * 0.5, r.y + r.h * 0.5), Some(SheetHit::Row(i)));
        }
        assert_eq!(l.cancel.unwrap(), gp::sheet_cancel(want, 20.0 * SHEET_ROW_DP * d, d));
    }
}

#[test]
fn an_alert_with_one_button_spans_both_places() {
    let s = phone();
    let two = alert_layout(&Alert { title: "T", message: "M", cancel: Some("Cancel"), go: "Go", danger: false }, &s);
    let one = alert_layout(&Alert { title: "T", message: "M", cancel: None, go: "OK", danger: false }, &s);
    let (_, [left, right]) = gp::dialog(s.w, s.h, 1, s.d);
    assert!(one.cancel.is_none());
    assert_eq!(one.go.w, right.x + right.w - left.x);
    assert_eq!(one.go.x, left.x);
    assert_eq!(two.cancel.unwrap(), left);
    assert_eq!(two.go, right);
    assert_eq!(two.hit(left.x + 2.0, left.y + 2.0), Some(AlertHit::Cancel));
    assert_eq!(two.hit(right.x + 2.0, right.y + 2.0), Some(AlertHit::Go));
    assert_eq!(two.hit(two.panel.x + 3.0, two.panel.y + 3.0), Some(AlertHit::Inside));
    assert_eq!(two.hit(two.panel.x - 1.0, two.panel.y + 3.0), None);
    assert_eq!(one.hit(left.x + 2.0, left.y + 2.0), Some(AlertHit::Go));
}

#[test]
fn alert_lines_cap_at_four() {
    let s = phone();
    let long = "word ".repeat(100);
    let l = alert_layout(&Alert { title: "T", message: &long, cancel: None, go: "OK", danger: true }, &s);
    assert_eq!(l.lines, 4);
    let short = alert_layout(&Alert { title: "T", message: "Short.", cancel: None, go: "OK", danger: false }, &s);
    assert_eq!(short.lines, 1);
    assert!(l.panel.h > short.panel.h);
}

fn entry<'a>(message: &'a str) -> TextEntry<'a> {
    TextEntry { title: "Rename", message, text: "Blue folder", hint: "Name", error: false, cancel: "Cancel", go: "OK" }
}

#[test]
fn text_dialog_rises_above_the_keyboard() {
    for size in [Size::Phone, Size::Unfolded] {
        let mut s = samples::setup(0, size).screen;
        let d = s.d;
        let before = text_entry_layout(&entry("Give it a new name."), &s);
        s.keyboard_h = 300.0 * d;
        let t = text_entry_layout(&entry("Give it a new name."), &s);
        assert!(t.panel.y + t.panel.h <= s.h - 300.0 * d - 8.0 * d + 0.01, "{size:?}: {:?}", t.panel);
        for r in [t.field, t.cancel, t.ok] {
            assert!(r.y >= 0.0 && r.y + r.h <= s.h - s.keyboard_h, "{size:?}: {r:?}");
        }
        assert!(t.panel.y >= s.top_ins, "{size:?}: under the status bar");
        assert!(t.panel.y <= before.panel.y + 0.01, "it only rises");
        assert_eq!(text_entry_hit(&t, t.field.x + 3.0, t.field.y + 3.0), Some(TextHit::Field));
        assert_eq!(text_entry_hit(&t, t.cancel.x + 3.0, t.cancel.y + 3.0), Some(TextHit::Cancel));
        assert_eq!(text_entry_hit(&t, t.ok.x + 3.0, t.ok.y + 3.0), Some(TextHit::Go));
        assert_eq!(text_entry_hit(&t, t.panel.x + 3.0, t.panel.y + 3.0), Some(TextHit::Inside));
        assert_eq!(text_entry_hit(&t, t.panel.x - 3.0, t.panel.y + 3.0), None);
    }
}

/// Holo Manga's `phone_prompt_rects` keeps 8 dp between the box and the keyboard, not 16.
#[test]
fn text_dialog_keeps_holo_mangas_eight_dp_above_the_keyboard() {
    for size in [Size::Phone, Size::Landscape, Size::Unfolded] {
        let mut s = samples::setup(0, size).screen;
        let d = s.d;
        // A keyboard tall enough that the box has to be pushed up against it: 12 dp more than it.
        let box_h = text_entry_layout(&entry("Give it a new name."), &s).panel.h;
        s.keyboard_h = s.h - (box_h + 12.0 * d);
        let t = text_entry_layout(&entry("Give it a new name."), &s);
        let foot = t.panel.y + t.panel.h;
        let want = s.h - s.keyboard_h - 8.0 * d;
        assert!((foot - want).abs() < 0.01, "{size:?}: foot {foot}, want {want}");
        assert_eq!(TEXT_DIALOG_GAP_DP, 8.0);
    }
}

#[test]
fn text_dialog_without_a_keyboard_sits_where_holo_manga_puts_it() {
    let s = phone();
    let t = text_entry_layout(&entry("Give it a new name."), &s);
    let want = gp::text_dialog_lines(s.w, s.h, 1, s.d);
    assert_eq!(t.panel, want.panel);
    let none = text_entry_layout(&entry(""), &s);
    assert!(none.panel.h < t.panel.h);
}

fn items() -> [MenuItem<'static>; 5] {
    let plain = |label| MenuItem { label, icon: Some(Icon::Line(LineIcon::Copy)), danger: false, rule_before: false };
    [
        plain("Share"),
        plain("Copy"),
        plain("Move"),
        MenuItem { rule_before: true, ..plain("Rename") },
        MenuItem { danger: true, ..plain("Delete") },
    ]
}

#[test]
fn menu_hangs_below_its_button_or_above_when_short_of_room() {
    let s = phone();
    let d = s.d;
    let its = items();
    let m = Menu { items: &its };
    let top = Rect::new(s.w - 16.0 * d - 44.0 * d, s.top_ins + 5.0 * d, 44.0 * d, 44.0 * d);
    let l = menu_layout(&m, top, 240.0 * d, &s, None);
    assert_eq!(l.menu.y, top.y + top.h + 6.0 * d, "below the button");
    assert_eq!(l.menu.x + l.menu.w, top.x + top.w, "right edges together");
    let low = Rect::new(s.w - 16.0 * d - 44.0 * d, s.h - s.bot_ins - 80.0 * d, 44.0 * d, 44.0 * d);
    let l = menu_layout(&m, low, 240.0 * d, &s, None);
    assert!(l.menu.y + l.menu.h <= low.y - 6.0 * d + 0.01, "above: {:?}", l.menu);
    assert!(l.menu.y >= s.top_ins);
    // Over a tab bar the bottom limit is the bar's top.
    let bar_top = gp::tab_bar(s.w, s.h, s.bot_ins, d).y;
    let mid = Rect::new(s.w - 60.0 * d, bar_top - 120.0 * d, 44.0 * d, 44.0 * d);
    let l = menu_layout(&m, mid, 240.0 * d, &s, Some(bar_top));
    assert!(l.menu.y + l.menu.h <= bar_top - 8.0 * d + 0.01);
}

#[test]
fn a_menu_rule_pushes_later_items_down_by_9_dp() {
    let s = phone();
    let d = s.d;
    let its = items();
    let m = Menu { items: &its };
    let anchor = Rect::new(s.w - 60.0 * d, s.top_ins + 5.0 * d, 44.0 * d, 44.0 * d);
    let l = menu_layout(&m, anchor, 240.0 * d, &s, None);
    assert_eq!(l.items.len(), 5);
    let step = |i: usize| l.items[i + 1].y - l.items[i].y;
    assert!((step(0) - 42.0 * d).abs() < 0.01);
    assert!((step(2) - (42.0 + 9.0) * d).abs() < 0.01, "the rule sits before Rename");
    assert!((step(3) - 42.0 * d).abs() < 0.01);
    assert_eq!(l.hit(l.items[3].x + 5.0, l.items[3].y + 5.0), Some(MenuHit::Item(3)));
    assert_eq!(l.hit(l.menu.x + 5.0, l.items[2].y + l.items[2].h + 2.0 * d), Some(MenuHit::Inside), "on the rule");
    assert_eq!(l.hit(l.menu.x - 2.0, l.menu.y + 5.0), None);
    assert_eq!(l.shape(), l.menu);
}

#[test]
// A sheet sits 8 dp from the window's foot, under the gesture bar, as in Holo Manga.
fn overlay_samples_lie_inside_the_screen() {
    for kind in [Kind::Sheet, Kind::Alert, Kind::TextDialog, Kind::Menu] {
        for v in 0..VARIANTS.len() {
            for size in Size::ALL {
                let s = samples::setup(v, size);
                let (f, r) = samples::frame(kind, &s);
                let sc = s.screen;
                assert!(f.w > 0.0 && f.h > 0.0 && f.x >= 0.0 && f.x + f.w <= sc.w && f.y >= sc.top_ins && f.y + f.h <= sc.h - if kind == Kind::Sheet { 0.0 } else { sc.bot_ins }, "{kind:?} {} {size:?}: {f:?}", VARIANTS[v].0);
                assert!(r > 0.0);
            }
        }
    }
}
