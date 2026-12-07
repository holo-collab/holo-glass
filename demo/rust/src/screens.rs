//! The demo's seven screens: their names, icons and (later) what each one holds.

use holo_glass::icons::{Icon, LineIcon, TabShape};

/// The tabs of the demo, left to right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Buttons,
    Lists,
    Sheets,
    Menus,
    Bars,
    Fields,
    Toasts,
}

impl Tab {
    pub const ALL: [Tab; 7] = [Tab::Buttons, Tab::Lists, Tab::Sheets, Tab::Menus, Tab::Bars, Tab::Fields, Tab::Toasts];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Buttons => "Buttons",
            Tab::Lists => "Lists",
            Tab::Sheets => "Sheets",
            Tab::Menus => "Menus",
            Tab::Bars => "Bars",
            Tab::Fields => "Fields",
            Tab::Toasts => "Toasts",
        }
    }

    /// The word under the icon in the tab bar.
    pub fn bar_label(self, _classic: bool) -> &'static str {
        self.label()
    }

    pub fn icon(self) -> Icon {
        match self {
            Tab::Buttons => Icon::Line(LineIcon::Plus),
            Tab::Lists => Icon::Line(LineIcon::Chapters),
            Tab::Sheets => Icon::Line(LineIcon::Copy),
            Tab::Menus => Icon::Line(LineIcon::Filter),
            Tab::Bars => Icon::Tab(TabShape::Books),
            Tab::Fields => Icon::Line(LineIcon::Search),
            Tab::Toasts => Icon::Tab(TabShape::Bell),
        }
    }

    pub fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------------------------
// What is on a page. One pass lays a page out and, when it is given a drawing context, draws it,
// so what is drawn is what can be tapped and the two never drift apart.
// ---------------------------------------------------------------------------------------------

use holo_glass::bars::{draw_progress, draw_top_bar, top_bar_layout, Progress};
use holo_glass::controls::{
    button_rect, capsule, chip_row, draw_button, draw_capsule_icons, draw_chips, draw_round_button, draw_segmented, draw_slider, draw_switch, draw_text_capsule, draw_tick, label_w,
    round_button, segmented, switch_rect, text_capsule, tick_rect, Button, ButtonKind, ButtonSize, Glyph, Slider,
};
use holo_glass::glass_parts as gp;
use holo_glass::lists::{card_layout, draw_card, draw_label, draw_note, end_button_widths, measure_desc_lines, Card, End, Lead, Row};
use holo_glass::palette::Role;
use holo_glass::samples::{self, values, SampleSetup};
use holo_glass::screen::Screen;
use holo_glass::theme::{Look, Theme, ThemeMode};
use holo_glass::ui::Ui;
use holo_glass_draw::{Rect, Rgba};

/// Everything a person can touch on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    // The Display sheet's settings (opened from the gear in the title bar).
    Display,
    Look(usize),
    Theme(usize),
    Frosted,
    ReduceMotion,
    // Buttons.
    PlainButton(usize),
    Switch(usize),
    // Lists.
    Row(usize),
    OpenList,
    // Sheets.
    OpenSheet,
    OpenAlert,
    OneButtonAlert,
    Rename,
    // Menus.
    Capsule(usize),
    MenuButton,
    // Fields.
    SearchButton,
    Segment(usize),
    Slider,
    Chip(usize),
    // Toasts.
    ShowMessage,
    ShowMessageAction,
    StartSpinner,
    StopSpinner,
}

impl Control {
    /// Small glass that lights under a finger.
    pub fn is_glass(self) -> bool {
        matches!(
            self,
            Control::Display | Control::PlainButton(_) | Control::OpenList | Control::OpenSheet | Control::OpenAlert | Control::OneButtonAlert | Control::Rename | Control::Capsule(_) | Control::MenuButton | Control::SearchButton | Control::ShowMessage | Control::ShowMessageAction | Control::StartSpinner | Control::StopSpinner
        )
    }
}

pub const SIZES: [&str; 3] = ["Small", "Medium", "Large"];
pub const SWITCH_LABELS: [&str; 4] = ["Daily summary", "Quiet hours", "Option one", "Option two"];
pub const THEME_WORDS: [&str; 3] = ["System", "Light", "Dark"];
pub const LOOK_WORDS: [&str; 2] = ["Modern", "Classic"];
pub const RANGE_WORDS: [&str; 3] = values::SEGMENTS;

/// What the pages show: the choices a person has made on them.
#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub look: Look,
    pub mode: ThemeMode,
    pub system_dark: bool,
    pub frosted: bool,
    pub reduce_motion: bool,
    pub tab: Tab,
    /// The two switches and the two ticks of the Buttons screen.
    pub switches: [bool; 4],
    pub hints: bool,
    pub offline: bool,
    pub compact: bool,
    pub size: usize,
    pub range: usize,
    pub slider: f32,
    pub chip: usize,
    pub sheet_choice: usize,
    pub list_current: usize,
    pub search_open: bool,
    pub search_text: String,
    pub rename_text: String,
    pub spinner: bool,
    /// The last thing a person did in an overlay, shown on the page.
    pub result: String,
}

impl Model {
    pub fn new() -> Model {
        Model {
            look: Look::Modern,
            mode: ThemeMode::System,
            system_dark: true,
            frosted: true,
            reduce_motion: false,
            tab: Tab::Buttons,
            switches: [true, false, true, false],
            hints: true,
            offline: false,
            compact: true,
            size: 1,
            range: values::SEGMENT_ACTIVE,
            slider: values::SLIDER_FRAC,
            chip: values::CHIP_CHOSEN,
            sheet_choice: values::SHEET_CHOSEN,
            list_current: values::LIST_CURRENT,
            search_open: false,
            search_text: String::new(),
            rename_text: values::TEXT_VALUE.to_string(),
            spinner: false,
            result: String::from("Nothing chosen yet."),
        }
    }

    pub fn theme(&self) -> Theme {
        Theme { look: self.look, mode: self.mode, system_dark: self.system_dark, frosted: self.frosted, reduce_motion: self.reduce_motion }
    }
}

impl Default for Model {
    fn default() -> Self {
        Model::new()
    }
}

/// The page's layout and drawing context: with a `Ui` it draws what it lays out; without one it
/// only lays out, measuring words at a fixed width per letter.
pub struct Cx<'a, 'b> {
    pub ui: Option<&'a mut Ui<'b>>,
    pub theme: Theme,
    pub screen: Screen,
    pub hits: Vec<(Control, Rect)>,
    /// The spinner's clock, in seconds.
    pub phase: f32,
}

fn word_w(ui: Option<&mut Ui>, d: f32, text: &str, role: Role) -> f32 {
    match ui {
        Some(ui) => label_w(ui, text, role),
        None => text.chars().count() as f32 * values::LETTER_DP * d,
    }
}

impl<'a, 'b> Cx<'a, 'b> {
    pub fn new(ui: Option<&'a mut Ui<'b>>, theme: Theme, screen: Screen, phase: f32) -> Cx<'a, 'b> {
        Cx { ui, theme, screen, hits: Vec::new(), phase }
    }

    fn d(&self) -> f32 {
        self.screen.d
    }

    fn w(&mut self, text: &str, role: Role) -> f32 {
        let d = self.d();
        word_w(self.ui.as_deref_mut(), d, text, role)
    }

    fn hit(&mut self, c: Control, r: Rect) {
        self.hits.push((c, r));
    }

    /// Anything of `r` can be seen (a little slack for shadows).
    fn seen(&self, r: Rect) -> bool {
        r.y + r.h > -64.0 && r.y < self.screen.h + 64.0
    }

    #[allow(dead_code)]
    /// A section label at the card text line; returns the y under it.
    fn label(&mut self, y: f32, text: &str) -> f32 {
        let d = self.d();
        let r = Rect::new(gp::LABEL_X_DP * d, y + 12.0 * d, self.screen.w - 2.0 * gp::LABEL_X_DP * d, gp::LABEL_H_DP * d);
        if self.seen(r) {
            if let Some(ui) = self.ui.as_deref_mut() {
                draw_label(ui, r, text);
            }
        }
        y + (12.0 + gp::LABEL_H_DP + gp::LABEL_BOTTOM_DP) * d
    }

    #[allow(dead_code)]
    /// A line of grey words on the card text line; returns the y under it.
    fn note(&mut self, y: f32, text: &str) -> f32 {
        let d = self.d();
        let n = gp::note_line(0.0, y, self.screen.w, false, d);
        if self.seen(Rect::new(0.0, y, 1.0, n.h)) {
            if let Some(ui) = self.ui.as_deref_mut() {
                draw_note(ui, &n, y, text);
            }
        }
        y + n.h + 4.0 * d
    }

    /// A button whose left edge is `left` and whose top is `top`; the rectangle it took.
    fn button(&mut self, c: Control, label: &str, kind: ButtonKind, danger: bool, size: ButtonSize, left: f32, top: f32) -> Rect {
        let d = self.d();
        let b = Button { label, kind, danger, size };
        let role = if kind == ButtonKind::Primary { Role::PrimaryButton } else { Role::Button };
        let tw = self.w(label, role);
        let probe = button_rect(&b, 0.0, 0.0, tw, &self.theme, d);
        let rect = button_rect(&b, left + probe.w, top + probe.h * 0.5, tw, &self.theme, d);
        if self.seen(rect) {
            if let Some(ui) = self.ui.as_deref_mut() {
                draw_button(ui, &b, rect);
            }
        }
        self.hit(c, rect);
        rect
    }

    /// A kit card of rows (words on a card, never loose on the picture); its layout.
    fn card(&mut self, y: f32, rows: &[Row]) -> holo_glass::lists::CardLayout {
        let d = self.d();
        let card = Card { label: None, rows, note: None };
        let l = card_layout(&card, 0.0, y, self.screen.w, &[], &[], d);
        if self.seen(l.card) {
            if let Some(ui) = self.ui.as_deref_mut() {
                draw_card(ui, &card, &l);
            }
        }
        l
    }
}

/// The room the demo keeps between content and its sides.
const SIDE_DP: f32 = 16.0;

/// Where a page's first piece starts: under the header, in pixels.
pub fn content_top(screen: &Screen) -> f32 {
    screen.top_ins + (gp::HEADER_ROW_DP + 8.0) * screen.d
}

/// Lays out (and draws) a page whose first piece starts at `top` (the scroll already taken off).
/// Returns where its last piece ends. The busy picture behind it is the app's (drawn first).
pub fn page(cx: &mut Cx, m: &Model, top: f32) -> f32 {
    let y = top;
    let bottom = match m.tab {
        Tab::Buttons => buttons_tab(cx, m, y),
        Tab::Lists => lists_tab(cx, m, y),
        Tab::Sheets => sheets_tab(cx, m, y),
        Tab::Menus => menus_tab(cx, m, y),
        Tab::Bars => bars_tab(cx, m, y),
        Tab::Fields => fields_tab(cx, m, y),
        Tab::Toasts => toasts_tab(cx, m, y),
    };
    // Every page can be scrolled a little, so the picture can pass under the bars.
    bottom.max(top + cx.screen.h * 1.3)
}

/// The words of the Display sheet's rows (Theme is Modern only).
pub fn display_rows(modern: bool) -> Vec<&'static str> {
    if modern { vec!["Look", "Theme", "Frosted glass", "Reduce motion"] } else { vec!["Look", "Frosted glass", "Reduce motion"] }
}

const LOOK_W_DP: f32 = 170.0;
const THEME_W_DP: f32 = 215.0;

/// Where each setting's control sits in the Display sheet: at the right end of its own full-width row.
pub fn display_controls(rows: &[Rect], modern: bool, d: f32) -> Vec<(Control, Rect)> {
    let mut out = Vec::new();
    let mut k = 0;
    let seg_at = |r: &Rect, w: f32, n: usize| segmented(r.x + r.w - 20.0 * d - w * d, r.y + r.h * 0.5 - gp::SEG_H_DP * d * 0.5, w * d, n, d);
    if let Some(r) = rows.get(k) {
        let seg = seg_at(r, LOOK_W_DP, 2);
        for i in 0..2 {
            out.push((Control::Look(i), seg.taps[i]));
        }
    }
    k += 1;
    if modern {
        if let Some(r) = rows.get(k) {
            let seg = seg_at(r, THEME_W_DP, 3);
            for i in 0..3 {
                out.push((Control::Theme(i), seg.taps[i]));
            }
        }
        k += 1;
    }
    for c in [Control::Frosted, Control::ReduceMotion] {
        if let Some(r) = rows.get(k) {
            out.push((c, *r));
        }
        k += 1;
    }
    out
}

/// Draws the Display sheet's controls (the sheet draws the words).
pub fn draw_display_controls(ui: &mut Ui, rows: &[Rect], m: &Model) {
    let d = ui.d();
    let modern = m.look == Look::Modern;
    let mut k = 0;
    let row_mid = |rows: &[Rect], k: usize| rows.get(k).map(|r| (*r, r.y + r.h * 0.5));
    if let Some((r, cy)) = row_mid(rows, k) {
        let seg = segmented(r.x + r.w - 20.0 * d - LOOK_W_DP * d, cy - gp::SEG_H_DP * d * 0.5, LOOK_W_DP * d, 2, d);
        draw_segmented(ui, &seg, &LOOK_WORDS, usize::from(m.look == Look::Classic));
    }
    k += 1;
    if modern {
        if let Some((r, cy)) = row_mid(rows, k) {
            let seg = segmented(r.x + r.w - 20.0 * d - THEME_W_DP * d, cy - gp::SEG_H_DP * d * 0.5, THEME_W_DP * d, 3, d);
            let active = match m.mode {
                ThemeMode::System => 0,
                ThemeMode::Light => 1,
                ThemeMode::Dark => 2,
            };
            draw_segmented(ui, &seg, &THEME_WORDS, active);
        }
        k += 1;
    }
    for on in [m.frosted, m.reduce_motion] {
        if let Some((r, cy)) = row_mid(rows, k) {
            draw_switch(ui, switch_rect(r.x + r.w - 20.0 * d, cy, d), on);
        }
        k += 1;
    }
}

const NONE: Lead = Lead::None;

fn plain_row(title: &str) -> Row<'_> {
    Row { title, desc: "", lead: NONE, end: End::None }
}

/// Pieces laid left to right with level tops: each row's pieces are moved to share the row's middle.
pub fn centre_rows(parts: &mut [Rect]) {
    let mut i = 0;
    while i < parts.len() {
        let top = parts[i].y;
        let mut j = i;
        while j < parts.len() && (parts[j].y - top).abs() < 0.5 {
            j += 1;
        }
        let row_h = parts[i..j].iter().map(|p| p.h).fold(0.0, f32::max);
        for p in &mut parts[i..j] {
            p.y = top + (row_h - p.h) * 0.5;
        }
        i = j;
    }
}

fn buttons_tab(cx: &mut Cx, m: &Model, mut y: f32) -> f32 {
    let d = cx.d();
    // The kit's seven button parts, laid left to right and wrapped at the right edge.
    let setup = SampleSetup { theme: cx.theme, screen: Screen { top_ins: y - values::HEADER_DP * d, ..cx.screen } };
    let mut ui_opt = cx.ui.as_deref_mut();
    let mut parts = samples::button_parts_with(&setup, &mut |t, role| word_w(ui_opt.as_deref_mut(), d, t, role));
    // The kit's sample lays pieces of different sizes with their tops level (as Holo Manga's
    // picture does); here pieces in one row share one centre line.
    centre_rows(&mut parts);
    let mut bottom = y;
    for (i, p) in parts.iter().enumerate() {
        bottom = bottom.max(p.y + p.h);
        cx.hit(Control::PlainButton(i), *p);
    }
    if parts.iter().any(|p| cx.seen(*p)) {
        if let Some(ui) = cx.ui.as_deref_mut() {
            for (i, (label, kind, danger, size)) in samples::BUTTON_SPECS.into_iter().enumerate() {
                draw_button(ui, &Button { label, kind, danger, size }, parts[i]);
            }
            let fill = ui.theme.control_fill();
            let cap = parts[4];
            let c = capsule(cap.x + cap.w, cap.y + cap.h * 0.5, values::CAPSULE_BUTTONS, d);
            let icons = [Glyph::Icon(Icon::Line(LineIcon::Search)), Glyph::Icon(Icon::Line(LineIcon::Filter)), Glyph::More];
            draw_capsule_icons(ui, &c, &icons, fill);
            draw_round_button(ui, parts[5], Glyph::Back, fill);
            draw_text_capsule(ui, parts[6], values::BUTTON_TEXT_CAPSULE, fill);
        }
    }
    y = bottom + 2.0 * SIDE_DP * d;
    let rows = [
        Row { title: SWITCH_LABELS[0], desc: "", lead: NONE, end: End::Switch(m.switches[0]) },
        Row { title: SWITCH_LABELS[1], desc: "", lead: NONE, end: End::Switch(m.switches[1]) },
        Row { title: SWITCH_LABELS[2], desc: "", lead: NONE, end: End::Tick(m.switches[2]) },
        Row { title: SWITCH_LABELS[3], desc: "", lead: NONE, end: End::Tick(m.switches[3]) },
    ];
    let l = cx.card(y, &rows);
    for (i, (rect, _)) in l.rows.iter().enumerate() {
        cx.hit(Control::Switch(i), *rect);
    }
    l.bottom() + SIDE_DP * d
}

fn lists_tab(cx: &mut Cx, m: &Model, mut y: f32) -> f32 {
    let d = cx.d();
    let rows = [
        Row { title: values::ROWS_TITLES[0], desc: values::ROWS_DESCS[0], lead: Lead::Icon(Icon::Line(LineIcon::Palette)), end: End::None },
        Row { title: values::ROWS_TITLES[1], desc: values::ROWS_DESCS[1], lead: Lead::None, end: End::Value(SIZES[m.size % SIZES.len()]) },
        Row { title: values::ROWS_TITLES[2], desc: values::ROWS_DESCS[2], lead: Lead::None, end: End::Switch(m.hints) },
        Row { title: values::ROWS_TITLES[3], desc: values::ROWS_DESCS[3], lead: Lead::None, end: End::Switch(m.offline) },
        Row { title: values::ROWS_TITLES[4], desc: values::ROWS_DESCS[4], lead: Lead::None, end: End::Tick(m.compact) },
    ];
    let card = Card { label: None, rows: &rows, note: None };
    let (theme, w) = (cx.theme, cx.screen.w);
    let (lines, ends) = match cx.ui.as_deref_mut() {
        Some(ui) => (measure_desc_lines(ui.r, &card, w, &theme, d), end_button_widths(ui.r, &card, &theme, d)),
        None => (values::ROWS_DESC_LINES.to_vec(), Vec::new()),
    };
    let l = card_layout(&card, 0.0, y, w, &lines, &ends, d);
    if cx.seen(l.card) {
        if let Some(ui) = cx.ui.as_deref_mut() {
            draw_card(ui, &card, &l);
        }
    }
    for (i, (rect, _)) in l.rows.iter().enumerate() {
        cx.hit(Control::Row(i), *rect);
    }
    y = l.bottom() + 16.0 * d;
    cx.button(Control::OpenList, "Open list", ButtonKind::Primary, false, ButtonSize::Main, SIDE_DP * d, y);
    y += gp::BTN_MAIN_DP * d;
    y + SIDE_DP * d
}

fn sheets_tab(cx: &mut Cx, m: &Model, mut y: f32) -> f32 {
    let d = cx.d();
    let left = SIDE_DP * d;
    let step = (gp::BTN_MAIN_DP + 12.0) * d;
    cx.button(Control::OpenSheet, "Open sheet", ButtonKind::Primary, false, ButtonSize::Main, left, y);
    y += step;
    cx.button(Control::OpenAlert, "Open alert", ButtonKind::Tinted, false, ButtonSize::Main, left, y);
    y += step;
    cx.button(Control::OneButtonAlert, "One-button alert", ButtonKind::Tinted, false, ButtonSize::Main, left, y);
    y += step;
    cx.button(Control::Rename, "Rename", ButtonKind::Quiet, false, ButtonSize::Main, left, y);
    y += step + 4.0 * d;
    let result = m.result.clone();
    let l = cx.card(y, &[plain_row(&result)]);
    l.bottom() + SIDE_DP * d
}

fn menus_tab(cx: &mut Cx, m: &Model, mut y: f32) -> f32 {
    let d = cx.d();
    let right = cx.screen.w - SIDE_DP * d;
    let c = capsule(right, y + gp::CONTROL_DP * d * 0.5, values::CAPSULE_BUTTONS, d);
    if cx.seen(c.rect) {
        if let Some(ui) = cx.ui.as_deref_mut() {
            let fill = ui.theme.control_fill();
            let icons = [Glyph::Icon(Icon::Line(LineIcon::Search)), Glyph::Icon(Icon::Line(LineIcon::Filter)), Glyph::More];
            draw_capsule_icons(ui, &c, &icons, fill);
        }
    }
    cx.hit(Control::Capsule(0), c.boxes[0]);
    cx.hit(Control::Capsule(1), c.boxes[1]);
    cx.hit(Control::MenuButton, c.boxes[2]);
    y += (gp::CONTROL_DP + 16.0) * d;
    // Room under the dots for the menu to open into.
    y += 250.0 * d;
    let result = m.result.clone();
    let l = cx.card(y, &[plain_row("Tap the dots to open a menu."), plain_row(&result)]);
    l.bottom() + SIDE_DP * d
}

fn bars_tab(cx: &mut Cx, _m: &Model, mut y: f32) -> f32 {
    let d = cx.d();
    let specs = samples::top_bar_specs();
    let text_w = cx.w(values::TOPBAR_OPENED_TEXT, Role::Button);
    // The two headers on a card, so their titles read on the picture.
    let plate = Rect::new(8.0 * d, y, cx.screen.w - 16.0 * d, 2.0 * gp::HEADER_ROW_DP * d);
    if cx.seen(plate) {
        let pal = cx.theme.palette();
        if let Some(ui) = cx.ui.as_deref_mut() {
            ui.batch.rect(plate, Rgba::hex(pal.card), pal.r_card * d);
        }
    }
    for spec in &specs {
        let s = Screen { top_ins: y, ..cx.screen };
        let h = top_bar_layout(spec, &s, text_w);
        if cx.seen(Rect::new(0.0, y, 1.0, gp::HEADER_ROW_DP * d)) {
            if let Some(ui) = cx.ui.as_deref_mut() {
                draw_top_bar(ui, spec, &h);
            }
        }
        y += gp::HEADER_ROW_DP * d;
    }
    y += SIDE_DP * d;
    let l = cx.card(y, &[plain_row("The bar at the foot is this app's own.")]);
    l.bottom() + SIDE_DP * d
}

fn fields_tab(cx: &mut Cx, m: &Model, mut y: f32) -> f32 {
    let d = cx.d();
    let said = if m.search_text.is_empty() { String::from("Tap the magnifier at the top.") } else { format!("You typed: {}", m.search_text) };
    let l = cx.card(y, &[plain_row(&said)]);
    y = l.bottom() + SIDE_DP * d;
    let seg = segmented(SIDE_DP * d + 6.0 * d, y + 6.0 * d, values::SEGMENT_W_DP * d, values::SEGMENTS.len(), d);
    // On a card, so its words read on the picture.
    let plate = Rect::new(SIDE_DP * d, y, values::SEGMENT_W_DP * d + 12.0 * d, gp::SEG_H_DP * d + 12.0 * d);
    if cx.seen(plate) {
        let pal = cx.theme.palette();
        if let Some(ui) = cx.ui.as_deref_mut() {
            ui.batch.rect(plate, Rgba::hex(pal.card), plate.h * 0.5);
        }
    }
    if cx.seen(seg.track) {
        if let Some(ui) = cx.ui.as_deref_mut() {
            draw_segmented(ui, &seg, &RANGE_WORDS, m.range);
        }
    }
    for i in 0..seg.n {
        cx.hit(Control::Segment(i), seg.taps[i]);
    }
    y += gp::SEG_H_DP * d + 12.0 * d + SIDE_DP * d;
    let ws: Vec<f32> = values::CHIPS.iter().map(|c| cx.w(c, Role::Chip)).collect();
    let row = chip_row(SIDE_DP * d, y, cx.screen.w, &ws, 0.0, d);
    if row.rects.first().is_some_and(|r| cx.seen(*r)) {
        if let Some(ui) = cx.ui.as_deref_mut() {
            draw_chips(ui, &row, &values::CHIPS, m.chip);
        }
    }
    for (i, r) in row.rects.iter().enumerate() {
        cx.hit(Control::Chip(i), *r);
    }
    y += gp::SEG_H_DP * d + SIDE_DP * d;
    // The slider on a card like the rows, so its track reads over the picture.
    let plate = Rect::new(SIDE_DP * d, y, cx.screen.w - 2.0 * SIDE_DP * d, 44.0 * d + 16.0 * d);
    if cx.seen(plate) {
        let pal = cx.theme.palette();
        if let Some(ui) = cx.ui.as_deref_mut() {
            ui.batch.rect(plate, Rgba::hex(pal.card), pal.r_card * d);
        }
    }
    let touch = Rect::new(plate.x + 16.0 * d, plate.y + 8.0 * d, plate.w - 32.0 * d, 44.0 * d);
    if cx.seen(touch) {
        if let Some(ui) = cx.ui.as_deref_mut() {
            draw_slider(ui, touch, &Slider { frac: m.slider, from_right: false, held: false });
        }
    }
    cx.hit(Control::Slider, touch);
    plate.y + plate.h + SIDE_DP * d
}

fn toasts_tab(cx: &mut Cx, m: &Model, mut y: f32) -> f32 {
    let d = cx.d();
    let left = SIDE_DP * d;
    let step = (gp::BTN_MAIN_DP + 12.0) * d;
    cx.button(Control::ShowMessage, "Show message", ButtonKind::Tinted, false, ButtonSize::Main, left, y);
    y += step;
    cx.button(Control::ShowMessageAction, "Show message with action", ButtonKind::Tinted, false, ButtonSize::Main, left, y);
    y += step + 4.0 * d;
    // The progress pieces on a card, so they read on the picture.
    let plate = Rect::new(SIDE_DP * d, y, cx.screen.w - 2.0 * SIDE_DP * d, 112.0 * d);
    let pal = cx.theme.palette();
    if cx.seen(plate) {
        if let Some(ui) = cx.ui.as_deref_mut() {
            ui.batch.rect(plate, Rgba::hex(pal.card), pal.r_card * d);
        }
    }
    let (spin, bar) = holo_glass::bars::progress_layout(cx.screen.w * 0.5, plate.y + 14.0 * d + gp::SPINNER_LARGE_DP * d * 0.5, d);
    if cx.seen(bar) {
        let phase = cx.phase;
        if let Some(ui) = cx.ui.as_deref_mut() {
            if m.spinner {
                draw_progress(ui, &Progress::Spinner, spin, phase);
            }
            draw_progress(ui, &Progress::Bar { frac: values::PROGRESS_FRAC }, bar, 0.0);
        }
    }
    y = plate.y + plate.h + SIDE_DP * d;
    cx.button(Control::StartSpinner, "Start spinner", ButtonKind::Quiet, false, ButtonSize::Main, left, y);
    y += step;
    cx.button(Control::StopSpinner, "Stop spinner", ButtonKind::Quiet, false, ButtonSize::Main, left, y);
    y += step;
    y + SIDE_DP * d
}

// Silence the unused imports of the helpers other screens may need.
#[allow(dead_code)]
fn _keep(_: &Screen) {
    let _ = (round_button, text_capsule, tick_rect, draw_tick, draw_label, draw_note);
}
