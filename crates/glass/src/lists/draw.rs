//! Drawing grouped rows and the shared list in both looks. Copied from Holo Manga's `draw_ui.rs`
//! (row cards), `settings_draw.rs` (rules and values), `glass.rs` (labels, notes), `list_part.rs`
//! and `sheet_bar.rs` at cdd0338: every `&AppState` became the `Ui` the caller passes in.

use super::{Card, CardLayout, End, Lead, List, ListLayout, ListPlace, END_BUTTON_CAP_DP};
use crate::controls::{draw_button, draw_switch, draw_tick, Button, ButtonKind, ButtonSize};
use crate::glass::{self, draw_check, glass_ink, glass_surface_live, on_fill};
use crate::glass_parts::{self as gp, SheetBar};
use crate::icons::draw_icon;
use crate::palette::{Palette, Role};
use crate::text::{draw_row_text, wrap_note, wrap_two};
use crate::theme::{Fill, Theme};
use crate::ui::Ui;
use crate::ui_parts::label_baseline;
use holo_glass_draw::{Rect, Rgba};
use holo_glass_platform::render::Renderer;

/// How many lines (0, 1 or 2) each row's grey description takes in a card `w` wide, measured with
/// the real font as the drawing will set it: the answer `card_layout` makes the row heights from.
pub fn measure_desc_lines(r: &mut Renderer, card: &Card, w: f32, theme: &Theme, d: f32) -> Vec<usize> {
    let pal = theme.palette();
    let ends = end_button_widths(r, card, theme, d);
    let cw = (w - 2.0 * crate::ui_parts::MARGIN_DP * d).max(1.0);
    card.rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            if row.desc.is_empty() {
                return 0;
            }
            let g = crate::lists::row_grid_of(row, i, &ends, cw, d);
            wrap_two(r, row.desc, pal.px(Role::RowDesc, d), g.text_w, pal.weight(Role::RowDesc)).0
        })
        .collect()
}

/// The measured width (pixels) of each row's button word, 0 for the rows that have none: what
/// `card_layout` takes as `end_ws`.
pub fn end_button_widths(r: &mut Renderer, card: &Card, theme: &Theme, d: f32) -> Vec<f32> {
    let pal = theme.palette();
    card.rows
        .iter()
        .map(|row| match row.end {
            End::Button(label) => r.measure(label, pal.px(Role::Button, d), END_BUTTON_CAP_DP * d, pal.weight(Role::Button)),
            _ => 0.0,
        })
        .collect()
}

// ---- Row parts ----

fn row_mark_colour(pal: &Palette) -> Rgba {
    Rgba::hex(if glass::is_dark(pal) { 0x5A5A5E } else { 0xC4C4C6 })
}

/// The mark at the end of a row that opens a page, as Apple draws it: a thin `>` 6.5 wide and
/// 11.5 tall in grey, its tip 16 dp from the card's edge. `end` is the row grid's end box.
pub fn draw_row_chevron(ui: &mut Ui, end: Rect) {
    let (pal, d) = (ui.pal(), ui.d());
    let tip = end.x + end.w - 12.0 * d;
    let cy = end.y + end.h * 0.5;
    let col = row_mark_colour(pal);
    ui.batch.stroke(tip - 6.5 * d + 0.9 * d, cy - 5.75 * d + 0.9 * d, tip - 0.9 * d, cy, 1.8 * d, col);
    ui.batch.stroke(tip - 0.9 * d, cy, tip - 6.5 * d + 0.9 * d, cy + 5.75 * d - 0.9 * d, 1.8 * d, col);
}

/// The x where a row's grey value ends: 8 dp before the mark that follows it.
pub fn row_value_right(end: Rect, d: f32) -> f32 {
    end.x + end.w - 12.0 * d - (6.5 + 8.0) * d
}

/// The rule above a card's second and later rows: from the words (`x`) to 16 dp short of the
/// card's right edge.
fn rule_from(ui: &mut Ui, row: Rect, y: f32, x: f32) {
    let (pal, d) = (ui.pal(), ui.d());
    let right = row.x + row.w - gp::ROW_PAD_X_DP * d;
    ui.batch.rect(Rect::new(x, y, (right - x).max(0.0), d), Rgba::hex(pal.row_div), 0.0);
}

/// A section label over a card: 13 semi-bold grey on the card's text line.
pub fn draw_label(ui: &mut Ui, rect: Rect, text: &str) {
    let (pal, d) = (ui.pal(), ui.d());
    let em = pal.px(Role::SectionLabel, d);
    ui.r.text(ui.gl, ui.batch, text, rect.x, label_baseline(rect.y, rect.h, em), em, rect.w, Rgba::hex(pal.sub), pal.weight(Role::SectionLabel));
}

/// A note line: 13 grey words on the card's text line. `top` is the line's top.
pub fn draw_note(ui: &mut Ui, n: &gp::NoteLine, top: f32, text: &str) {
    let (pal, d) = (ui.pal(), ui.d());
    let em = pal.px(Role::Footer, d);
    ui.r.text(ui.gl, ui.batch, text, n.text_x, label_baseline(top, n.h, em), em, n.text_w, Rgba::hex(pal.sub), pal.weight(Role::Footer));
}

/// The mark of a downloaded or marked row: a grey circle with a tick (a state, not a choice).
pub fn draw_marked(ui: &mut Ui, cx: f32, cy: f32) {
    let (pal, d) = (ui.pal(), ui.d());
    let s = 20.0 * d;
    let col = Rgba::hex(pal.sub);
    ui.batch.outline(Rect::new(cx - s * 0.5, cy - s * 0.5, s, s), col, s * 0.5, 1.8 * d);
    draw_check(ui.batch, cx, cy, 12.0 * d, 1.8 * d, col);
}

/// One card of rows: its label, the rounded card, the rows (icon, words, end part, a rule above
/// every row after the first) and the note under it.
pub fn draw_card(ui: &mut Ui, card: &Card, l: &CardLayout) {
    let (pal, d) = (ui.pal(), ui.d());
    if let (Some(text), Some(rect)) = (card.label, l.label) {
        draw_label(ui, rect, text);
    }
    // The card stops a dp short of the rows' end (the rule under the last one).
    ui.batch.rect(Rect::new(l.card.x, l.card.y, l.card.w, l.card.h - d), Rgba::hex(pal.card), pal.r_card * d);
    for (i, (row, spec)) in l.rows.iter().zip(card.rows).map(|((r, g), s)| ((*r, *g), s)).enumerate() {
        let (rect, g) = row;
        if i > 0 {
            rule_from(ui, rect, rect.y, g.text_x);
        }
        if let (Some(lead), Lead::Icon(icon)) = (g.lead, spec.lead) {
            // Classic's rows keep their old colours: accent icons, grey for a switch that is off.
            let ink = if !pal.square { pal.text } else if matches!(spec.end, End::Switch(false)) { pal.sub } else { pal.accent };
            draw_icon(ui.batch, icon, lead.x + lead.w * 0.5, lead.y + lead.h * 0.5, 22.0 * d, Rgba::hex(ink), pal.round && !pal.square);
        }
        let (lines, split) = if spec.desc.is_empty() { (0, 0) } else { wrap_two(ui.r, spec.desc, pal.px(Role::RowDesc, d), g.text_w, pal.weight(Role::RowDesc)) };
        draw_row_text(ui.gl, ui.r, ui.batch, pal, d, g.text_x, rect.y, g.text_w, spec.title, spec.desc, lines, split);
        let Some(e) = g.end else { continue };
        match spec.end {
            End::None => {}
            End::Switch(on) => draw_switch(ui, e, on),
            End::Tick(on) => draw_tick(ui, e.x + e.w * 0.5, e.y + e.h * 0.5, on),
            End::Chevron => draw_row_chevron(ui, e),
            End::Value(v) => {
                draw_row_chevron(ui, e);
                let em = pal.px(Role::RowValue, d);
                let w = ui.r.measure(v, em, 132.0 * d, pal.weight(Role::RowValue));
                ui.r.text(ui.gl, ui.batch, v, row_value_right(e, d) - w, rect.y + rect.h * 0.5 + 0.36 * em, em, 132.0 * d, Rgba::hex(pal.sub), pal.weight(Role::RowValue));
            }
            End::Button(label) => draw_button(ui, &Button { label, kind: ButtonKind::Tinted, danger: false, size: ButtonSize::Row }, e),
        }
    }
    if let (Some(text), Some(n)) = (card.note, l.note.as_ref()) {
        draw_note(ui, n, l.card.y + l.card.h + gp::NOTE_TOP_DP * d, text);
    }
}

// ---- The shared list ----

/// The header every glass sheet shares, as the kit draws it: a short grabber, a round X at the
/// left and the sheet's title beside it.
pub fn draw_sheet_bar(ui: &mut Ui, bar: &SheetBar, title: &str, fill: Fill) {
    let (pal, d) = (ui.pal(), ui.d());
    ui.batch.rect(bar.grab, Rgba::hex(pal.off).with_alpha(pal.off_alpha), 2.5 * d);
    if pal.round {
        // The kit's X: a disc a shade lighter than the sheet (a soft grey one on a white sheet)
        // with the thin rim, not glass of its own, which reads as a hole in the sheet.
        let dark = glass::is_dark(pal);
        let disc = if dark { Rgba::hex(0xFFFFFF).with_alpha(0.09) } else { Rgba::hex(0x000000).with_alpha(0.06) };
        ui.batch.rect(bar.close, disc, bar.close.h * 0.5);
        ui.batch.outline(bar.close, if dark { Rgba::hex(0xFFFFFF).with_alpha(0.14) } else { Rgba::hex(0x000000).with_alpha(0.05) }, bar.close.h * 0.5, d);
    } else {
        glass::draw_capsule(ui.batch, pal, d, bar.close, fill, pal.bg);
    }
    glass::draw_cross(ui.batch, bar.close.x + bar.close.w * 0.5, bar.close.y + bar.close.h * 0.5, d, glass_ink(pal, false));
    let em = pal.px(Role::Heading, d);
    ui.r.text(ui.gl, ui.batch, title, bar.title_x, label_baseline(bar.close.y, bar.close.h, em), em, bar.title_w, Rgba::hex(pal.text), pal.weight(Role::Heading));
}

/// The list in its panel: the glass (as formed as `form`, 0 to 1), the heading with its count (or
/// a sheet's header), rows of a name and a grey line, the dividers, the current row's bar and
/// tick, and the pixel cut at the list's top and foot.
pub fn draw_list(ui: &mut Ui, list: &List, l: &ListLayout, place: ListPlace, form: f32) {
    let _ = place;
    let (pal, d) = (ui.pal(), ui.d());
    let f = l.frame;
    let fill = ui.theme.control_fill();
    // The panel's glass grows with the same shape as a menu's: thicker as it forms (Holo Manga's
    // panels are drawn grown, at thickness 1.5).
    let p = [f.panel.x, f.panel.y, f.panel.w, f.panel.h];
    let live = crate::overlays::grow::live_of(&crate::motion::menu_shape(form, ui.motion.reduced, p, gp::SHEET_R_DP * d, p, gp::SHEET_R_DP * d));
    glass_surface_live(ui.batch, pal, d, f.panel, gp::SHEET_R_DP * d, fill, pal.bg, true, live);
    let (ink, soft) = (Rgba::hex(pal.text), glass_ink(pal, false));
    let em = pal.px(Role::Heading, d);
    let cem = pal.px(Role::RowDesc, d);
    let cw = ui.r.measure(list.count, cem, f.panel.w * 0.5, pal.weight(Role::RowDesc));
    // The heading, and the count at the other end, both the corner gap from the panel's side.
    let count_x = f.panel.x + f.panel.w - gp::SIDE_DP * d - cw;
    if let Some(bar) = f.bar {
        draw_sheet_bar(ui, &bar, list.title, fill);
        ui.r.text(ui.gl, ui.batch, list.count, count_x, label_baseline(bar.close.y, bar.close.h, cem), cem, cw + 2.0, soft, pal.weight(Role::RowDesc));
    } else {
        let x = f.head.x;
        ui.r.text(ui.gl, ui.batch, list.title, x, label_baseline(f.head.y, f.head.h, em), em, count_x - x - 8.0 * d, ink, pal.weight(Role::Heading));
        ui.r.text(ui.gl, ui.batch, list.count, count_x, label_baseline(f.head.y, f.head.h, cem), cem, cw + 2.0, soft, pal.weight(Role::RowDesc));
    }

    let (tem, dem) = (pal.px(Role::RowTitle, d), pal.px(Role::RowDesc, d));
    let (tw, dw) = (pal.weight(Role::RowTitle), pal.weight(Role::RowDesc));
    let (t_off, d_off) = gp::row_baselines_dp(l.row_h / d, 1);
    let (top, foot) = (f.list.y, f.list.y + f.list.h);
    for i in l.visible(list.rows, list.scroll) {
        let row = Rect::new(f.list.x, f.list.y + i as f32 * l.row_h - list.scroll, f.list.w, l.row_h);
        let item = (list.line)(i);
        let g = gp::list_row_grid(row, item.current, item.marked, d);
        if item.heading && item.wrap {
            // A sentence: wrapped, its block centred in the row, on the rows' left edge.
            let from = ui.batch.len();
            let lines = wrap_note(ui.r, item.name, dem, g.text_w, dw, 2);
            let pitch = dem * 1.3;
            let top_y = row.y + (row.h - pitch * lines.len() as f32) * 0.5;
            for (k, &(a, b)) in lines.iter().enumerate() {
                let ly = top_y + pitch * k as f32;
                ui.r.text(ui.gl, ui.batch, item.name[a..b].trim_end(), g.text_x, label_baseline(ly, pitch, dem), dem, g.text_w, ink, dw);
            }
            ui.batch.clip_y(from, top, foot);
            continue;
        }
        if item.heading {
            // Section heading: no divider above or below it, words on the rows' own left edge.
            let (hem, hw) = (pal.px(Role::SectionLabel, d), pal.weight(Role::SectionLabel));
            let from = ui.batch.len();
            ui.r.text(ui.gl, ui.batch, item.name, g.text_x, label_baseline(row.y, row.h, hem), hem, g.text_w, soft, hw);
            ui.batch.clip_y(from, top, foot);
            continue;
        }
        if item.current {
            // The bar is cut by pixels too: a flat edge where the list cuts it, round elsewhere.
            let (y0, y1) = (g.hl.y.max(top), (g.hl.y + g.hl.h).min(foot));
            if y1 > y0 {
                let round = if pal.round { gp::LIST_HL_R_DP * d } else { 0.0 };
                let (rt, rb) = (if g.hl.y < top { 0.0 } else { round }, if g.hl.y + g.hl.h > foot { 0.0 } else { round });
                ui.batch.rect_tb(Rect::new(g.hl.x, y0, g.hl.w, y1 - y0), on_fill(pal), rt, rb);
            }
        }
        let from = ui.batch.len();
        // The kit hides a separator next to a selection; the first row has none above it.
        let beside = item.current || (i > 0 && ((list.line)(i - 1).current || (list.line)(i - 1).heading));
        if i > 0 && !beside {
            ui.batch.rect(g.divider, Rgba::hex(pal.row_div), 0.0);
        }
        if item.current {
            draw_tick(ui, g.tick.x + g.tick.w * 0.5, g.tick.y + g.tick.h * 0.5, true);
        }
        if item.marked {
            draw_marked(ui, g.mark.x + g.mark.w * 0.5, g.mark.y + g.mark.h * 0.5);
        }
        let name_ink = if item.current { Rgba::hex(pal.accent) } else if item.dim { soft } else { ink };
        let name_y = if item.sub.is_empty() { label_baseline(row.y, row.h, tem) } else { row.y + t_off * d };
        ui.r.text(ui.gl, ui.batch, item.name, g.text_x, name_y, tem, g.text_w, name_ink, tw);
        if !item.sub.is_empty() {
            ui.r.text(ui.gl, ui.batch, item.sub, g.text_x, row.y + d_off * d, dem, g.text_w, soft, dw);
        }
        ui.batch.clip_y(from, top, foot);
    }
}
