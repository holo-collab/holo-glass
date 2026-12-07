//! One measuring test for every piece, in every look: each is drawn at rest by the sample code and
//! what it drew is measured against the shared rules (ported from Holo Manga's
//! `panel_spacing_tests.rs`):
//!  - the frame stands whole inside the screen less its insets, and every word stands inside it;
//!  - nothing is drawn into the frame's corner curve;
//!  - the words of a panel stand at least 16 dp (the corner gap, measured as 15) from its sides,
//!    top and foot;
//!  - a list's heading and its row words share one left edge; no band inside it is emptier than
//!    the gap between two rows, at three scroll positions; dividers run from the words to 16 dp
//!    short of the side; the highlight is inset the same on all four sides, no divider beside it.
//! `HG_TABLE=/path/file.txt` writes every measure as a table (kind, variant, size, measure, value,
//! verdict). A failure that is known and listed in `KNOWN` is reported, not hidden.

use crate::kind::Kind;
use crate::motion::{Channel, Motion};
use crate::samples::{self, SampleSetup, Size, Words, VARIANTS};
use crate::test_gpu::{require_gpu, shot};
use holo_glass_draw::batch::{Instance, GLASS_MARK, KIND_GLASS, KIND_GLYPH, KIND_SHAPE};
use holo_glass_draw::Rect;
use holo_glass_platform::render::{needs_backdrop, Renderer};
use holo_glass_platform::Gl;

/// The ink of a short line of words (no tails below the line): the least a one-line row (or a
/// heading) can fill; two such neighbours are a row less this apart.
const ONE_LINE_INK_DP: f32 = 10.0;

/// Failures that are known, measured and left for the lead to decide: (kind, measure).
const KNOWN: &[(Kind, &str)] = &[];

/// The channel a piece opens on, if it opens.
fn channel_of(kind: Kind) -> Option<Channel> {
    match kind {
        Kind::List | Kind::Sheet | Kind::Alert | Kind::TextDialog => Some(Channel::Sheet),
        Kind::Menu => Some(Channel::Menu),
        Kind::Toast => Some(Channel::Toast),
        Kind::SearchField => Some(Channel::Search),
        Kind::TabBar => Some(Channel::TabX),
        _ => None,
    }
}

/// Where the channel is aimed when a piece is open (the tab mark on its last tab).
fn open_goal(ch: Channel) -> f32 {
    if ch == Channel::TabX { 4.0 } else { 1.0 }
}

fn is_list(kind: Kind) -> bool {
    kind == Kind::List
}

fn motion_for(s: &SampleSetup) -> Motion {
    let mut m = Motion::new();
    m.frozen = true;
    m.set_theme(&s.theme);
    m
}

fn blank() -> samples::Drawn {
    samples::Drawn { kind: Kind::Button, frame: Rect::default(), radius: 0.0, list: None, heading_x: None, rows_x: None, highlight_row: None }
}

struct Rest {
    drawn: samples::Drawn,
    /// Every instance of the picture, and those the piece added to the backdrop.
    all: Vec<Instance>,
    new: Vec<Instance>,
}

/// Draws `kind` at rest: opened (its channel aimed and 3 s passed), settled, then drawn.
fn rest(gl: &Gl, r: &mut Renderer, setup: SampleSetup, kind: Kind, words: Words, scroll: f32) -> Rest {
    let mut m = motion_for(&setup);
    // The first sight places whatever sits at rest (the tab mark, the knobs).
    shot(gl, r, &setup, &mut m, |ui| samples::draw(ui, kind, scroll, words));
    if let Some(ch) = channel_of(kind) {
        m.aim(ch, open_goal(ch));
    }
    m.advance(3000.0);
    let (_, all, drawn) = shot(gl, r, &setup, &mut m, |ui| samples::draw(ui, kind, scroll, words));
    let (_, before, _) = shot(gl, r, &setup, &mut motion_for(&setup), |ui| {
        samples::draw_backdrop(ui, kind);
        blank()
    });
    let new = all.iter().filter(|i| !before.contains(i)).copied().collect();
    Rest { drawn, all, new }
}

fn seen(i: &Instance) -> bool {
    i.color[3] > 0.0 && i.rect[2] > 0.0 && i.rect[3] > 0.0
}

fn inside(i: &Instance, panel: Rect) -> bool {
    i.rect[0] >= panel.x - 0.5 && i.rect[1] >= panel.y - 0.5 && i.rect[0] + i.rect[2] <= panel.x + panel.w + 0.5 && i.rect[1] + i.rect[3] <= panel.y + panel.h + 0.5
}

fn glyphs(new: &[Instance]) -> Vec<&Instance> {
    new.iter().filter(|i| i.params[3] == KIND_GLYPH && seen(i)).collect()
}

/// A rounded corner's distance rule: the farthest point of `r` toward each frame corner must be
/// inside the frame's curve (radius `rad`).
fn into_the_curve(r: Rect, shape_r: f32, panel: Rect, rad: f32) -> Option<String> {
    if rad <= 0.0 {
        return None;
    }
    let corners = [(panel.x, panel.y, 1.0, 1.0), (panel.x + panel.w, panel.y, -1.0, 1.0), (panel.x, panel.y + panel.h, 1.0, -1.0), (panel.x + panel.w, panel.y + panel.h, -1.0, -1.0)];
    for (cx, cy, sx, sy) in corners {
        let (ax, ay) = (cx + sx * rad, cy + sy * rad);
        let (rx, ry) = (if sx > 0.0 { r.x } else { r.x + r.w }, if sy > 0.0 { r.y } else { r.y + r.h });
        let sr = shape_r.min(r.w * 0.5).min(r.h * 0.5);
        let (bx, by) = (rx + sx * sr, ry + sy * sr);
        if (bx - cx) * sx > rad && (by - cy) * sy > rad {
            continue;
        }
        if (rx - cx) * sx > rad || (ry - cy) * sy > rad {
            continue;
        }
        let dist = ((bx - ax).powi(2) + (by - ay).powi(2)).sqrt() + sr;
        let limit = if (bx - cx) * sx >= rad || (by - cy) * sy >= rad { f32::MAX } else { rad };
        if dist > limit + 0.5 {
            return Some(format!("reaches {dist:.1} px from the curve's centre, curve {rad:.1} px"));
        }
    }
    None
}

/// The longest empty stretch, top to bottom, inside `list` (its own edges count), in dp.
fn longest_blank(g: &[&Instance], list: Rect, d: f32) -> f32 {
    let mut spans: Vec<(f32, f32)> = g.iter().filter(|i| i.rect[1] < list.y + list.h && i.rect[1] + i.rect[3] > list.y).map(|i| (i.rect[1].max(list.y), (i.rect[1] + i.rect[3]).min(list.y + list.h))).collect();
    spans.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let (mut at, mut worst) = (list.y, 0.0f32);
    for (a, b) in spans {
        worst = worst.max(a - at);
        at = at.max(b);
    }
    worst = worst.max(list.y + list.h - at);
    worst / d
}

struct Table {
    rows: Vec<String>,
    failures: Vec<String>,
}

impl Table {
    #[allow(clippy::too_many_arguments)]
    fn put(&mut self, kind: Kind, variant: &str, size: &str, measure: &str, value: String, ok: bool) {
        let known = KNOWN.iter().any(|(k, m)| *k == kind && *m == measure);
        let verdict = if ok { "pass" } else if known { "FAIL (known)" } else { "FAIL" };
        self.rows.push(format!("{} | {variant} | {size} | {measure} | {value} | {verdict}", kind.name()));
        if !ok && !known {
            self.failures.push(format!("{} {variant} {size}: {measure}: {value}", kind.name()));
        }
    }
}

/// Where a piece's words may stand. The piece's frame, except where Holo Manga's design puts words
/// outside the frame shape on purpose: a card's label above it and note under it, and the chip row,
/// which runs on under the screen's right edge and fades there (its words are cut by the screen).
fn room_for(kind: Kind, setup: &SampleSetup, frame: Rect) -> Rect {
    match kind {
        Kind::Rows => {
            let l = samples::rows_parts(setup);
            // The label's own box is as wide as the page less 32 dp from its left (Holo Manga's
            // `card_layout`), so a long label is cut at that box, past the card's right edge.
            let top = l.label.map_or(frame.y, |r| r.y.min(frame.y));
            let right = l.label.map_or(frame.x + frame.w, |r| (r.x + r.w).max(frame.x + frame.w));
            Rect::new(frame.x, top, right - frame.x, l.bottom() - top)
        }
        Kind::Chips => Rect::new(frame.x, frame.y, setup.screen.w * 2.0, frame.h),
        _ => frame,
    }
}

/// How far down a piece may reach: the screen less the bottom inset. A sheet is lifted above the
/// inset only when it is bigger than the gesture strip (`SHEET_LIFT_ABOVE_DP`), as in Holo Manga.
fn room_foot(kind: Kind, setup: &SampleSetup) -> f32 {
    let scr = setup.screen;
    if kind == Kind::Sheet && scr.bot_ins <= crate::overlays::SHEET_LIFT_ABOVE_DP * scr.d { scr.h } else { scr.h - scr.bot_ins }
}

fn size_name(size: Size) -> &'static str {
    match size {
        Size::Phone => "phone",
        Size::Landscape => "landscape",
        Size::Unfolded => "unfolded",
    }
}

/// The pieces whose frame is one rounded shape the others sit in (a corner curve exists).
fn has_one_curve(kind: Kind) -> bool {
    matches!(kind, Kind::Segmented | Kind::Rows | Kind::List | Kind::Sheet | Kind::Alert | Kind::TextDialog | Kind::Menu | Kind::TabBar | Kind::SearchField | Kind::Toast)
}

#[test]
fn every_piece_keeps_the_shared_rules() {
    let (gl, mut r) = require_gpu();
    let mut t = Table { rows: Vec::new(), failures: Vec::new() };
    for kind in Kind::ALL {
        for (vi, &(vname, look, ..)) in VARIANTS.iter().enumerate() {
            for size in Size::ALL {
                if !is_list(kind) && size != Size::Phone {
                    continue;
                }
                let sname = size_name(size);
                let setup = samples::setup(vi, size);
                let d = setup.screen.d;
                let scr = setup.screen;
                let positions: &[f32] = if is_list(kind) { &[0.0, 0.5, 1.0] } else { &[0.0] };
                for (pi, &frac) in positions.iter().enumerate() {
                    let rs = rest(&gl, &mut r, setup, kind, Words::Normal, frac);
                    let (frame, radius) = (rs.drawn.frame, if look == crate::theme::Look::Classic { 0.0 } else { rs.drawn.radius });
                    let tag = if is_list(kind) { format!(" @scroll {frac}") } else { String::new() };
                    let g = glyphs(&rs.new);
                    if pi == 0 {
                        // The frame stands whole inside the screen less its insets.
                        let whole = frame.x >= -0.5 && frame.x + frame.w <= scr.w + 0.5 && frame.y >= scr.top_ins - 0.5 && frame.y + frame.h <= room_foot(kind, &setup) + 0.5;
                        t.put(kind, vname, sname, "frame whole inside the screen less insets", format!("{frame:?}, room {:.0}..{:.0} high", scr.top_ins, room_foot(kind, &setup)), whole);
                        // Every word stands inside the frame.
                        let room = room_for(kind, &setup, frame);
                        let cut = g.iter().filter(|i| !inside(i, room)).count();
                        t.put(kind, vname, sname, "every word inside the frame", format!("{} of {} outside", cut, g.len()), cut == 0);
                        if has_one_curve(kind) {
                            let bad = rs.new.iter().filter(|i| seen(i) && inside(i, frame) && (i.rect[2] * i.rect[3]) < frame.w * frame.h * 0.8).find_map(|i| {
                                let rad = if i.params[3] == KIND_SHAPE { i.params[0] } else { 0.0 };
                                into_the_curve(Rect::new(i.rect[0], i.rect[1], i.rect[2], i.rect[3]), rad, frame, radius)
                            });
                            t.put(kind, vname, sname, "nothing in the corner curve", bad.clone().unwrap_or_else(|| "clear".into()), bad.is_none());
                        }
                        if kind.is_modal() && !g.is_empty() {
                            let left = g.iter().map(|i| i.rect[0]).fold(f32::MAX, f32::min) - frame.x;
                            let right = frame.x + frame.w - g.iter().map(|i| i.rect[0] + i.rect[2]).fold(f32::MIN, f32::max);
                            let top = g.iter().map(|i| i.rect[1]).fold(f32::MAX, f32::min) - frame.y;
                            let foot = frame.y + frame.h - g.iter().map(|i| i.rect[1] + i.rect[3]).fold(f32::MIN, f32::max);
                            for (name, v) in [("words from the left edge", left), ("words from the right edge", right), ("words from the top edge", top), ("words from the foot", foot)] {
                                t.put(kind, vname, sname, name, format!("{:.1} dp (rule 15+)", v / d), v / d >= 15.0);
                            }
                        }
                    }
                    if !is_list(kind) {
                        continue;
                    }
                    let parts = samples::list_parts(&setup);
                    let (list, row_h, panel) = (parts.frame.list, parts.row_h, parts.frame.panel);
                    let scroll = frac * parts.max_scroll;
                    let in_list: Vec<&Instance> = g.iter().copied().filter(|i| inside(i, list)).collect();
                    let band = longest_blank(&in_list, list, d);
                    let allowed = row_h / d - ONE_LINE_INK_DP;
                    t.put(kind, vname, sname, &format!("blank band in the list{tag}"), format!("{band:.1} dp (rule {allowed:.0} or less)"), band <= allowed);
                    let rows_x = rs.drawn.rows_x.expect("the list says where its rows' words start");
                    let divs: Vec<&Instance> = rs.new.iter().filter(|i| i.params[3] == KIND_SHAPE && seen(i) && i.rect[3] <= 2.0 * d && i.rect[2] > 100.0 * d && inside(i, list)).collect();
                    if pi == 0 {
                        // The heading's words and the rows' words, measured from the ink of what was
                        // drawn (the heading row is at index 1 of the sample; at scroll 0 it is whole).
                        let heading_x = rs.drawn.heading_x.expect("the list says where its heading starts");
                        let first_head = samples::values::LIST_HEADINGS[0];
                        let hrow = Rect::new(list.x, list.y + first_head as f32 * row_h - scroll, list.w, row_h);
                        let row_ink = |row: Rect| in_list.iter().filter(|i| i.rect[1] >= row.y - 0.5 && i.rect[1] + i.rect[3] <= row.y + row.h + 0.5).map(|i| i.rect[0]).fold(f32::MAX, f32::min);
                        let head_ink = row_ink(hrow);
                        let plain_ink = row_ink(Rect::new(list.x, list.y + (first_head + 1) as f32 * row_h - scroll, list.w, row_h));
                        t.put(kind, vname, sname, "heading and row words share a left edge (layout)", format!("{:.1} dp apart", (heading_x - rows_x).abs() / d), (heading_x - rows_x).abs() / d <= 1.5);
                        t.put(kind, vname, sname, "heading and row words share a left edge (ink)", format!("{:.1} dp apart", (head_ink - plain_ink).abs() / d), (head_ink - plain_ink).abs() / d <= 2.0);
                    }
                    // Section heading rows: words centred, no divider in or beside them.
                    for &hi in samples::values::LIST_HEADINGS.iter() {
                        let row = Rect::new(list.x, list.y + hi as f32 * row_h - scroll, list.w, row_h);
                        if row.y < list.y - 0.5 || row.y + row.h > list.y + list.h + 0.5 {
                            continue;
                        }
                        let words: Vec<&&Instance> = in_list.iter().filter(|i| i.rect[1] >= row.y && i.rect[1] + i.rect[3] <= row.y + row.h).collect();
                        if words.is_empty() {
                            t.put(kind, vname, sname, &format!("heading row words{tag}"), "none drawn".into(), false);
                            continue;
                        }
                        let (top, foot) = (words.iter().map(|i| i.rect[1]).fold(f32::MAX, f32::min), words.iter().map(|i| i.rect[1] + i.rect[3]).fold(f32::MIN, f32::max));
                        let off = ((top + foot) * 0.5 - (row.y + row.h * 0.5)).abs() / d;
                        t.put(kind, vname, sname, &format!("heading row words centred in the row{tag}"), format!("{off:.1} dp off centre"), off <= 3.0);
                        let div = divs.iter().any(|i| i.rect[1] >= row.y - 1.5 * d && i.rect[1] <= row.y + row.h + 1.5 * d);
                        t.put(kind, vname, sname, &format!("no divider in or beside a heading row{tag}"), if div { "one is drawn".into() } else { "none".into() }, !div);
                    }
                    if !divs.is_empty() {
                        let right_ok = divs.iter().all(|i| ((panel.x + panel.w - 16.0 * d) - (i.rect[0] + i.rect[2])).abs() <= 1.0);
                        let left_ok = divs.iter().all(|i| (i.rect[0] - rows_x).abs() <= 2.0 * d);
                        t.put(kind, vname, sname, &format!("dividers run from the words to 16 dp short of the side{tag}"), format!("{} dividers", divs.len()), right_ok && left_ok);
                    }
                    // The highlight of the open row, inset the same on all four sides.
                    let cur = Rect::new(list.x, list.y + samples::values::LIST_CURRENT as f32 * row_h - scroll, list.w, row_h);
                    if cur.y >= list.y - 0.5 && cur.y + cur.h <= list.y + list.h + 0.5 {
                        let hl = rs.new.iter().find(|i| i.params[3] == KIND_SHAPE && seen(i) && i.rect[2] > panel.w * 0.8 && i.rect[3] > 30.0 * d && i.rect[3] < row_h * 1.01 && (i.rect[1] - cur.y).abs() < row_h * 0.5);
                        match hl {
                            Some(h) => {
                                let ins = [h.rect[0] - cur.x, cur.x + cur.w - (h.rect[0] + h.rect[2]), h.rect[1] - cur.y, cur.y + cur.h - (h.rect[1] + h.rect[3])];
                                let eq = ins.iter().all(|v| (v - ins[0]).abs() <= 0.75 * d.max(1.0));
                                t.put(kind, vname, sname, &format!("highlight inset equal on four sides{tag}"), format!("{:?} dp", ins.map(|v| (v / d * 10.0).round() / 10.0)), eq);
                                let near = divs.iter().any(|i| (i.rect[1] - cur.y).abs() < 1.5 * d || (i.rect[1] - (cur.y + cur.h)).abs() < 1.5 * d);
                                t.put(kind, vname, sname, &format!("no divider beside the highlight{tag}"), if near { "one is drawn".into() } else { "none".into() }, !near);
                            }
                            None => t.put(kind, vname, sname, &format!("highlight inset equal on four sides{tag}"), "no highlight found".into(), false),
                        }
                    }
                }
            }
        }
    }
    if let Ok(path) = std::env::var("HG_TABLE") {
        std::fs::write(path, t.rows.join("\n")).unwrap();
    }
    assert!(t.failures.is_empty(), "{} measures fail:\n{}", t.failures.len(), t.failures.join("\n"));
}

#[test]
fn long_words_stay_inside_every_piece() {
    let (gl, mut r) = require_gpu();
    let mut failures = Vec::new();
    for kind in Kind::ALL {
        for (vi, &(vname, ..)) in VARIANTS.iter().enumerate() {
            let setup = samples::setup(vi, Size::Phone);
            let rs = rest(&gl, &mut r, setup, kind, Words::Long, 0.0);
            let g = glyphs(&rs.new);
            let room = room_for(kind, &setup, rs.drawn.frame);
            let cut: Vec<&&Instance> = g.iter().filter(|i| !inside(i, room)).collect();
            if let Some(i) = cut.first() {
                failures.push(format!("{} {vname}: {} of {} words outside the frame {:?}, first at {:?}", kind.name(), cut.len(), g.len(), rs.drawn.frame, i.rect));
            }
            if g.is_empty() && kind != Kind::Switch && kind != Kind::Slider && kind != Kind::Progress {
                failures.push(format!("{} {vname}: no words drawn", kind.name()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Draws twice after the piece is settled and says whether the lists matched and nothing moves.
fn settled_twice(gl: &Gl, r: &mut Renderer, setup: SampleSetup, kind: Kind) -> (Vec<Instance>, Vec<Instance>, bool, bool) {
    let mut m = motion_for(&setup);
    shot(gl, r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
    if let Some(ch) = channel_of(kind) {
        m.aim(ch, open_goal(ch));
    }
    m.advance(3000.0);
    let (_, a, _) = shot(gl, r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
    let moving_a = m.moving();
    m.advance(16.0);
    let (_, b, _) = shot(gl, r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
    (a, b, moving_a, m.moving())
}

#[test]
fn at_rest_two_frames_draw_the_same() {
    let (gl, mut r) = require_gpu();
    let mut failures = Vec::new();
    for kind in Kind::ALL {
        for (vi, &(vname, ..)) in VARIANTS.iter().enumerate() {
            let (a, b, ..) = settled_twice(&gl, &mut r, samples::setup(vi, Size::Phone), kind);
            if a != b {
                let first = a.iter().zip(b.iter()).position(|(x, y)| x != y);
                failures.push(format!("{} {vname}: two frames differ ({} vs {} instances, first difference at {first:?})", kind.name(), a.len(), b.len()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn nothing_moves_after_any_piece_settles() {
    let (gl, mut r) = require_gpu();
    let mut failures = Vec::new();
    for kind in Kind::ALL {
        for (vi, &(vname, ..)) in VARIANTS.iter().enumerate() {
            let (_, _, moving_a, moving_b) = settled_twice(&gl, &mut r, samples::setup(vi, Size::Phone), kind);
            // The spinner is the one thing that keeps drawing: the progress sample shows one.
            if kind == Kind::Progress {
                if !(moving_a && moving_b) {
                    failures.push(format!("progress {vname}: its spinner should ask for frames"));
                }
                continue;
            }
            if moving_a || moving_b {
                failures.push(format!("{} {vname}: still moving after settling (after the draw {moving_a}, a frame later {moving_b})", kind.name()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn frosted_off_draws_no_capture() {
    let (gl, mut r) = require_gpu();
    let vi = VARIANTS.iter().position(|v| v.0 == "modern-dark-solid").unwrap();
    for kind in Kind::ALL {
        let rs = rest(&gl, &mut r, samples::setup(vi, Size::Phone), kind, Words::Normal, 0.0);
        let needing = rs.all.iter().filter(|i| needs_backdrop(i)).count();
        assert_eq!(needing, 0, "{}: {needing} instances still ask for the backdrop with Frosted glass off", kind.name());
    }
    // The same pieces in a frosted look do ask, so the check above can see something.
    let rs = rest(&gl, &mut r, samples::setup(0, Size::Phone), Kind::Sheet, Words::Normal, 0.0);
    assert!(rs.all.iter().any(needs_backdrop), "the frosted sheet should need the backdrop");
}

/// The pieces that open or move, and what moves them.
const MOVING: [Kind; 8] = [Kind::Sheet, Kind::Alert, Kind::TextDialog, Kind::List, Kind::Menu, Kind::Toast, Kind::TabBar, Kind::SearchField];

/// The frame of the piece's own drawing: the union of what it added, less anything as wide as the
/// screen (a scrim).
fn drawn_rect(new: &[Instance], screen_w: f32) -> [f32; 4] {
    let it: Vec<&Instance> = new.iter().filter(|i| seen(i) && i.rect[2] < screen_w * 0.99).collect();
    let x0 = it.iter().map(|i| i.rect[0]).fold(f32::MAX, f32::min);
    let y0 = it.iter().map(|i| i.rect[1]).fold(f32::MAX, f32::min);
    let x1 = it.iter().map(|i| i.rect[0] + i.rect[2]).fold(f32::MIN, f32::max);
    let y1 = it.iter().map(|i| i.rect[1] + i.rect[3]).fold(f32::MIN, f32::max);
    [x0, y0, x1 - x0, y1 - y0]
}

#[test]
fn reduce_motion_only_fades_every_moving_piece() {
    let (gl, mut r) = require_gpu();
    let mut failures = Vec::new();
    for kind in MOVING {
        for vi in [0usize, 1] {
            let mut setup = samples::setup(vi, Size::Phone);
            setup.theme.reduce_motion = true;
            let vname = VARIANTS[vi].0;
            let mut m = motion_for(&setup);
            let ch = channel_of(kind).unwrap();
            let start = if ch == Channel::TabX { 0.0 } else { 0.0 };
            m.place(ch, start);
            shot(&gl, &mut r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
            let (_, before, _) = shot(&gl, &mut r, &setup, &mut motion_for(&setup), |ui| {
                samples::draw_backdrop(ui, kind);
                blank()
            });
            m.aim(ch, open_goal(ch));
            let mut frames: Vec<[f32; 4]> = Vec::new();
            let mut marks: Vec<f32> = Vec::new();
            let mut lists: Vec<Vec<Instance>> = Vec::new();
            for _ in 0..400 {
                m.advance(16.0);
                let (_, all, _) = shot(&gl, &mut r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
                let new: Vec<Instance> = all.iter().filter(|i| !before.contains(i)).copied().collect();
                if new.is_empty() {
                    continue;
                }
                frames.push(drawn_rect(&new, setup.screen.w));
                if let Some(i) = all.iter().find(|i| i.params[3] == KIND_GLASS && i.params[2] == GLASS_MARK) {
                    marks.push(i.rect[0]);
                }
                lists.push(new);
                if !m.moving() {
                    break;
                }
            }
            if lists.len() < 2 {
                continue;
            }
            let last = *frames.last().unwrap();
            let moved_frames = frames.iter().filter(|f| f.iter().zip(last.iter()).any(|(a, b)| (a - b).abs() > 0.5)).count();
            match kind {
                Kind::TabBar => {
                    let mut places: Vec<i32> = marks.iter().map(|x| x.round() as i32).collect();
                    places.dedup();
                    if places.len() > 2 {
                        failures.push(format!("tab-bar {vname}: the mark showed {} places on its way ({places:?}), reduced motion has no in-between", places.len()));
                    }
                }
                Kind::SearchField => {
                    let mut places: Vec<[i32; 4]> = frames.iter().map(|f| f.map(|v| v.round() as i32)).collect();
                    places.dedup();
                    if places.len() > 2 {
                        failures.push(format!("search-field {vname}: the field showed {} shapes on its way, reduced motion has no in-between", places.len()));
                    }
                }
                _ => {
                    if moved_frames > 0 {
                        failures.push(format!("{} {vname}: the drawn frame moved or grew in {moved_frames} of {} frames (reduced motion only fades)", kind.name(), frames.len()));
                    }
                    let first = &lists[0];
                    let end = lists.last().unwrap();
                    if first == end {
                        failures.push(format!("{} {vname}: nothing rose between the first and last frame", kind.name()));
                    }
                }
            }
            if m.moving() {
                failures.push(format!("{} {vname}: still moving after 400 frames of reduced motion", kind.name()));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn classic_never_moves() {
    let (gl, mut r) = require_gpu();
    let vi = VARIANTS.iter().position(|v| v.0 == "classic").unwrap();
    let setup = samples::setup(vi, Size::Phone);
    let mut failures = Vec::new();
    for kind in Kind::ALL {
        let mut m = motion_for(&setup);
        shot(&gl, &mut r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
        if let Some(ch) = channel_of(kind) {
            m.aim(ch, open_goal(ch));
        }
        if kind != Kind::Progress && m.moving() {
            failures.push(format!("{}: Classic is moving right after the aim", kind.name()));
        }
        let (_, first, _) = shot(&gl, &mut r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
        m.advance(3000.0);
        let (_, settled, _) = shot(&gl, &mut r, &setup, &mut m, |ui| samples::draw(ui, kind, 0.0, Words::Normal));
        if first != settled {
            failures.push(format!("{}: the first Classic frame differs from the at-rest frame", kind.name()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
