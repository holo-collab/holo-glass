use super::*;
use crate::samples::{self, Size, VARIANTS};
use crate::kind::Kind;
use crate::ui_parts::button_h_dp;

#[test]
fn a_capsule_hits_each_button_and_not_its_end_padding() {
    let c = capsule(400.0, 100.0, 3, 2.0);
    assert_eq!(c.rect.w, 272.0);
    assert_eq!(c.hit(c.rect.x + 1.0, 100.0), None);
    let b = c.boxes[2];
    assert_eq!(c.hit(b.x + b.w * 0.5, b.y + b.h * 0.5), Some(2));
}

#[test]
fn a_button_keeps_its_height_and_grows_with_its_words() {
    let t = samples::setup(0, Size::Phone).theme;
    for size in [ButtonSize::Row, ButtonSize::Standard, ButtonSize::Main] {
        let b = Button { label: "Go", kind: ButtonKind::Primary, danger: false, size };
        let r = button_rect(&b, 700.0, 300.0, 100.0, &t, 2.0);
        assert_eq!(r.h, button_h_dp(size, true) * 2.0);
        let wider = button_rect(&b, 700.0, 300.0, 140.0, &t, 2.0);
        assert_eq!(wider.w, r.w + 40.0);
        assert_eq!(r.x + r.w, 700.0);
        assert_eq!(r.y + r.h * 0.5, 300.0);
    }
    let classic = samples::setup(3, Size::Phone).theme;
    let b = Button { label: "Go", kind: ButtonKind::Primary, danger: false, size: ButtonSize::Main };
    // Holo Manga sizes a button by its palette being round, and Classic's desk palette is round too:
    // Classic keeps Modern's heights (it draws them square), as every layout of Classic does.
    assert_eq!(button_rect(&b, 700.0, 300.0, 100.0, &classic, 2.0).h, button_h_dp(ButtonSize::Main, true) * 2.0);
}

#[test]
fn switch_rect_is_64_by_28_dp() {
    assert_eq!(switch_rect(700.0, 200.0, 2.0), Rect::new(572.0, 172.0, 128.0, 56.0));
    assert_eq!(tick_rect(100.0, 100.0, 2.0), Rect::new(76.0, 76.0, 48.0, 48.0));
}

#[test]
fn chip_row_hits_by_chip_and_follows_its_scroll() {
    let ws = [60.0, 80.0, 70.0];
    let row = chip_row(32.0, 200.0, 700.0, &ws, 0.0, 2.0);
    assert_eq!(row.rects.len(), 3);
    assert_eq!(row.rects[1].x, row.rects[0].x + row.rects[0].w + 16.0);
    let moved = chip_row(32.0, 200.0, 700.0, &ws, 50.0, 2.0);
    for (a, b) in row.rects.iter().zip(&moved.rects) {
        assert_eq!(b.x, a.x - 50.0);
    }
    let c = row.rects[1];
    assert_eq!(row.hit(c.x + c.w * 0.5, c.y + c.h * 0.5), Some(1));
    assert_eq!(row.hit(c.x - 8.0, c.y + c.h * 0.5), None);
    assert!(!row.fade);
    assert!(chip_row(32.0, 200.0, 300.0, &ws, 0.0, 2.0).fade);
}

#[test]
fn segmented_hits_its_three_parts() {
    let s = segmented(40.0, 100.0, 600.0, 3, 2.0);
    for i in 0..3 {
        let t = s.taps[i];
        assert_eq!(s.hit(t.x + t.w * 0.5, t.y + t.h * 0.5), Some(i));
    }
    assert_eq!(s.hit(10.0, 110.0), None);
}

#[test]
fn slider_value_follows_the_finger_and_clamps() {
    let t = Rect::new(100.0, 50.0, 400.0, 88.0);
    assert_eq!(slider_value_at(t, t.x, false), 0.0);
    assert_eq!(slider_value_at(t, t.x + t.w, false), 1.0);
    assert_eq!(slider_value_at(t, t.x + t.w + 90.0, false), 1.0);
    assert_eq!(slider_value_at(t, t.x - 90.0, false), 0.0);
    assert_eq!(slider_value_at(t, t.x + 100.0, false), 0.25);
    assert_eq!(slider_value_at(t, t.x + 100.0, true), 0.75);
}

#[test]
fn control_samples_lie_inside_the_screen() {
    for kind in [Kind::Button, Kind::Switch, Kind::Chips, Kind::Segmented, Kind::Slider] {
        for v in 0..VARIANTS.len() {
            for size in Size::ALL {
                let s = samples::setup(v, size);
                let (f, r) = samples::frame(kind, &s);
                let sc = s.screen;
                let ok = f.w > 0.0 && f.h > 0.0 && f.x >= 0.0 && f.x + f.w <= sc.w && f.y >= sc.top_ins && f.y + f.h <= sc.h - sc.bot_ins;
                assert!(ok, "{kind:?} {} {size:?}: {f:?}", VARIANTS[v].0);
                assert!(r >= 0.0 && r <= f.h.min(f.w) * 0.5 + 0.01, "{kind:?} radius {r}");
            }
        }
    }
}
