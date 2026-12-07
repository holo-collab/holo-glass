use super::*;
use crate::glass_parts as gp;
use crate::kind::Kind;
use crate::samples::{self, Size, VARIANTS};

fn rows() -> [Row<'static>; 3] {
    [
        Row { title: "One", desc: "", lead: Lead::Icon(Icon::Line(crate::icons::LineIcon::Gear)), end: End::Chevron },
        Row { title: "Two", desc: "", lead: Lead::None, end: End::Switch(true) },
        Row { title: "Three", desc: "two lines of words", lead: Lead::None, end: End::Button("Go") },
    ]
}

#[test]
fn a_card_stacks_its_rows_and_hits_row_and_end_apart() {
    let rs = rows();
    let card = Card { label: Some("General"), rows: &rs, note: Some("A note.") };
    let l = card_layout(&card, 0.0, 100.0, 780.0, &[0, 0, 2], &[], 2.0);
    assert_eq!(l.rows.len(), 3);
    for w in l.rows.windows(2) {
        assert_eq!(w[0].0.y + w[0].0.h, w[1].0.y, "rows are contiguous");
    }
    assert_eq!(l.rows[0].0.y, l.card.y);
    assert_eq!(l.rows[2].0.y + l.rows[2].0.h, l.card.y + l.card.h);
    let end = l.rows[1].1.end.unwrap();
    assert_eq!(l.hit(end.x + end.w * 0.5, end.y + end.h * 0.5), Some(RowHit::End(1)));
    let r = l.rows[1].0;
    assert_eq!(l.hit(r.x + 40.0, r.y + r.h * 0.5), Some(RowHit::Row(1)));
    // A chevron's box is not an End of its own: the whole row is the tap.
    let chev = l.rows[0].1.end.unwrap();
    assert_eq!(l.hit(chev.x + chev.w * 0.5, chev.y + chev.h * 0.5), Some(RowHit::Row(0)));
    assert_eq!(l.hit(1.0, 1.0), None);
    assert!(l.label.is_some() && l.note.is_some());
    assert!(l.bottom() > l.card.y + l.card.h, "the note lies under the card");
}

#[test]
fn a_one_line_row_is_56_dp_and_a_described_row_grows() {
    let rs = rows();
    let card = Card { label: None, rows: &rs, note: None };
    let l = card_layout(&card, 0.0, 100.0, 780.0, &[0, 0, 2], &[], 2.0);
    assert_eq!(l.rows[0].0.h, gp::ROW_MIN_ONE_DP * 2.0);
    assert_eq!(l.rows[2].0.h, gp::row_min_dp(2) * 2.0);
    assert!(l.rows[2].0.h > l.rows[0].0.h);
    assert_eq!(l.bottom(), l.card.y + l.card.h);
}

fn lines(i: usize) -> ListLine<'static> {
    ListLine { name: "Item", sub: "", current: i == 3, dim: false, marked: false, heading: false, wrap: false }
}

fn list(n: usize) -> List<'static> {
    List { title: "Items", count: "40 items", rows: n, line: &lines, scroll: 0.0 }
}

fn phone() -> Screen {
    samples::setup(0, Size::Phone).screen
}

#[test]
fn list_rows_hit_by_place_after_scrolling() {
    let s = phone();
    let l = list_layout(&list(40), ListPlace::Sheet, &s);
    let y = l.frame.list.y + 4.0;
    let x = l.frame.panel.x + 100.0;
    assert_eq!(l.hit(x, y, 0.0), Some(ListHit::Row(0)));
    assert_eq!(l.hit(x, y, l.row_h), Some(ListHit::Row(1)));
    assert_eq!(l.hit(1.0, y, 0.0), None, "outside the panel");
    assert!(l.max_scroll > 0.0);
}

#[test]
fn the_list_close_button_is_hit_in_a_sheet() {
    let s = phone();
    let l = list_layout(&list(40), ListPlace::Sheet, &s);
    let c = l.frame.bar.unwrap().close;
    assert_eq!(l.hit(c.x + c.w * 0.5, c.y + c.h * 0.5, 0.0), Some(ListHit::Close));
    // The header's title is on the panel but on no row.
    let bar = l.frame.bar.unwrap();
    assert_eq!(l.hit(bar.title_x + 10.0, bar.cy, 0.0), Some(ListHit::Empty));
    // Scrolled past the end, the room under the last row is empty too.
    let short = list_layout(&list(2), ListPlace::Sheet, &s);
    let y = short.frame.list.y + short.row_h * 0.5;
    assert_eq!(short.hit(short.frame.panel.x + 100.0, y, short.row_h * 3.0), Some(ListHit::Empty));
}

#[test]
fn visible_rows_include_the_ones_cut_by_the_edge() {
    let s = phone();
    let l = list_layout(&list(40), ListPlace::Sheet, &s);
    let h = l.frame.list.h;
    let v = l.visible(40, 0.0);
    assert_eq!(v.start, 0);
    assert_eq!(v.end, (h / l.row_h).ceil() as usize);
    let half = l.visible(40, l.row_h * 0.5);
    assert_eq!(half.start, 0, "a row cut at the top still shows");
    assert_eq!(l.visible(40, l.row_h * 100.0).end, 40);
    assert!(l.visible(40, l.row_h * 100.0).is_empty());
}

#[test]
fn a_hung_list_stands_under_its_anchor_and_inside_the_screen() {
    let s = samples::setup(0, Size::Unfolded).screen;
    let anchor = holo_glass_draw::Rect::new(s.w - 200.0, s.top_ins + 20.0, 90.0, 70.0);
    let l = list_layout(&list(40), ListPlace::Hung { anchor }, &s);
    let p = l.frame.panel;
    assert_eq!(p.y, anchor.y + anchor.h + gp::HANG_GAP_DP * s.d);
    assert_eq!(p.y + p.h, s.h - s.bot_ins - gp::HANG_EDGE_DP * s.d);
    assert!(p.x >= 0.0 && p.x + p.w <= s.w);
    assert!(l.frame.bar.is_none());
}

#[test]
fn list_samples_lie_inside_the_screen() {
    for kind in [Kind::Rows, Kind::List] {
        for v in 0..VARIANTS.len() {
            for size in Size::ALL {
                let s = samples::setup(v, size);
                let (f, r) = samples::frame(kind, &s);
                let sc = s.screen;
                let ok = f.w > 0.0 && f.h > 0.0 && f.x >= 0.0 && f.x + f.w <= sc.w && f.y >= sc.top_ins && f.y + f.h <= sc.h - sc.bot_ins;
                assert!(ok, "{kind:?} {} {size:?}: {f:?}", VARIANTS[v].0);
                assert!(r > 0.0);
            }
        }
    }
}

/// Holo Manga sizes a row's button as the measured word (at most 84 dp) plus 32 dp, and the tap
/// box and the drawn box are that one rectangle: the caller measures, layout uses the number.
#[test]
fn a_row_button_is_the_measured_word_plus_32_dp_and_its_tap_box_is_the_drawn_box() {
    let rs = rows();
    let card = Card { label: None, rows: &rs, note: None };
    let d = 2.0;
    for measured in [40.0f32, 100.0, 300.0] {
        let l = card_layout(&card, 0.0, 100.0, 780.0, &[0, 0, 2], &[0.0, 0.0, measured], d);
        let b = l.rows[2].1.end.unwrap();
        assert_eq!(b.w, measured.min(84.0 * d) + 32.0 * d, "measured {measured}");
        let (my, edge) = (b.y + b.h * 0.5, b.x);
        assert_eq!(l.hit(edge + 1.0, my), Some(RowHit::End(2)), "just inside the drawn box");
        assert_eq!(l.hit(edge - 1.0, my), Some(RowHit::Row(2)), "just outside it");
    }
}

/// Before anything is measured Holo Manga guesses a little wide (a letter is 0.7 of the 15 dp
/// text size, at most 84 dp); the kit keeps the same guess.
#[test]
fn a_row_button_not_yet_measured_is_guessed_like_holo_manga() {
    let rs = rows();
    let card = Card { label: None, rows: &rs, note: None };
    let d = 2.0;
    let l = card_layout(&card, 0.0, 100.0, 780.0, &[0, 0, 2], &[], d);
    let b = l.rows[2].1.end.unwrap();
    assert_eq!(b.w, ("Go".chars().count() as f32 * 15.0 * 0.7).min(84.0) * d + 32.0 * d);
}
