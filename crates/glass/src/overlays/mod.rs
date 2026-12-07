//! Sheets, alerts, the text dialog and menus: where everything sits and what a touch lands on.
//! Each piece is a spec (the app's words), a layout (rectangles) and a `hit`; `None` from a hit
//! means the touch is outside the piece (the app closes it). `draw` draws them, with their motion.

use crate::glass_parts::{self as gp, TextDialog};
use crate::icons::Icon;
use crate::screen::Screen;
use holo_glass_draw::Rect;

mod draw;
pub mod grow;
pub mod overlay_motion;
pub use draw::{draw_alert, draw_menu, draw_sheet, draw_sheet_with, draw_text_entry};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod draw_tests;

/// The height of one row of a sheet, in dp.
pub const SHEET_ROW_DP: f32 = 60.0;
/// What a phone whose gesture area is taller than this lifts its sheet clear of (Holo Manga's
/// download sheet), in dp.
pub(crate) const SHEET_LIFT_ABOVE_DP: f32 = 32.0;
/// The gap kept between the keyboard (or the status bar) and the text dialog, in dp.
pub const TEXT_DIALOG_GAP_DP: f32 = 8.0;
/// The gap between a menu and the button it hangs from, and from the limits, in dp.
pub const MENU_ANCHOR_GAP_DP: f32 = 6.0;
pub const MENU_EDGE_GAP_DP: f32 = 8.0;

fn lay(r: Rect, x: f32, y: f32) -> bool {
    r.contains(x, y)
}

// ---- Sheet ----

/// A sheet along the bottom: a title, a few rows to choose from (the chosen one marked), and an
/// optional Cancel button.
#[derive(Clone, Copy, Debug)]
pub struct Sheet<'a> {
    pub title: &'a str,
    pub rows: &'a [&'a str],
    pub chosen: Option<usize>,
    pub cancel: Option<&'a str>,
}

/// `rows` holds the rows that fit; a sheet taller than the screen drops the last rows rather
/// than run off it (a sheet is for a few choices; a long list is the `List`).
#[derive(Clone, Debug, PartialEq)]
pub struct SheetLayout {
    pub sheet: Rect,
    pub grab: Rect,
    pub rows: Vec<Rect>,
    pub cancel: Option<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SheetHit {
    Row(usize),
    Cancel,
    Inside,
}

pub fn sheet_layout(s: &Sheet, screen: &Screen) -> SheetLayout {
    let d = screen.d;
    let lift = if screen.bot_ins > SHEET_LIFT_ABOVE_DP * d { screen.bot_ins } else { 0.0 };
    let row_h = SHEET_ROW_DP * d;
    // Every row is kept: Holo Manga's sheets are as tall as their rows (a long one runs up past
    // the window's top); only its list part scrolls.
    let n = s.rows.len();
    let rows_h = n as f32 * row_h;
    let sheet = gp::sheet(screen.w, screen.h - lift, rows_h, d);
    let top = gp::sheet_rows_top(sheet, d);
    SheetLayout {
        sheet,
        grab: gp::sheet_grab(sheet, d),
        rows: (0..n).map(|i| Rect::new(sheet.x, top + i as f32 * row_h, sheet.w, row_h)).collect(),
        cancel: s.cancel.map(|_| gp::sheet_cancel(sheet, rows_h, d)),
    }
}

impl SheetLayout {
    pub fn hit(&self, x: f32, y: f32) -> Option<SheetHit> {
        if !lay(self.sheet, x, y) {
            return None;
        }
        if let Some(c) = self.cancel
            && lay(c, x, y)
        {
            return Some(SheetHit::Cancel);
        }
        Some(self.rows.iter().position(|r| lay(*r, x, y)).map_or(SheetHit::Inside, SheetHit::Row))
    }

    /// The shape touches are routed by (`modal::route`).
    pub fn shape(&self) -> Rect {
        self.sheet
    }
}

// ---- Alert ----

/// A confirmation box. Without `cancel` it is a notice: its one button spans both places.
#[derive(Clone, Copy, Debug)]
pub struct Alert<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub cancel: Option<&'a str>,
    pub go: &'a str,
    pub danger: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AlertLayout {
    pub panel: Rect,
    pub cancel: Option<Rect>,
    pub go: Rect,
    /// How many lines of message the panel is made for (at most four).
    pub lines: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertHit {
    Cancel,
    Go,
    Inside,
}

pub fn alert_layout(a: &Alert, screen: &Screen) -> AlertLayout {
    let d = screen.d;
    let room_dp = (screen.w - 2.0 * gp::DIALOG_SIDE_DP * d) / d - 2.0 * gp::DIALOG_PAD_DP;
    let lines = gp::alert_lines(a.message, room_dp);
    if a.cancel.is_some() {
        let (panel, [cancel, go]) = gp::dialog(screen.w, screen.h, lines, d);
        AlertLayout { panel, cancel: Some(cancel), go, lines }
    } else {
        let (panel, go) = gp::dialog_one(screen.w, screen.h, lines, d);
        AlertLayout { panel, cancel: None, go, lines }
    }
}

impl AlertLayout {
    pub fn hit(&self, x: f32, y: f32) -> Option<AlertHit> {
        if !lay(self.panel, x, y) {
            return None;
        }
        if lay(self.go, x, y) {
            return Some(AlertHit::Go);
        }
        if self.cancel.is_some_and(|c| lay(c, x, y)) {
            return Some(AlertHit::Cancel);
        }
        Some(AlertHit::Inside)
    }

    pub fn shape(&self) -> Rect {
        self.panel
    }
}

// ---- Text dialog ----

/// A question with a typing field. `error` colours the message line (why the last try failed).
#[derive(Clone, Copy, Debug)]
pub struct TextEntry<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub text: &'a str,
    pub hint: &'a str,
    pub error: bool,
    pub cancel: &'a str,
    pub go: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextHit {
    Field,
    Cancel,
    Go,
    Inside,
}

/// The box centred in the room above the keyboard, then moved so it stays under the status bar
/// (8 dp) and, when the keyboard is up, its foot is `TEXT_DIALOG_GAP_DP` above the keyboard. Where
/// the room is too small for both the keyboard wins; the box never goes above the window.
/// (Holo Manga's `phone_prompt_rects`, with its 8 dp gap.)
pub fn text_entry_layout(t: &TextEntry, screen: &Screen) -> TextDialog {
    let d = screen.d;
    let room_dp = (screen.w - 2.0 * gp::DIALOG_SIDE_DP * d).min(gp::TEXT_DIALOG_W_DP * d) / d - 2.0 * gp::DIALOG_PAD_DP;
    let lines = if t.message.is_empty() { 0 } else { gp::alert_lines(t.message, room_dp).min(2) };
    let kb = screen.keyboard_h.max(0.0);
    let above = screen.h - kb;
    let p = gp::text_dialog_lines(screen.w, above, lines, d);
    let mut dy = 0.0;
    let top_min = screen.top_ins + 8.0 * d;
    if p.panel.y < top_min {
        dy = top_min - p.panel.y;
    }
    let bottom_max = if kb > 0.0 { above - TEXT_DIALOG_GAP_DP * d } else { above };
    if p.panel.y + p.panel.h + dy > bottom_max {
        dy = bottom_max - (p.panel.y + p.panel.h);
    }
    let p = p.moved(dy);
    if p.panel.y < 0.0 { p.moved(-p.panel.y) } else { p }
}

/// What a touch on the text dialog lands on; `None` is outside the panel.
pub fn text_entry_hit(t: &TextDialog, x: f32, y: f32) -> Option<TextHit> {
    if !lay(t.panel, x, y) {
        return None;
    }
    Some(if lay(t.field, x, y) {
        TextHit::Field
    } else if lay(t.cancel, x, y) {
        TextHit::Cancel
    } else if lay(t.ok, x, y) {
        TextHit::Go
    } else {
        TextHit::Inside
    })
}

// ---- Menu ----

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuItem<'a> {
    pub label: &'a str,
    pub icon: Option<Icon>,
    pub danger: bool,
    /// A rule is drawn above this item.
    pub rule_before: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Menu<'a> {
    pub items: &'a [MenuItem<'a>],
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuLayout {
    pub anchor: Rect,
    pub menu: Rect,
    pub items: Vec<Rect>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuHit {
    Item(usize),
    Inside,
}

/// A menu `w` wide (pixels, at most the screen less the side margins) hanging from `anchor`, its
/// right edge on the anchor's (Holo Manga's `place_menu`): below the anchor, else above it, always
/// inside the side margins, under the status bar and above `bar_top` (the tab bar's top; the
/// window's foot less its inset where the page has none), 8 dp clear of both; when neither side
/// has room, as close as the limits allow.
pub fn menu_layout(m: &Menu, anchor: Rect, w: f32, screen: &Screen, bar_top: Option<f32>) -> MenuLayout {
    let d = screen.d;
    let side = gp::SIDE_DP * d;
    let rules = m.items.iter().filter(|i| i.rule_before).count();
    let w = w.min(screen.w - 2.0 * side).max(1.0);
    let h = gp::menu(0.0, 0.0, w, m.items.len(), rules, d).h;
    let hi = (screen.w - w - side).max(side);
    let x = (anchor.x + anchor.w - w).clamp(side.min(hi), hi);
    let top = screen.top_ins + MENU_EDGE_GAP_DP * d;
    let bottom = bar_top.unwrap_or(screen.h - screen.bot_ins) - MENU_EDGE_GAP_DP * d;
    let below = anchor.y + anchor.h + MENU_ANCHOR_GAP_DP * d;
    let above = anchor.y - h - MENU_ANCHOR_GAP_DP * d;
    let y = if below + h <= bottom {
        below
    } else if above >= top && above + h <= bottom {
        above
    } else {
        below.min(bottom - h).max(top)
    };
    let menu = gp::menu(x, y, w, m.items.len(), rules, d);
    let mut before = 0;
    let items = m
        .items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            before += it.rule_before as usize;
            gp::menu_item(menu, i, before, d)
        })
        .collect();
    MenuLayout { anchor, menu, items }
}

impl MenuLayout {
    pub fn hit(&self, x: f32, y: f32) -> Option<MenuHit> {
        if !lay(self.menu, x, y) {
            return None;
        }
        Some(self.items.iter().position(|r| lay(*r, x, y)).map_or(MenuHit::Inside, MenuHit::Item))
    }

    pub fn shape(&self) -> Rect {
        self.menu
    }
}
