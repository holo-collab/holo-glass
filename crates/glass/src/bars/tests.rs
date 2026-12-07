use super::*;
use crate::glass_parts as gp;
use crate::icons::{Icon, LineIcon};
use crate::kind::Kind;
use crate::samples::{self, Size, VARIANTS};

fn phone() -> Screen {
    samples::setup(0, Size::Phone).screen
}

#[test]
fn tab_bar_hits_its_columns_and_nothing_above_it() {
    let s = phone();
    let l = tab_bar_layout(5, &s);
    let cy = l.bar.y + l.bar.h * 0.5;
    for i in 0..5 {
        let col = gp::bar_column(l.bar, i, 5, s.d);
        assert_eq!(l.hit(col.x + col.w * 0.5, cy, s.d), Some(i));
    }
    assert_eq!(l.hit(l.bar.x + l.bar.w * 0.5, l.bar.y - 1.0, s.d), None, "above the bar is the page's");
    assert_eq!(l.hit(l.bar.x + l.bar.w * 0.5, l.bar.y + l.bar.h + 1.0, s.d), None);
    assert_eq!(l.hit(l.bar.x - 1.0, cy, s.d), None);
    assert_eq!(l.top(), l.bar.y);
}

#[test]
fn a_tab_bar_sits_21_dp_from_the_sides_and_bottom_inset() {
    let s = phone();
    let d = s.d;
    let l = tab_bar_layout(5, &s);
    assert_eq!(l.bar, gp::tab_bar(s.w, s.h, s.bot_ins, d));
    assert_eq!(l.bar.x, 21.0 * d);
    assert_eq!(l.bar.x + l.bar.w, s.w - 21.0 * d);
    // 21 dp from the foot, or 6 dp above a taller gesture inset.
    assert_eq!(l.bar.y + l.bar.h, s.h - (21.0 * d).max(s.bot_ins + 6.0 * d));
    let mut tall = s;
    tall.bot_ins = 48.0 * d;
    let l = tab_bar_layout(5, &tall);
    assert_eq!(l.bar.y + l.bar.h, tall.h - 48.0 * d - 6.0 * d);
}

#[test]
fn the_message_pill_stands_12_dp_above_the_tab_bar() {
    let s = phone();
    let d = s.d;
    let bar = tab_bar_layout(5, &s);
    let (pill, action) = toast_layout(&Toast { text: "Saved to your list", action: Some("Undo") }, &s, Some(bar.top()), 150.0 * d, 40.0 * d);
    assert_eq!(pill.y + pill.h, bar.top() - 12.0 * d);
    let a = action.unwrap();
    assert!(a.x >= pill.x && a.x + a.w <= pill.x + pill.w && a.y >= pill.y && a.y + a.h <= pill.y + pill.h);
    assert_eq!(pill.x + pill.w * 0.5, s.w * 0.5, "centred");
    let (p2, a2) = toast_layout(&Toast { text: "Saved", action: None }, &s, Some(bar.top()), 80.0 * d, 0.0);
    assert!(a2.is_none());
    assert_eq!(p2.y + p2.h, bar.top() - 12.0 * d);
    // Without a bar the pill is Holo Manga's toast pill, 60 dp above the foot's inset.
    let (p3, _) = toast_layout(&Toast { text: "Saved", action: None }, &s, None, 80.0 * d, 0.0);
    assert_eq!(p3.y + p3.h, s.h - s.bot_ins - 60.0 * d);
    // A long message is kept 16 dp from the sides.
    let (p4, _) = toast_layout(&Toast { text: "x", action: None }, &s, None, 5000.0, 0.0);
    assert!(p4.x >= 16.0 * d - 0.01 && p4.x + p4.w <= s.w - 16.0 * d + 0.01);
    let t = toast_hit(&pill, action, pill.x + 2.0, pill.y + 2.0);
    assert_eq!(t, Some(ToastHit::Body));
    assert_eq!(toast_hit(&pill, action, a.x + 2.0, a.y + 2.0), Some(ToastHit::Action));
    assert_eq!(toast_hit(&pill, action, pill.x - 1.0, pill.y + 2.0), None);
}

#[test]
fn search_hits_clear_only_with_text() {
    let s = phone();
    let with = search_layout(&s, true, 0.0);
    let without = search_layout(&s, false, 0.0);
    let c = with.clear.expect("a clear box with text");
    assert!(without.clear.is_none());
    assert_eq!(with.hit(true, c.x + c.w * 0.5, c.y + c.h * 0.5), Some(SearchHit::Clear));
    let at = (c.x + c.w * 0.5, c.y + c.h * 0.5);
    assert_eq!(without.hit(true, at.0, at.1), Some(SearchHit::Field), "without text the same spot is the field");
    let f = with.field;
    assert_eq!(with.hit(true, f.x + f.w * 0.5, f.y + f.h * 0.5), Some(SearchHit::Field));
    assert_eq!(with.hit(true, with.cancel.x + 2.0, with.cancel.y + 2.0), Some(SearchHit::Cancel));
    // Closed: only the button answers.
    let b = with.button;
    assert_eq!(with.hit(false, b.x + b.w * 0.5, b.y + b.h * 0.5), Some(SearchHit::Button));
    assert_eq!(with.hit(false, f.x + f.w * 0.5, f.y + f.h * 0.5), None);
    // The open field runs side to side, 16 dp in, 44 dp high, on the header's middle.
    let d = s.d;
    assert_eq!(f.x, 16.0 * d);
    assert_eq!(f.x + f.w, s.w - 16.0 * d);
    assert_eq!(f.h, 44.0 * d);
    assert_eq!(f.y + f.h * 0.5, gp::header_cy(s.top_ins, d));
}

#[test]
fn top_bar_back_and_buttons_are_hit() {
    let s = phone();
    let icons = [Icon::Line(LineIcon::Search), Icon::Line(LineIcon::Filter), Icon::Line(LineIcon::Gear)];
    let tab = TopBar { kind: HeaderKind::Tab, title: "Glass", icons: &icons, text: None };
    let h = top_bar_layout(&tab, &s, 0.0);
    assert!(h.lead.is_none());
    assert_eq!(h.n_boxes, 3);
    assert_eq!(h.cy, gp::header_cy(s.top_ins, s.d));
    for i in 0..3 {
        let b = h.boxes[i];
        assert_eq!(top_bar_hit(&h, b.x + b.w * 0.5, b.y + b.h * 0.5), Some(TopBarHit::Button(i)));
    }
    assert_eq!(top_bar_hit(&h, 5.0, 5.0), None);
    let opened = TopBar { kind: HeaderKind::Opened, title: "Details", icons: &[], text: Some("Edit") };
    let h = top_bar_layout(&opened, &s, 60.0 * s.d);
    let back = h.lead.expect("Back");
    assert_eq!(top_bar_hit(&h, back.x + back.w * 0.5, back.y + back.h * 0.5), Some(TopBarHit::Back));
    assert_eq!(h.n_boxes, 1);
    let b = h.boxes[0];
    assert_eq!(b.w, 60.0 * s.d + 2.0 * gp::TEXT_CAPSULE_PAD_DP * s.d);
    assert_eq!(top_bar_hit(&h, b.x + 3.0, b.y + 3.0), Some(TopBarHit::Button(0)));
    assert_eq!(b.x + b.w, s.w - 16.0 * s.d, "16 dp from the right edge");
}

#[test]
fn progress_sits_centred_with_the_bar_under_the_spinner() {
    let s = phone();
    let d = s.d;
    let (spin, bar) = progress_layout(s.w * 0.5, s.h * 0.5, d);
    assert_eq!(spin.w, gp::SPINNER_LARGE_DP * d);
    assert_eq!(spin.x + spin.w * 0.5, s.w * 0.5);
    assert_eq!(bar.w, 140.0 * d);
    assert_eq!(bar.h, 4.0 * d);
    assert_eq!(bar.y, spin.y + spin.h + 20.0 * d);
    assert_eq!(bar_fill_width(&bar, 0.4), bar.w * 0.4);
    assert_eq!(bar_fill_width(&bar, 3.0), bar.w);
    assert_eq!(bar_fill_width(&bar, -1.0), 0.0);
}

#[test]
fn every_kind_has_a_frame() {
    for kind in Kind::ALL {
        for v in 0..VARIANTS.len() {
            for size in Size::ALL {
                let s = samples::setup(v, size);
                let (f, r) = samples::frame(kind, &s);
                let sc = s.screen;
                let foot = if kind == Kind::Sheet { 0.0 } else { sc.bot_ins };
                assert!(f.w > 0.0 && f.h > 0.0 && f.x >= 0.0 && f.x + f.w <= sc.w && f.y >= sc.top_ins && f.y + f.h <= sc.h - foot, "{kind:?} {} {size:?}: {f:?}", VARIANTS[v].0);
                assert!(r > 0.0 && r <= f.w.min(f.h) * 0.5 + 0.01, "{kind:?} {size:?} radius {r} in {f:?}");
            }
        }
    }
}
