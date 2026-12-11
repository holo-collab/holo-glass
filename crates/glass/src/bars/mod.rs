//! The top bar, tab bar, search field, toasts and progress: where everything sits and what a
//! touch lands on, and `draw` draws them with their motion.

pub use crate::glass_parts::{HeaderKind, HeaderRects, Trailing};
use crate::glass_parts as gp;
use crate::icons::Icon;
use crate::screen::Screen;
use holo_glass_draw::Rect;

mod draw;
pub use draw::{
    draw_activity, draw_bar, draw_classic_tab_bar, draw_classic_toast, draw_progress, draw_pull_ring, draw_search_field, draw_tab_bar, draw_toast, draw_top_bar, draw_top_bar_scrolled, head_step,
    ink, spoke_alpha, SPOKES,
};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod draw_tests;

// ---- Top bar ----

/// A page's header: its title, the icon buttons at the right (one is a round button, two or three
/// a capsule) and/or one text button. An `Opened` bar has a Back button at the left.
#[derive(Clone, Copy, Debug)]
pub struct TopBar<'a> {
    pub kind: HeaderKind,
    pub title: &'a str,
    pub icons: &'a [Icon],
    pub text: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopBarHit {
    Back,
    Button(usize),
}

/// The header across the screen, its controls on the middle of the 54 dp row under the status bar.
/// `text_w` is the text button's words, in pixels. Icons and a text button together make a round
/// icon button then the text capsule (Holo Manga's `IconText`).
pub fn top_bar_layout(t: &TopBar, screen: &Screen, text_w: f32) -> HeaderRects {
    let trailing = match (t.icons.len(), t.text) {
        (0, None) => Trailing::None,
        (n, None) => Trailing::Icons(n.min(gp::CAPSULE_MAX)),
        (0, Some(_)) => Trailing::Text(text_w),
        (_, Some(_)) => Trailing::IconText(text_w),
    };
    gp::header(t.kind, 0.0, screen.w, gp::header_cy(screen.top_ins, screen.d), screen.d, trailing)
}

pub fn top_bar_hit(h: &HeaderRects, x: f32, y: f32) -> Option<TopBarHit> {
    if h.lead.is_some_and(|b| b.contains(x, y)) {
        return Some(TopBarHit::Back);
    }
    h.hit(x, y).map(TopBarHit::Button)
}

// ---- Tab bar ----

#[derive(Clone, Copy, Debug)]
pub struct TabItem<'a> {
    pub label: &'a str,
    pub icon: Icon,
}

#[derive(Clone, Copy, Debug)]
pub struct TabBar<'a> {
    pub items: &'a [TabItem<'a>],
    pub chosen: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabBarLayout {
    pub bar: Rect,
    pub n: usize,
}

/// The floating bar: 21 dp from the sides, 21 dp above the foot, or 6 dp above a taller gesture
/// inset.
pub fn tab_bar_layout(n: usize, screen: &Screen) -> TabBarLayout {
    TabBarLayout { bar: gp::tab_bar(screen.w, screen.h, screen.bot_ins, screen.d), n }
}

/// Classic's flat full-width bar resting on the bottom inset.
pub fn flat_tab_bar_layout(n: usize, screen: &Screen) -> TabBarLayout {
    TabBarLayout { bar: gp::flat_tab_bar(screen.w, screen.h, screen.bot_ins, screen.d), n }
}

impl TabBarLayout {
    /// The tab a touch lands on; `None` off the bar (above it is the page's).
    pub fn hit(&self, x: f32, y: f32, d: f32) -> Option<usize> {
        if self.n == 0 || !self.bar.contains(x, y) {
            return None;
        }
        Some(gp::bar_column_at(self.bar, x, self.n, d))
    }

    /// The bar's top: what a toast or a menu stands above.
    pub fn top(&self) -> f32 {
        self.bar.y
    }
}

// ---- Search field ----

#[derive(Clone, Copy, Debug)]
pub struct SearchField<'a> {
    pub text: &'a str,
    pub hint: &'a str,
    pub focused: bool,
}

/// `button` is the closed state's round button at the header's right end; `field` the open glass
/// field that runs from side to side; `clear` the cross at the field's right end (only with
/// text); `cancel` the box at its left end (Holo Manga's Back chevron, which closes the search).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SearchLayout {
    pub button: Rect,
    pub field: Rect,
    pub clear: Option<Rect>,
    pub cancel: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchHit {
    Button,
    Field,
    Clear,
    Cancel,
}

/// Holo Manga's inline search: the field is 44 dp high, 16 dp in from each side, on the header's
/// middle; the cross is a 44 dp box at its right end. `cancel_w` is the width of the box at the
/// left end in pixels (0: the square 44 dp box of the Back chevron).
pub fn search_layout(screen: &Screen, has_text: bool, cancel_w: f32) -> SearchLayout {
    let d = screen.d;
    let side = gp::SIDE_DP * d;
    let cy = gp::header_cy(screen.top_ins, d);
    let field = Rect::new(side, cy - 22.0 * d, (screen.w - 2.0 * side).max(1.0), 44.0 * d);
    SearchLayout {
        button: gp::capsule(screen.w - side, cy, 1, d).rect,
        field,
        clear: has_text.then(|| Rect::new(field.x + field.w - 44.0 * d, field.y, 44.0 * d, field.h)),
        cancel: Rect::new(field.x, field.y, cancel_w.max(44.0 * d), field.h),
    }
}

impl SearchLayout {
    /// `open`: the field is showing (otherwise only the button answers).
    pub fn hit(&self, open: bool, x: f32, y: f32) -> Option<SearchHit> {
        if !open {
            return self.button.contains(x, y).then_some(SearchHit::Button);
        }
        if self.clear.is_some_and(|c| c.contains(x, y)) {
            return Some(SearchHit::Clear);
        }
        if self.cancel.contains(x, y) {
            return Some(SearchHit::Cancel);
        }
        self.field.contains(x, y).then_some(SearchHit::Field)
    }
}

// ---- Toast ----

#[derive(Clone, Copy, Debug)]
pub struct Toast<'a> {
    pub text: &'a str,
    pub action: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastHit {
    Action,
    Body,
}

/// How far above the window's foot inset a toast stands when there is no tab bar, in dp (Holo
/// Manga's `toast_bottom`).
pub const TOAST_ABOVE_FOOT_DP: f32 = 60.0;

/// The pill and its action button. Above a tab bar (`bar_top`) it stands 12 dp over
/// the bar; without one it stands `TOAST_ABOVE_FOOT_DP` over the foot's inset and
/// kept 16 dp from the sides. `text_w` and `action_w` are the words' widths in pixels (the action
/// is left out when the toast has none).
pub fn toast_layout(t: &Toast, screen: &Screen, bar_top: Option<f32>, text_w: f32, action_w: f32) -> (Rect, Option<Rect>) {
    let action_w = if t.action.is_some() { action_w } else { 0.0 };
    let d = screen.d;
    // Holo Manga's pill is clamped to the screen: words wider than the room wrap (up to three
    // lines) in a taller pill that grows upward.
    let room = (screen.w - 32.0 * d - gp::toast_pill_chrome(action_w, d)).max(40.0 * d);
    let lines = ((text_w / room).ceil() as usize).clamp(1, TOAST_MAX_LINES);
    let text_w = text_w.min(room * lines as f32);
    let bottom = match bar_top {
        Some(top) => top - gp::PILL_GAP_ABOVE_BAR_DP * d,
        None => screen.h - screen.bot_ins - TOAST_ABOVE_FOOT_DP * d,
    };
    gp::toast_pill(0.0, screen.w, bottom, text_w, action_w, lines, d)
}

/// The most lines a toast's words take.
pub const TOAST_MAX_LINES: usize = 3;

/// What a touch on a toast lands on; `None` is off the pill.
pub fn toast_hit(pill: &Rect, action: Option<Rect>, x: f32, y: f32) -> Option<ToastHit> {
    if action.is_some_and(|a| a.contains(x, y)) {
        return Some(ToastHit::Action);
    }
    pill.contains(x, y).then_some(ToastHit::Body)
}

// ---- Progress ----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Progress {
    Bar { frac: f32 },
    Spinner,
}

/// The thin bar's size and its gap under the large spinner, in dp (Holo Manga's loading page).
pub const PROGRESS_BAR_W_DP: f32 = 140.0;
pub const PROGRESS_BAR_H_DP: f32 = 4.0;
pub const PROGRESS_BAR_GAP_DP: f32 = 20.0;

/// Modern's loading page: the bar under the large spinner, both centred on `cx`; `cy` is the
/// spinner's centre. Returns `(spinner box, bar)`.
pub fn progress_layout(cx: f32, cy: f32, d: f32) -> (Rect, Rect) {
    let s = gp::SPINNER_LARGE_DP * d;
    let spin = Rect::new(cx - s * 0.5, cy - s * 0.5, s, s);
    let bar = Rect::new(cx - PROGRESS_BAR_W_DP * d * 0.5, spin.y + s + PROGRESS_BAR_GAP_DP * d, PROGRESS_BAR_W_DP * d, PROGRESS_BAR_H_DP * d);
    (spin, bar)
}

/// How wide the bar's filled part is for `frac` (0 to 1, clamped).
pub fn bar_fill_width(bar: &Rect, frac: f32) -> f32 {
    bar.w * frac.clamp(0.0, 1.0)
}
