//! Made-up sample content for every piece: the demo shows it and the tests measure it.

pub mod page;
pub mod values;

use crate::kind::Kind;
use crate::motion::Channel;
use crate::screen::Screen;
use crate::theme::{Look, Theme, ThemeMode};
use holo_glass_draw::Rect;

/// The three window sizes the samples are checked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Phone,
    Landscape,
    Unfolded,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Phone, Size::Landscape, Size::Unfolded];
}

/// Name, look, dark, frosted.
pub const VARIANTS: [(&str, Look, bool, bool); 4] = [
    ("modern-dark", Look::Modern, true, true),
    ("modern-light", Look::Modern, false, true),
    ("modern-dark-solid", Look::Modern, true, false),
    ("classic", Look::Classic, true, true),
];

#[derive(Clone, Copy)]
pub struct SampleSetup {
    pub theme: Theme,
    pub screen: Screen,
}

pub fn setup(variant: usize, size: Size) -> SampleSetup {
    let (_, look, dark, frosted) = VARIANTS[variant];
    let theme = Theme {
        look,
        mode: if dark { ThemeMode::Dark } else { ThemeMode::Light },
        system_dark: dark,
        frosted,
        reduce_motion: false,
    };
    let (w, h, d) = match size {
        Size::Phone => (780.0, 1688.0, 2.0),
        Size::Landscape => (1688.0, 780.0, 2.0),
        Size::Unfolded => (1080.0, 1296.0, 1.5625),
    };
    SampleSetup { theme, screen: Screen { w, h, d, top_ins: 24.0 * d, bot_ins: 16.0 * d, keyboard_h: 0.0 } }
}

/// Where the sample parts start: left edge, top and right edge, in pixels.
pub(crate) fn column(s: &SampleSetup) -> (f32, f32, f32) {
    let d = s.screen.d;
    (values::SIDE_DP * d, s.screen.top_ins + values::HEADER_DP * d, s.screen.w - values::SIDE_DP * d)
}

/// The words of a sample: the made-up ones, or `values::LONG` in their place.
fn pick(words: Words, text: &'static str) -> &'static str {
    if words == Words::Long { values::LONG } else { text }
}

fn words(text: &str, d: f32) -> f32 {
    text.chars().count() as f32 * values::LETTER_DP * d
}

fn union(rects: &[Rect]) -> Rect {
    let x0 = rects.iter().map(|r| r.x).fold(f32::MAX, f32::min);
    let y0 = rects.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    let x1 = rects.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
    let y1 = rects.iter().map(|r| r.y + r.h).fold(f32::MIN, f32::max);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// How wide a sample's words are: a measurer from the caller (the real font) or, for layout
/// checks with no font, a fixed width per letter.
pub type Measure<'a> = &'a mut dyn FnMut(&str, crate::palette::Role) -> f32;

/// The seven button specs of the sample: label, kind, danger, size.
pub const BUTTON_SPECS: [(&str, crate::controls::ButtonKind, bool, crate::controls::ButtonSize); 4] = [
    (values::BUTTON_PRIMARY, crate::controls::ButtonKind::Primary, false, crate::controls::ButtonSize::Main),
    (values::BUTTON_TINTED, crate::controls::ButtonKind::Tinted, false, crate::controls::ButtonSize::Row),
    (values::BUTTON_QUIET, crate::controls::ButtonKind::Quiet, false, crate::controls::ButtonSize::Standard),
    (values::BUTTON_DANGER, crate::controls::ButtonKind::Quiet, true, crate::controls::ButtonSize::Row),
];

/// The seven button parts, laid left to right and wrapped at the right edge: their rectangles.
/// Words are a fixed width per letter; the drawing measures them (`button_parts_with`).
pub fn button_parts(s: &SampleSetup) -> Vec<Rect> {
    let d = s.screen.d;
    button_parts_with(s, &mut |t, _| words(t, d))
}

/// `button_parts` with the words' widths from `measure` (pixels).
pub fn button_parts_with(s: &SampleSetup, measure: Measure) -> Vec<Rect> {
    button_parts_for(s, measure, Words::Normal)
}

fn button_specs(words: Words) -> [(&'static str, crate::controls::ButtonKind, bool, crate::controls::ButtonSize); 4] {
    BUTTON_SPECS.map(|(l, k, d, z)| (pick(words, l), k, d, z))
}

fn button_parts_for(s: &SampleSetup, measure: Measure, words: Words) -> Vec<Rect> {
    use crate::controls::{Button, ButtonKind, button_rect, capsule, round_button, text_capsule};
    use crate::palette::Role;
    type Make<'a> = Box<dyn Fn(f32, f32) -> Rect + 'a>;
    let d = s.screen.d;
    let (left, top, right) = column(s);
    let gap = values::STACK_GAP_DP * d;
    let theme = s.theme;
    let mut makers: Vec<Make> = Vec::new();
    for (label, kind, danger, size) in button_specs(words) {
        let role = if kind == ButtonKind::Primary { Role::PrimaryButton } else { Role::Button };
        let w = measure(label, role);
        makers.push(Box::new(move |r, cy| button_rect(&Button { label, kind, danger, size }, r, cy, w, &theme, d)));
    }
    let tw = measure(pick(words, values::BUTTON_TEXT_CAPSULE), Role::Button);
    makers.push(Box::new(move |r, cy| capsule(r, cy, values::CAPSULE_BUTTONS, d).rect));
    makers.push(Box::new(move |r, cy| round_button(r - 44.0 * d, cy, d)));
    makers.push(Box::new(move |r, cy| text_capsule(r, cy, tw, d)));
    // Pieces of different sizes in one row share one centre line (the row's middle).
    let probes: Vec<Rect> = makers.iter().map(|make| make(0.0, 0.0)).collect();
    let mut out = vec![Rect::default(); makers.len()];
    let (mut x, mut y, mut row_h) = (left, top, 0.0f32);
    let mut row: Vec<(usize, f32)> = Vec::new();
    let place = |row: &mut Vec<(usize, f32)>, y: f32, row_h: f32, out: &mut Vec<Rect>| {
        for (i, right_edge) in row.drain(..) {
            out[i] = makers[i](right_edge, y + row_h * 0.5);
        }
    };
    for (i, probe) in probes.iter().enumerate() {
        if x > left && x + probe.w > right {
            place(&mut row, y, row_h, &mut out);
            x = left;
            y += row_h + gap;
            row_h = 0.0;
        }
        row.push((i, x + probe.w));
        x += probe.w + gap;
        row_h = row_h.max(probe.h);
    }
    place(&mut row, y, row_h, &mut out);
    out
}

/// The room the button parts may use: the column's width (measured words fit more to a row than
/// the layout-only guess does) and as high as the layout-only guess, which wraps at least as often.
fn button_frame(s: &SampleSetup) -> (Rect, f32) {
    let parts = button_parts(s);
    let f = union(&parts);
    let (left, _, right) = column(s);
    let r = parts.iter().map(|p| p.h * 0.5).fold(0.0, f32::max);
    (Rect::new(left, f.y, right - left, f.h), r)
}

/// The switch rows (their switches) and tick rows (their ticks), stacked on the right.
pub fn switch_parts(s: &SampleSetup) -> Vec<Rect> {
    use crate::controls::{switch_rect, tick_rect};
    let d = s.screen.d;
    let (_, top, right) = column(s);
    let row = 56.0 * d;
    let mut out = Vec::new();
    for i in 0..values::SWITCH_ROWS.len() {
        out.push(switch_rect(right, top + row * (i as f32 + 0.5), d));
    }
    for i in 0..values::TICK_ROWS.len() {
        let n = (values::SWITCH_ROWS.len() + i) as f32;
        out.push(tick_rect(right - 12.0 * d, top + row * (n + 0.5), d));
    }
    out
}

fn switch_frame(s: &SampleSetup) -> (Rect, f32) {
    let parts = switch_parts(s);
    (union(&parts), 14.0 * s.screen.d)
}

pub fn chips_parts(s: &SampleSetup) -> crate::controls::ChipRow {
    let d = s.screen.d;
    chips_parts_with(s, &mut |t, _| words(t, d))
}

/// `chips_parts` with the chips' words measured by `measure` (pixels).
pub fn chips_parts_with(s: &SampleSetup, measure: Measure) -> crate::controls::ChipRow {
    chips_parts_for(s, measure, Words::Normal)
}

fn chips_parts_for(s: &SampleSetup, measure: Measure, words: Words) -> crate::controls::ChipRow {
    let d = s.screen.d;
    // Holo Manga's chip row runs to the page's edge (its first chip is the margin in), and fades there.
    let (left, top, _) = column(s);
    let right = s.screen.w;
    let ws: Vec<f32> = values::CHIPS.iter().map(|c| measure(pick(words, c), crate::palette::Role::Chip)).collect();
    crate::controls::chip_row(left, top, right, &ws, values::CHIPS_SCROLL_DP * d, d)
}

fn chips_frame(s: &SampleSetup) -> (Rect, f32) {
    let row = chips_parts(s);
    let (left, _, _) = column(s);
    let h = row.rects[0].h;
    // The row is cut at its right end; what is seen is the window.
    (Rect::new(left, row.rects[0].y, row.right - left, h), h * 0.5)
}

pub fn segmented_parts(s: &SampleSetup) -> crate::controls::Segmented {
    let d = s.screen.d;
    let (left, top, _) = column(s);
    crate::controls::segmented(left, top, values::SEGMENT_W_DP * d, values::SEGMENTS.len(), d)
}

fn segmented_frame(s: &SampleSetup) -> (Rect, f32) {
    let seg = segmented_parts(s);
    (seg.track, seg.track.h * 0.5)
}

/// The slider's touch area: full width, 44 dp high.
pub fn slider_parts(s: &SampleSetup) -> Rect {
    let d = s.screen.d;
    let (left, top, right) = column(s);
    Rect::new(left, top, right - left, 44.0 * d)
}

fn slider_frame(s: &SampleSetup) -> (Rect, f32) {
    let t = slider_parts(s);
    (t, t.h * 0.5)
}

/// The sample card's rows.
pub fn rows_spec() -> [crate::lists::Row<'static>; 5] {
    rows_spec_for(Words::Normal)
}

fn rows_spec_for(words: Words) -> [crate::lists::Row<'static>; 5] {
    use crate::icons::{Icon, LineIcon};
    use crate::lists::{End, Lead, Row};
    let t = values::ROWS_TITLES.map(|t| pick(words, t));
    let ds = values::ROWS_DESCS.map(|t| if t.is_empty() { t } else { pick(words, t) });
    [
        Row { title: t[0], desc: ds[0], lead: Lead::Icon(Icon::Line(LineIcon::Palette)), end: End::None },
        Row { title: t[1], desc: ds[1], lead: Lead::None, end: End::Value(pick(words, values::ROWS_VALUE)) },
        Row { title: t[2], desc: ds[2], lead: Lead::None, end: End::Switch(true) },
        Row { title: t[3], desc: ds[3], lead: Lead::None, end: End::Switch(false) },
        Row { title: t[4], desc: ds[4], lead: Lead::None, end: End::Tick(true) },
    ]
}

/// The sample card of rows, with the description lines the constants say. The label starts on the
/// inset in landscape (the screen is short).
pub fn rows_parts(s: &SampleSetup) -> crate::lists::CardLayout {
    rows_parts_with(s, &values::ROWS_DESC_LINES, &[])
}

/// The sample card laid out from description lines and button words the drawing measured.
pub fn rows_parts_with(s: &SampleSetup, desc_lines: &[usize], end_ws: &[f32]) -> crate::lists::CardLayout {
    let rows = rows_spec();
    let card = crate::lists::Card { label: Some(values::ROWS_LABEL), rows: &rows, note: Some(values::ROWS_NOTE) };
    rows_layout_of(s, &card, desc_lines, end_ws)
}

fn rows_layout_of(s: &SampleSetup, card: &crate::lists::Card, desc_lines: &[usize], end_ws: &[f32]) -> crate::lists::CardLayout {
    let d = s.screen.d;
    let (_, mut top, _) = column(s);
    if s.screen.w > s.screen.h {
        top = s.screen.top_ins - crate::glass_parts::LABEL_TOP_DP * d;
    }
    crate::lists::card_layout(card, 0.0, top, s.screen.w, desc_lines, end_ws, d)
}

fn rows_frame(s: &SampleSetup) -> (Rect, f32) {
    (rows_parts(s).card, crate::glass_parts::CARD_R_DP * s.screen.d)
}

/// The words of the sample list's lines.
pub struct ListWords {
    names: Vec<String>,
    long: bool,
}

impl ListWords {
    pub fn new() -> ListWords {
        ListWords::new_for(Words::Normal)
    }

    fn new_for(words: Words) -> ListWords {
        ListWords { names: (1..=values::LIST_ROWS).map(|i| format!("{} {i}", values::LIST_NAME)).collect(), long: words == Words::Long }
    }

    pub fn line(&self, i: usize) -> crate::lists::ListLine<'_> {
        let heading = values::LIST_HEADINGS.iter().position(|&h| h == i);
        crate::lists::ListLine {
            name: if self.long { values::LONG } else { heading.map_or(self.names[i].as_str(), |h| values::LIST_HEADING_NAMES[h]) },
            sub: "",
            current: i == values::LIST_CURRENT,
            dim: false,
            marked: i == values::LIST_MARKED,
            heading: heading.is_some(),
            wrap: false,
        }
    }
}

impl Default for ListWords {
    fn default() -> Self {
        Self::new()
    }
}

pub fn list_parts(s: &SampleSetup) -> crate::lists::ListLayout {
    let words = ListWords::new();
    let line = |i: usize| words.line(i);
    let list = crate::lists::List { title: values::LIST_TITLE, count: values::LIST_COUNT, rows: values::LIST_ROWS, line: &line, scroll: 0.0 };
    crate::lists::list_layout(&list, crate::lists::ListPlace::Sheet, &s.screen)
}

fn list_frame_of(s: &SampleSetup) -> (Rect, f32) {
    (list_parts(s).frame.panel, crate::glass_parts::SHEET_R_DP * s.screen.d)
}

/// The sample sheet's spec.
pub fn sheet_spec() -> crate::overlays::Sheet<'static> {
    crate::overlays::Sheet { title: values::SHEET_TITLE, rows: &values::SHEET_ROWS, chosen: Some(values::SHEET_CHOSEN), cancel: Some(values::SHEET_CANCEL) }
}

pub fn alert_spec() -> crate::overlays::Alert<'static> {
    crate::overlays::Alert { title: values::ALERT_TITLE, message: values::ALERT_MESSAGE, cancel: Some(values::ALERT_CANCEL), go: values::ALERT_GO, danger: true }
}

pub fn text_entry_spec() -> crate::overlays::TextEntry<'static> {
    crate::overlays::TextEntry { title: values::TEXT_TITLE, message: values::TEXT_MESSAGE, text: values::TEXT_VALUE, hint: values::TEXT_HINT, error: false, cancel: values::TEXT_CANCEL, go: values::TEXT_GO }
}

/// The sample menu's items.
pub fn menu_items() -> Vec<crate::overlays::MenuItem<'static>> {
    use crate::icons::{Icon, LineIcon};
    let icons = [LineIcon::Copy, LineIcon::Copy, LineIcon::Down, LineIcon::Tag, LineIcon::Trash];
    values::MENU_LABELS
        .iter()
        .enumerate()
        .map(|(i, &label)| crate::overlays::MenuItem { label, icon: Some(Icon::Line(icons[i])), danger: i == values::MENU_DANGER, rule_before: i == values::MENU_RULE_BEFORE })
        .collect()
}

/// The sample sheet.
pub fn sheet_parts(s: &SampleSetup) -> crate::overlays::SheetLayout {
    let sheet = crate::overlays::Sheet { title: values::SHEET_TITLE, rows: &values::SHEET_ROWS, chosen: Some(values::SHEET_CHOSEN), cancel: Some(values::SHEET_CANCEL) };
    crate::overlays::sheet_layout(&sheet, &s.screen)
}

pub fn alert_parts(s: &SampleSetup) -> crate::overlays::AlertLayout {
    let a = crate::overlays::Alert { title: values::ALERT_TITLE, message: values::ALERT_MESSAGE, cancel: Some(values::ALERT_CANCEL), go: values::ALERT_GO, danger: true };
    crate::overlays::alert_layout(&a, &s.screen)
}

/// The sample text dialog, with the keyboard down (the screen's own `keyboard_h`).
pub fn text_dialog_parts(s: &SampleSetup) -> crate::glass_parts::TextDialog {
    let t = crate::overlays::TextEntry { title: values::TEXT_TITLE, message: values::TEXT_MESSAGE, text: values::TEXT_VALUE, hint: values::TEXT_HINT, error: false, cancel: values::TEXT_CANCEL, go: values::TEXT_GO };
    crate::overlays::text_entry_layout(&t, &s.screen)
}

/// The capsule the sample menu hangs from: the top right button of a header.
pub fn menu_anchor(s: &SampleSetup) -> Rect {
    let d = s.screen.d;
    crate::glass_parts::capsule(s.screen.w - crate::glass_parts::SIDE_DP * d, crate::glass_parts::header_cy(s.screen.top_ins, d), 1, d).rect
}

pub fn menu_parts(s: &SampleSetup) -> crate::overlays::MenuLayout {
    use crate::icons::{Icon, LineIcon};
    use crate::overlays::{Menu, MenuItem, menu_layout};
    let icons = [LineIcon::Copy, LineIcon::Copy, LineIcon::Down, LineIcon::Tag, LineIcon::Trash];
    let items: Vec<MenuItem> = values::MENU_LABELS
        .iter()
        .enumerate()
        .map(|(i, &label)| MenuItem { label, icon: Some(Icon::Line(icons[i])), danger: i == values::MENU_DANGER, rule_before: i == values::MENU_RULE_BEFORE })
        .collect();
    menu_layout(&Menu { items: &items }, menu_anchor(s), values::MENU_W_DP * s.screen.d, &s.screen, None)
}

/// The two sample headers, one below the other: a tab page's and an opened page's.
pub fn top_bar_parts(s: &SampleSetup) -> [crate::bars::HeaderRects; 2] {
    let d = s.screen.d;
    top_bar_parts_with(s, words(values::TOPBAR_OPENED_TEXT, d))
}

/// The two sample headers' icons.
pub const TOPBAR_ICON_SET: [crate::icons::Icon; 3] = [
    crate::icons::Icon::Line(crate::icons::LineIcon::Search),
    crate::icons::Icon::Line(crate::icons::LineIcon::Filter),
    crate::icons::Icon::Line(crate::icons::LineIcon::Gear),
];

/// A tab page's header and an opened page's, as specs.
pub fn top_bar_specs() -> [crate::bars::TopBar<'static>; 2] {
    use crate::bars::{HeaderKind, TopBar};
    [
        TopBar { kind: HeaderKind::Tab, title: values::TOPBAR_TAB_TITLE, icons: &TOPBAR_ICON_SET[..values::TOPBAR_ICONS], text: None },
        TopBar { kind: HeaderKind::Opened, title: values::TOPBAR_OPENED_TITLE, icons: &[], text: Some(values::TOPBAR_OPENED_TEXT) },
    ]
}

/// `top_bar_parts` with the text button's words `text_w` pixels wide.
pub fn top_bar_parts_with(s: &SampleSetup, text_w: f32) -> [crate::bars::HeaderRects; 2] {
    use crate::bars::top_bar_layout;
    let d = s.screen.d;
    let [tab, opened] = top_bar_specs();
    let mut below = s.screen;
    below.top_ins += crate::glass_parts::HEADER_ROW_DP * d;
    [top_bar_layout(&tab, &s.screen, 0.0), top_bar_layout(&opened, &below, text_w)]
}

fn top_bar_frame(s: &SampleSetup) -> (Rect, f32) {
    let d = s.screen.d;
    let side = crate::glass_parts::SIDE_DP * d;
    let rows: Vec<Rect> = top_bar_parts(s)
        .iter()
        .map(|h| {
            let x0 = h.lead.map_or(h.title_x, |l| l.x);
            let x1 = h.trailing.map_or(s.screen.w - side, |t| t.x + t.w);
            Rect::new(x0, h.cy - crate::glass_parts::CONTROL_DP * d * 0.5, x1 - x0, crate::glass_parts::CONTROL_DP * d)
        })
        .collect();
    (union(&rows), crate::glass_parts::CONTROL_DP * d * 0.5)
}

/// The sample tab bar's five tabs.
pub const TAB_ITEMS: [crate::bars::TabItem<'static>; 5] = [
    crate::bars::TabItem { label: values::TAB_LABELS[0], icon: crate::icons::Icon::Tab(crate::icons::TabShape::Books) },
    crate::bars::TabItem { label: values::TAB_LABELS[1], icon: crate::icons::Icon::Tab(crate::icons::TabShape::Bell) },
    crate::bars::TabItem { label: values::TAB_LABELS[2], icon: crate::icons::Icon::Tab(crate::icons::TabShape::Clock) },
    crate::bars::TabItem { label: values::TAB_LABELS[3], icon: crate::icons::Icon::Tab(crate::icons::TabShape::Compass) },
    crate::bars::TabItem { label: values::TAB_LABELS[4], icon: crate::icons::Icon::Tab(crate::icons::TabShape::Dots) },
];

pub fn tab_bar_parts(s: &SampleSetup) -> crate::bars::TabBarLayout {
    crate::bars::tab_bar_layout(values::TAB_LABELS.len(), &s.screen)
}

pub fn search_parts(s: &SampleSetup) -> crate::bars::SearchLayout {
    crate::bars::search_layout(&s.screen, !values::SEARCH_TEXT.is_empty(), 0.0)
}

/// The sample toast's spec.
pub fn toast_spec(with_action: bool) -> crate::bars::Toast<'static> {
    crate::bars::Toast { text: values::TOAST_TEXT, action: with_action.then_some(values::TOAST_ACTION) }
}

/// The sample toast above the sample tab bar: the pill and its action button.
pub fn toast_parts(s: &SampleSetup) -> (Rect, Option<Rect>) {
    let d = s.screen.d;
    toast_parts_with(s, true, words(values::TOAST_TEXT, d), words(values::TOAST_ACTION, d))
}

/// `toast_parts` with the words' widths measured (pixels).
pub fn toast_parts_with(s: &SampleSetup, with_action: bool, text_w: f32, action_w: f32) -> (Rect, Option<Rect>) {
    crate::bars::toast_layout(&toast_spec(with_action), &s.screen, Some(tab_bar_parts(s).top()), text_w, action_w)
}

/// The large spinner and the thin bar under it, in the middle of the screen.
pub fn progress_parts(s: &SampleSetup) -> (Rect, Rect) {
    crate::bars::progress_layout(s.screen.w * 0.5, s.screen.h * 0.5, s.screen.d)
}

/// The piece's frame and corner radius, from layout only.
pub fn frame(kind: Kind, s: &SampleSetup) -> (Rect, f32) {
    match kind {
        Kind::Button => button_frame(s),
        Kind::Switch => switch_frame(s),
        Kind::Chips => chips_frame(s),
        Kind::Segmented => segmented_frame(s),
        Kind::Slider => slider_frame(s),
        Kind::Rows => rows_frame(s),
        Kind::List => list_frame_of(s),
        Kind::Sheet => (sheet_parts(s).sheet, crate::glass_parts::SHEET_R_DP * s.screen.d),
        Kind::Alert => (alert_parts(s).panel, crate::glass_parts::DIALOG_R_DP * s.screen.d),
        Kind::TextDialog => (text_dialog_parts(s).panel, crate::glass_parts::DIALOG_R_DP * s.screen.d),
        Kind::Menu => (menu_parts(s).menu, crate::glass_parts::MENU_R_DP * s.screen.d),
        Kind::TopBar => top_bar_frame(s),
        Kind::TabBar => (tab_bar_parts(s).bar, crate::glass_parts::BAR_H_DP * s.screen.d * 0.5),
        Kind::SearchField => {
            let f = search_parts(s).field;
            (f, f.h * 0.5)
        }
        Kind::Toast => {
            let p = toast_parts(s).0;
            (p, p.h * 0.5)
        }
        Kind::Progress => {
            let (spin, bar) = progress_parts(s);
            (union(&[spin, bar]), spin.h * 0.5)
        }
    }
}

/// What lies behind a sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// The theme's plain page colour: how Holo Manga draws the piece.
    Page,
    /// The busy sample picture: for glass over content.
    Picture,
}

/// The backdrop each kind is sampled on. Only glass over content (floating buttons and capsules,
/// the slider as it is drawn over video, sheets, lists, the tab bar, menus, toasts) sits on the busy
/// picture; everything else sits on the plain page.
pub fn backdrop(kind: Kind) -> Backdrop {
    match kind {
        Kind::Switch | Kind::Chips | Kind::Segmented | Kind::Rows | Kind::TopBar | Kind::SearchField | Kind::Progress => Backdrop::Page,
        _ => Backdrop::Picture,
    }
}

/// Draws the backdrop of `kind` over the whole screen.
pub fn draw_backdrop(ui: &mut crate::ui::Ui, kind: Kind) {
    let (w, h, d) = (ui.screen.w, ui.screen.h, ui.screen.d);
    match backdrop(kind) {
        Backdrop::Picture => page::sample_page(ui.batch, w, h, d),
        Backdrop::Page => {
            let bg = ui.pal().bg;
            ui.batch.rect(Rect::new(0.0, 0.0, w, h), holo_glass_draw::Rgba::hex(bg), 0.0);
        }
    }
}

/// How the words of a sample are chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Words {
    Normal,
    /// Every word the caller gives is replaced by `values::LONG`.
    Long,
}

/// Where the parts of a drawn sample are, for the tests that compare pictures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drawn {
    pub kind: Kind,
    pub frame: Rect,
    pub radius: f32,
    pub list: Option<Rect>,
    pub heading_x: Option<f32>,
    pub rows_x: Option<f32>,
    pub highlight_row: Option<Rect>,
}

/// The busy sample picture, then the piece over it at rest. A press or a held finger is the
/// caller's: it sets `ui.motion.set_touch` and `ui.r.press` before calling.
pub fn draw(ui: &mut crate::ui::Ui, kind: Kind, scroll_frac: f32, words: Words) -> Drawn {
    let theme = ui.theme;
    ui.motion.set_theme(&theme);
    draw_backdrop(ui, kind);
    draw_piece_words(ui, kind, scroll_frac, words)
}

/// How open an overlay sample is: as far as its channel has been aimed, or fully open at rest when
/// nothing ever aimed it (a fresh motion store shows every sample whole).
pub fn sample_form(ui: &crate::ui::Ui, ch: Channel) -> f32 {
    if ui.motion.untouched(ch) { 1.0 } else { ui.motion.form(ch) }
}

/// The piece alone, with no page under it (the caller drew one).
pub fn draw_piece(ui: &mut crate::ui::Ui, kind: Kind) -> Drawn {
    draw_piece_at(ui, kind, 0.0)
}

/// The piece alone, with the list scrolled by `scroll_frac` of its way.
pub fn draw_piece_at(ui: &mut crate::ui::Ui, kind: Kind, scroll_frac: f32) -> Drawn {
    draw_piece_words(ui, kind, scroll_frac, Words::Normal)
}

/// `draw_piece_at` with the words the caller chooses. With `Words::Long` the frame is the piece's
/// own box as laid out from those words (a button or chip grows with its words).
pub fn draw_piece_words(ui: &mut crate::ui::Ui, kind: Kind, scroll_frac: f32, words: Words) -> Drawn {
    let s = SampleSetup { theme: ui.theme, screen: ui.screen };
    let (mut frame, radius) = frame(kind, &s);
    let mut info: (Option<Rect>, Option<f32>, Option<f32>, Option<Rect>) = (None, None, None, None);
    match kind {
        Kind::Button => {
            let parts = draw_buttons(ui, &s, words);
            if words == Words::Long {
                frame = union(&parts);
            }
        }
        Kind::Switch => draw_switches(ui, &s),
        Kind::Chips => {
            let row = chips_parts_for(&s, &mut |t, role| crate::controls::label_w(ui, t, role), words);
            let chips = values::CHIPS.map(|c| pick(words, c));
            crate::controls::draw_chips(ui, &row, &chips, values::CHIP_CHOSEN);
            if words == Words::Long {
                let (left, _, _) = column(&s);
                frame = Rect::new(left, row.rects[0].y, row.right - left, row.rects[0].h);
            }
        }
        Kind::Segmented => {
            let segs = values::SEGMENTS.map(|c| pick(words, c));
            crate::controls::draw_segmented(ui, &segmented_parts(&s), &segs, values::SEGMENT_ACTIVE);
        }
        Kind::Slider => {
            let slider = crate::controls::Slider { frac: values::SLIDER_FRAC, from_right: false, held: false };
            crate::controls::draw_slider(ui, slider_parts(&s), &slider);
        }
        Kind::Rows => {
            let rows = rows_spec_for(words);
            let card = crate::lists::Card { label: Some(pick(words, values::ROWS_LABEL)), rows: &rows, note: Some(pick(words, values::ROWS_NOTE)) };
            let (theme, d) = (ui.theme, ui.d());
            let lines = crate::lists::measure_desc_lines(ui.r, &card, s.screen.w, &theme, d);
            let ends = crate::lists::end_button_widths(ui.r, &card, &theme, d);
            let l = rows_layout_of(&s, &card, &lines, &ends);
            info.2 = l.rows.first().map(|(_, g)| g.text_x);
            crate::lists::draw_card(ui, &card, &l);
            if words == Words::Long {
                frame = l.card;
            }
        }
        Kind::List => {
            let list_words = ListWords::new_for(words);
            let line = |i: usize| list_words.line(i);
            let title = pick(words, values::LIST_TITLE);
            let count = pick(words, values::LIST_COUNT);
            let mut list = crate::lists::List { title, count, rows: values::LIST_ROWS, line: &line, scroll: 0.0 };
            let l = crate::lists::list_layout(&list, crate::lists::ListPlace::Sheet, &s.screen);
            list.scroll = scroll_frac.clamp(0.0, 1.0) * l.max_scroll;
            let form = sample_form(ui, Channel::Sheet);
            crate::lists::draw_list(ui, &list, &l, crate::lists::ListPlace::Sheet, form);
            let f = l.frame;
            info.0 = Some(f.list);
            let g0 = crate::glass_parts::list_row_grid(Rect::new(f.list.x, 0.0, f.list.w, l.row_h), false, false, s.screen.d);
            info.2 = Some(g0.text_x);
            info.1 = values::LIST_HEADINGS.first().map(|_| g0.text_x);
            let cur = Rect::new(f.list.x, f.list.y + values::LIST_CURRENT as f32 * l.row_h - list.scroll, f.list.w, l.row_h);
            info.3 = Some(crate::glass_parts::list_row_grid(cur, true, false, s.screen.d).hl);
        }
        Kind::Sheet => {
            let rows = values::SHEET_ROWS.map(|r| pick(words, r));
            let sheet = crate::overlays::Sheet { title: pick(words, values::SHEET_TITLE), rows: &rows, chosen: Some(values::SHEET_CHOSEN), cancel: Some(pick(words, values::SHEET_CANCEL)) };
            let l = crate::overlays::sheet_layout(&sheet, &s.screen);
            let form = sample_form(ui, Channel::Sheet);
            crate::overlays::draw_sheet(ui, &sheet, &l, form);
        }
        Kind::Alert => {
            let a = crate::overlays::Alert { title: pick(words, values::ALERT_TITLE), message: pick(words, values::ALERT_MESSAGE), cancel: Some(pick(words, values::ALERT_CANCEL)), go: pick(words, values::ALERT_GO), danger: true };
            let l = crate::overlays::alert_layout(&a, &s.screen);
            let form = sample_form(ui, Channel::Sheet);
            crate::overlays::draw_alert(ui, &a, &l, form);
        }
        Kind::TextDialog => {
            let t = crate::overlays::TextEntry { title: pick(words, values::TEXT_TITLE), message: pick(words, values::TEXT_MESSAGE), text: pick(words, values::TEXT_VALUE), hint: values::TEXT_HINT, error: false, cancel: pick(words, values::TEXT_CANCEL), go: pick(words, values::TEXT_GO) };
            let l = crate::overlays::text_entry_layout(&t, &s.screen);
            let form = sample_form(ui, Channel::Sheet);
            crate::overlays::draw_text_entry(ui, &t, &l, form);
        }
        Kind::Menu => {
            let mut items = menu_items();
            for it in &mut items {
                it.label = pick(words, it.label);
            }
            let l = menu_parts(&s);
            let grow = sample_form(ui, Channel::Menu);
            crate::overlays::draw_menu(ui, &crate::overlays::Menu { items: &items }, &l, grow);
        }
        Kind::TopBar => {
            let text_w = crate::controls::label_w(ui, pick(words, values::TOPBAR_OPENED_TEXT), crate::palette::Role::Button);
            let parts = top_bar_parts_with(&s, text_w);
            let mut specs = top_bar_specs();
            for sp in &mut specs {
                sp.title = pick(words, sp.title);
                sp.text = sp.text.map(|t| pick(words, t));
            }
            for (spec, h) in specs.iter().zip(parts.iter()) {
                crate::bars::draw_top_bar(ui, spec, h);
            }
        }
        Kind::TabBar => {
            if ui.motion.untouched(Channel::TabX) {
                ui.motion.place(Channel::TabX, values::TAB_CHOSEN as f32);
            }
            let mut items = TAB_ITEMS;
            for it in &mut items {
                it.label = pick(words, it.label);
            }
            let t = crate::bars::TabBar { items: &items, chosen: values::TAB_CHOSEN };
            crate::bars::draw_tab_bar(ui, &t, &tab_bar_parts(&s));
        }
        Kind::SearchField => {
            let f = crate::bars::SearchField { text: pick(words, values::SEARCH_TEXT), hint: values::SEARCH_HINT, focused: true };
            let grow = sample_form(ui, Channel::Search);
            crate::bars::draw_search_field(ui, &f, &search_parts(&s), grow);
        }
        Kind::Toast => {
            let mut t = toast_spec(true);
            t.text = pick(words, t.text);
            t.action = t.action.map(|a| pick(words, a));
            let em = crate::palette::Role::Chip;
            let (tw, aw) = (crate::controls::label_w(ui, t.text, em), crate::controls::label_w(ui, t.action.unwrap_or(""), em));
            let (pill, action) = crate::bars::toast_layout(&t, &s.screen, Some(tab_bar_parts(&s).top()), tw, aw);
            let form = sample_form(ui, Channel::Toast);
            crate::bars::draw_toast(ui, &t, pill, action, form);
            if words == Words::Long {
                frame = pill;
            }
        }
        Kind::Progress => {
            let (spin, bar) = progress_parts(&s);
            crate::bars::draw_progress(ui, &crate::bars::Progress::Spinner, spin, 0.0);
            crate::bars::draw_progress(ui, &crate::bars::Progress::Bar { frac: values::PROGRESS_FRAC }, bar, 0.0);
        }
    }
    Drawn { kind, frame, radius, list: info.0, heading_x: info.1, rows_x: info.2, highlight_row: info.3 }
}

fn draw_buttons(ui: &mut crate::ui::Ui, s: &SampleSetup, words: Words) -> Vec<Rect> {
    use crate::controls::{capsule, draw_button, draw_capsule_icons, draw_round_button, draw_text_capsule, Button, Glyph};
    use crate::icons::{Icon, LineIcon};
    let parts = button_parts_for(s, &mut |t, role| crate::controls::label_w(ui, t, role), words);
    for (i, (label, kind, danger, size)) in button_specs(words).into_iter().enumerate() {
        draw_button(ui, &Button { label, kind, danger, size }, parts[i]);
    }
    let fill = ui.theme.control_fill();
    let d = s.screen.d;
    let cap = parts[4];
    let c = capsule(cap.x + cap.w, cap.y + cap.h * 0.5, values::CAPSULE_BUTTONS, d);
    let icons = [Glyph::Icon(Icon::Line(LineIcon::Search)), Glyph::Icon(Icon::Line(LineIcon::Filter)), Glyph::More];
    draw_capsule_icons(ui, &c, &icons, fill);
    draw_round_button(ui, parts[5], Glyph::Back, fill);
    draw_text_capsule(ui, parts[6], pick(words, values::BUTTON_TEXT_CAPSULE), fill);
    parts
}

fn draw_switches(ui: &mut crate::ui::Ui, s: &SampleSetup) {
    let parts = switch_parts(s);
    let n = values::SWITCH_ROWS.len();
    for (i, on) in values::SWITCH_ROWS.into_iter().enumerate() {
        crate::controls::draw_switch(ui, parts[i], on);
    }
    for (i, selected) in values::TICK_ROWS.into_iter().enumerate() {
        let t = parts[n + i];
        crate::controls::draw_tick(ui, t.x + t.w * 0.5, t.y + t.h * 0.5, selected);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pieces of different sizes in one row of the button sample share one centre line.
    #[test]
    fn button_parts_in_one_row_share_a_centre_line() {
        for variant in [0, 3] {
            for size in Size::ALL {
                let s = setup(variant, size);
                let parts = button_parts(&s);
                let mut rows = 0;
                for (a, b) in parts.iter().zip(parts.iter().skip(1)) {
                    // Same row when the next one starts to the right of this one's start.
                    if b.x > a.x {
                        let (ca, cb) = (a.y + a.h * 0.5, b.y + b.h * 0.5);
                        assert!((ca - cb).abs() < 0.6, "{a:?} and {b:?} sit on different centre lines");
                        rows += 1;
                    }
                }
                assert!(rows >= 3, "the sample has pieces side by side");
            }
        }
    }

    #[test]
    fn only_glass_over_content_sits_on_the_busy_picture() {
        use Kind::*;
        for k in [Button, Slider, List, Sheet, Alert, TextDialog, Menu, TabBar, Toast] {
            assert_eq!(backdrop(k), Backdrop::Picture, "{k:?}");
        }
        for k in [Switch, Chips, Segmented, Rows, TopBar, SearchField, Progress] {
            assert_eq!(backdrop(k), Backdrop::Page, "{k:?}");
        }
        for k in Kind::ALL {
            let _ = backdrop(k);
        }
    }

    /// A kind on the page has the theme's page colour all round it, in every look and size.
    #[test]
    fn page_kinds_sit_on_the_themes_plain_page_colour() {
        let (gl, mut r) = crate::test_gpu::require_gpu();
        for variant in 0..VARIANTS.len() {
            for size in Size::ALL {
                let s = setup(variant, size);
                let bg = s.theme.palette().bg;
                let want = [(bg >> 16) as i32, (bg >> 8 & 0xFF) as i32, (bg & 0xFF) as i32];
                for kind in Kind::ALL.into_iter().filter(|k| backdrop(*k) == Backdrop::Page) {
                    let mut m = crate::motion::Motion::new();
                    let (img, _, drawn) = crate::test_gpu::shot(&gl, &mut r, &s, &mut m, |ui| draw(ui, kind, 0.0, Words::Normal));
                    let w = s.screen.w as usize;
                    for (x, y) in [(2.0, s.screen.top_ins * 0.5), (s.screen.w - 3.0, s.screen.h - 3.0), (s.screen.w - 3.0, 2.0)] {
                        let i = (y as usize * w + x as usize) * 4;
                        let got = [img[i] as i32, img[i + 1] as i32, img[i + 2] as i32];
                        assert!((0..3).all(|k| (got[k] - want[k]).abs() <= 2), "{kind:?} {} {size:?}: {got:?} is not the page colour {want:?}, frame {:?}", VARIANTS[variant].0, drawn.frame);
                    }
                }
            }
        }
    }

    #[test]
    fn portable_sample_files_import_only_the_drawing_basics() {
        let values = include_str!("values.rs");
        assert!(!values.lines().any(|l| l.trim_start().starts_with("use ")), "values.rs has a use line");
        let page = include_str!("page.rs");
        let body = page.split("#[cfg(test)]").next().unwrap();
        let uses: Vec<&str> = body.lines().filter(|l| l.trim_start().starts_with("use ")).collect();
        assert_eq!(uses, vec!["use holo_glass_draw::{batch::Batch, Rect, Rgba};"]);
    }
}
