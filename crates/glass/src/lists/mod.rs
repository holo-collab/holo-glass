//! Grouped rows in a card, and the shared list in a sheet or hung under a button: where
//! everything sits and what a touch lands on. Drawing comes later.

use crate::glass_parts::{self as gp, ListFrame, NoteLine, RowEnd, RowGrid, RowLead};
use crate::icons::Icon;
use crate::screen::Screen;
use crate::ui_parts;
use holo_glass_draw::Rect;

mod draw;
pub use draw::*;

/// What sits at a row's left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lead {
    None,
    Icon(Icon),
}

/// What sits at a row's right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End<'a> {
    None,
    Chevron,
    Value(&'a str),
    Switch(bool),
    Tick(bool),
    Button(&'a str),
}

#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub title: &'a str,
    pub desc: &'a str,
    pub lead: Lead,
    pub end: End<'a>,
}

/// One card of rows with an optional label above and note under it.
#[derive(Clone, Copy, Debug)]
pub struct Card<'a> {
    pub label: Option<&'a str>,
    pub rows: &'a [Row<'a>],
    pub note: Option<&'a str>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardLayout {
    pub card: Rect,
    pub label: Option<Rect>,
    pub rows: Vec<(Rect, RowGrid)>,
    pub note: Option<NoteLine>,
    /// Per row: its end box is a switch or a button (a touch there is its own).
    controls: Vec<bool>,
    bottom: f32,
}

/// What a touch on a card lands on: a row, or the row's own switch or button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowHit {
    Row(usize),
    End(usize),
}

/// The text size of a row button's word and the widest it is measured in, in dp (Holo Manga's
/// settings rows). The button is the measured word plus 32 dp.
pub const END_BUTTON_EM_DP: f32 = 15.0;
pub const END_BUTTON_CAP_DP: f32 = 84.0;
pub const END_BUTTON_PAD_DP: f32 = 32.0;

/// The button's width, as Holo Manga's `settings_row_grid` sizes it: the word as the drawing
/// measured it (`measured`, pixels, at most 84 dp) plus 32 dp. Before anything is measured Holo
/// Manga's layout guesses a little wide on purpose: 0.7 of the text size per letter.
fn end_button_w(label: &str, measured: Option<f32>, d: f32) -> f32 {
    let word = match measured {
        Some(px) => px.min(END_BUTTON_CAP_DP * d),
        None => (label.chars().count() as f32 * END_BUTTON_EM_DP * 0.7).min(END_BUTTON_CAP_DP) * d,
    };
    word + END_BUTTON_PAD_DP * d
}

fn row_end(end: &End, measured: Option<f32>, d: f32) -> RowEnd {
    match end {
        End::None => RowEnd::None,
        End::Chevron | End::Value(_) | End::Tick(_) => RowEnd::Glyph,
        End::Switch(_) => RowEnd::Switch,
        End::Button(label) => RowEnd::Button(end_button_w(label, measured, d)),
    }
}

/// Where the parts of row `i` of a card `cw` wide go (the height does not change them).
pub(crate) fn row_grid_of(row: &Row, i: usize, end_ws: &[f32], cw: f32, d: f32) -> RowGrid {
    let lead = match row.lead {
        Lead::None => RowLead::None,
        Lead::Icon(_) => RowLead::Icon,
    };
    gp::row_grid(Rect::new(0.0, 0.0, cw, gp::row_min_dp(0) * d), lead, row_end(&row.end, end_ws.get(i).copied(), d), d)
}

/// A card in the column starting at `x` (the page's left edge) and `w` wide, its label or first
/// row from `top`. `desc_lines` is how many grey lines each row's description takes (the caller
/// measured them); missing entries count as none. The card sits `MARGIN_DP` in from the column's
/// sides, its label and note on the card's text line. `end_ws` is the width in pixels of each
/// row's button word as the drawing measures it (the same font and size, `END_BUTTON_EM_DP`), so
/// the tap box is the drawn box; a row without an entry is guessed like Holo Manga does.
pub fn card_layout(card: &Card, x: f32, top: f32, w: f32, desc_lines: &[usize], end_ws: &[f32], d: f32) -> CardLayout {
    let mut y = top;
    let label = card.label.map(|_| {
        y += gp::LABEL_TOP_DP * d;
        let r = Rect::new(x + gp::LABEL_X_DP * d, y, (w - 32.0 * d).max(1.0), gp::LABEL_H_DP * d);
        y += (gp::LABEL_H_DP + gp::LABEL_BOTTOM_DP) * d;
        r
    });
    let side = ui_parts::MARGIN_DP * d;
    let (cx, cw) = (x + side, (w - 2.0 * side).max(1.0));
    let card_top = y;
    let mut rows = Vec::with_capacity(card.rows.len());
    for (i, row) in card.rows.iter().enumerate() {
        let h = gp::row_min_dp(desc_lines.get(i).copied().unwrap_or(0)) * d;
        let r = Rect::new(cx, y, cw, h);
        let lead = match row.lead {
            Lead::None => RowLead::None,
            Lead::Icon(_) => RowLead::Icon,
        };
        rows.push((r, gp::row_grid(r, lead, row_end(&row.end, end_ws.get(i).copied(), d), d)));
        y += h;
    }
    let rect = Rect::new(cx, card_top, cw, y - card_top);
    let note = card.note.map(|_| gp::note_line(x, y + gp::NOTE_TOP_DP * d, w, false, d));
    let bottom = note.as_ref().map_or(y, |n| y + gp::NOTE_TOP_DP * d + n.h);
    let controls = card.rows.iter().map(|r| matches!(r.end, End::Switch(_) | End::Button(_))).collect();
    CardLayout { card: rect, label, rows, note, controls, bottom }
}

impl CardLayout {
    /// The row a point is on; the row's own switch or button box counts apart from the row.
    pub fn hit(&self, x: f32, y: f32) -> Option<RowHit> {
        let i = self.rows.iter().position(|(r, _)| r.contains(x, y))?;
        let (_, grid) = &self.rows[i];
        match grid.end {
            Some(e) if self.controls[i] && e.contains(x, y) => Some(RowHit::End(i)),
            _ => Some(RowHit::Row(i)),
        }
    }

    /// The bottom of the card, or of its note.
    pub fn bottom(&self) -> f32 {
        self.bottom
    }
}

/// One line of a list, as the app describes it. `dim` is a row already read or seen, `marked` one
/// with the little mark at its end, `heading` a divider line with no tap.
#[derive(Clone, Copy, Debug)]
pub struct ListLine<'a> {
    pub name: &'a str,
    pub sub: &'a str,
    pub current: bool,
    pub dim: bool,
    pub marked: bool,
    pub heading: bool,
    pub wrap: bool,
}

pub struct List<'a> {
    pub title: &'a str,
    pub count: &'a str,
    pub rows: usize,
    pub line: &'a dyn Fn(usize) -> ListLine<'a>,
    pub scroll: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ListPlace {
    /// A sheet along the bottom.
    Sheet,
    /// A panel hung under `anchor` (a bar's capsule), its right edge on the anchor's.
    Hung { anchor: Rect },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListLayout {
    pub frame: ListFrame,
    pub row_h: f32,
    pub max_scroll: f32,
    rows: usize,
}

/// A sheet is at most this share of the screen's height.
pub const SHEET_MAX: f32 = 0.62;
/// A sheet is at most this wide (dp).
pub const SHEET_MAX_W_DP: f32 = 520.0;

/// Where the list's panel stands and where its parts go (Holo Manga's jump and version panels).
pub fn list_layout(list: &List, place: ListPlace, screen: &Screen) -> ListLayout {
    let d = screen.d;
    let row_h = gp::LIST_ROW_DP * d;
    let body = list.rows as f32 * row_h;
    let (panel, sheet) = match place {
        ListPlace::Hung { anchor } => {
            let side = gp::SIDE_DP * d;
            let w = (gp::LIST_W_DP * d).min(screen.w - 2.0 * side);
            let chrome = gp::list_chrome_dp(false) * d;
            let top = anchor.y + anchor.h + gp::HANG_GAP_DP * d;
            // Down to the window's foot with the margin the other menus keep; a panel cut short by
            // the screen keeps two rows.
            let stop = screen.h - screen.bot_ins - gp::HANG_EDGE_DP * d;
            let h = (chrome + body).min((stop - top).max(chrome + 2.0 * row_h));
            let x = (anchor.x + anchor.w - w).clamp(side, (screen.w - w - side).max(side));
            (Rect::new(x, top, w, h), false)
        }
        ListPlace::Sheet => {
            let w = (screen.w - 2.0 * gp::SHEET_SIDE_DP * d).min(SHEET_MAX_W_DP * d).max(1.0);
            let h = (gp::list_chrome_dp(true) * d + body).min(screen.h * SHEET_MAX);
            let bottom = screen.h - screen.bot_ins - gp::SHEET_BOTTOM_DP * d;
            (Rect::new((screen.w - w) * 0.5, bottom - h, w, h), true)
        }
    };
    let frame = gp::list_frame(panel, sheet, d);
    ListLayout { frame, row_h, max_scroll: (body - frame.list.h).max(0.0), rows: list.rows }
}

/// What a touch on the open list lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListHit {
    Row(usize),
    Close,
    /// On the panel but on no row (its heading, or the room under the last row).
    Empty,
}

impl ListLayout {
    /// None when the point is off the panel (the caller closes it); the sheet's X is `Close`.
    pub fn hit(&self, x: f32, y: f32, scroll: f32) -> Option<ListHit> {
        let f = &self.frame;
        if !f.panel.contains(x, y) {
            return None;
        }
        if f.bar.is_some_and(|b| b.close.contains(x, y)) {
            return Some(ListHit::Close);
        }
        if !f.list.contains(x, y) {
            return Some(ListHit::Empty);
        }
        let pos = ((y - f.list.y + scroll) / self.row_h).floor();
        Some(if pos >= 0.0 && (pos as usize) < self.rows { ListHit::Row(pos as usize) } else { ListHit::Empty })
    }

    /// The rows that show wholly or partly at this scroll.
    pub fn visible(&self, rows: usize, scroll: f32) -> std::ops::Range<usize> {
        let first = (scroll / self.row_h).floor().max(0.0) as usize;
        let last = (((scroll + self.frame.list.h) / self.row_h).ceil().max(0.0) as usize).min(rows);
        first.min(last)..last
    }
}

#[cfg(test)]
mod tests;
#[cfg(all(test, feature = "wgpu", feature = "samples"))]
mod draw_tests;
