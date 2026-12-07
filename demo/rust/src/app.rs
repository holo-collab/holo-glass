//! The demo's app logic: what is on screen, what a touch does, and the frames it asks for. No
//! Android in here, so the host's picture tests run the very code the phone runs.

use std::collections::VecDeque;

use crate::screens::{content_top, display_controls, display_rows, draw_display_controls, page, Control, Cx, Model, Tab, SIZES};
use holo_glass::bars::{
    draw_search_field, draw_tab_bar, draw_toast, draw_top_bar, draw_top_bar_scrolled, search_layout, tab_bar_layout, toast_hit, toast_layout, SearchField, SearchHit, TabBar, TabItem, Toast, ToastHit, TopBar,
};
use holo_glass::frame_clock::FrameClock;
use holo_glass::glass_parts::{self as gp, HeaderKind, TextDialog};
use holo_glass::controls::{capsule, draw_capsule_icons, Glyph};
use holo_glass::icons::{draw_icon, Icon, LineIcon};
use holo_glass::palette::Role;
use holo_glass::ui_parts::label_baseline;
use holo_glass::lists::{draw_list, list_layout, List, ListHit, ListLayout, ListPlace};
use holo_glass::modal::{in_gesture_strip, route, Route};
use holo_glass::motion::{Channel, Motion};
use holo_glass::overlays::{
    alert_layout, draw_alert, draw_menu, draw_sheet_with, draw_text_entry, menu_layout, sheet_layout, text_entry_hit, text_entry_layout, Alert, AlertHit, AlertLayout, Menu, MenuHit, MenuLayout, Sheet, SheetHit, SheetLayout,
    TextEntry, TextHit,
};
use holo_glass::samples::{self, values};
use holo_glass::screen::Screen;
use holo_glass::theme::{Look, Theme, ThemeMode};
use holo_glass::ui::Ui;
use holo_glass_draw::batch::Batch;
use holo_glass_draw::{Rect, Rgba};
use holo_glass_platform::render::Renderer;
use holo_glass_platform::Gl;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TouchKind {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Search,
    Dialog,
}

/// What the phone's typing line has to do: where it lies, what it holds, what colours it wears.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldRequest {
    pub field: Field,
    pub show: bool,
    pub focus: bool,
    pub reset: bool,
    pub rect: Rect,
    pub text: String,
    pub hint: String,
    pub text_ink: u32,
    pub hint_ink: u32,
}

/// What opens over the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Display,
    Sheet,
    Alert,
    Notice,
    Rename,
    List,
    Menu,
}

impl Overlay {
    fn channel(self) -> Channel {
        if self == Overlay::Menu { Channel::Menu } else { Channel::Sheet }
    }
}

/// Where an open overlay's parts are.
enum Lay {
    Sheet(SheetLayout),
    Alert(AlertLayout),
    Text(TextDialog),
    List(ListLayout),
    Menu(MenuLayout),
}

impl Lay {
    fn shape(&self) -> Rect {
        match self {
            Lay::Sheet(l) => l.shape(),
            Lay::Alert(l) => l.shape(),
            Lay::Text(l) => l.panel,
            Lay::List(l) => l.frame.panel,
            Lay::Menu(l) => l.shape(),
        }
    }
}

/// What a finger went down on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Nothing,
    Tab(usize),
    Page(Control),
    Search(SearchHit),
    Toast(ToastHit),
    OutsideClose,
    Sheet(SheetHit),
    Alert(AlertHit),
    Text(TextHit),
    List(ListHit),
    Menu(MenuHit),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    None,
    Page,
    List,
    Slider,
    /// A drag that began in the system's Back-gesture strip: the system's, not the page's.
    Edge,
}

struct Touch {
    target: Target,
    down: (f32, f32),
    last_y: f32,
    drag: Drag,
    down_now: bool,
    edge: bool,
}

/// Classic's tab strip is this high above the gesture inset (Holo Manga's `tab_bar_height`), in dp.
const CLASSIC_BAR_DP: f32 = 56.0;
/// How long a message stays, in seconds of the frame clock.
const TOAST_SECONDS: f32 = 3.0;
/// A finger must move this far (dp) before it is a drag and not a tap.
const SLOP_DP: f32 = 8.0;

pub struct DemoApp {
    model: Model,
    screen: Screen,
    motion: Motion,
    clock: FrameClock,
    scroll: [f32; 7],
    list_scroll: f32,
    /// Open now (what touches go to) and drawn now (it stays drawn while it closes).
    overlay: Option<Overlay>,
    shown: Option<Overlay>,
    /// A message: how long it has been up, and which kind is still drawn.
    toast: Option<(bool, f32)>,
    toast_shown: Option<bool>,
    toast_geo: Option<(Rect, Option<Rect>)>,
    phase: f32,
    /// An input changed what is drawn: the next frame draws.
    redraw: bool,
    /// The frame just stepped has something to draw.
    draw_wanted: bool,
    touch: Touch,
    press_at: (f32, f32),
    /// The page's controls as last laid out, and whether something has changed since.
    hits: Vec<(Control, Rect)>,
    hits_stale: bool,
    content_h: f32,
    reduce_touched: bool,
    search_focus: bool,
    search_wait: bool,
    search_refocus: bool,
    search_sent: Option<[i32; 4]>,
    dialog_sent: Option<[i32; 4]>,
    pending: VecDeque<FieldRequest>,
    native_text: bool,
    gesture: Option<(f32, f32)>,
    bars_sent: Option<bool>,
}

fn alert_spec(o: Overlay) -> Alert<'static> {
    if o == Overlay::Notice {
        Alert { title: "Saved", message: "Your change is kept.", cancel: None, go: "OK", danger: false }
    } else {
        // A shorter message than the kit's sample, so it fits its box in whole on a narrow phone.
        Alert { title: values::ALERT_TITLE, message: "They will be removed from this device.", cancel: Some(values::ALERT_CANCEL), go: values::ALERT_GO, danger: true }
    }
}

fn text_spec<'a>(text: &'a str, hint: &'a str) -> TextEntry<'a> {
    TextEntry { title: values::TEXT_TITLE, message: values::TEXT_MESSAGE, text, hint, error: false, cancel: values::TEXT_CANCEL, go: values::TEXT_GO }
}

fn display_spec(modern: bool) -> Sheet<'static> {
    let rows: &'static [&'static str] = if modern { &["Look", "Theme", "Frosted glass", "Reduce motion"] } else { &["Look", "Frosted glass", "Reduce motion"] };
    debug_assert_eq!(rows.len(), display_rows(modern).len());
    Sheet { title: "Display", rows, chosen: None, cancel: Some("Done") }
}

fn sheet_spec(chosen: usize) -> Sheet<'static> {
    Sheet { title: values::SHEET_TITLE, rows: &values::SHEET_ROWS, chosen: Some(chosen), cancel: Some(values::SHEET_CANCEL) }
}

fn round4(r: Rect) -> [i32; 4] {
    [r.x.round() as i32, r.y.round() as i32, r.w.round() as i32, r.h.round() as i32]
}

impl DemoApp {
    pub fn new(d: f32) -> DemoApp {
        let mut motion = Motion::new();
        motion.place(Channel::TabX, 0.0);
        DemoApp {
            model: Model::new(),
            screen: Screen { d, ..Screen::default() },
            motion,
            clock: FrameClock::default(),
            scroll: [0.0; 7],
            list_scroll: 0.0,
            overlay: None,
            shown: None,
            toast: None,
            toast_shown: None,
            toast_geo: None,
            phase: 0.0,
            redraw: true,
            draw_wanted: false,
            touch: Touch { target: Target::Nothing, down: (0.0, 0.0), last_y: 0.0, drag: Drag::None, down_now: false, edge: false },
            press_at: (0.0, 0.0),
            hits: Vec::new(),
            hits_stale: true,
            content_h: 0.0,
            reduce_touched: false,
            search_focus: false,
            search_wait: false,
            search_refocus: false,
            search_sent: None,
            dialog_sent: None,
            pending: VecDeque::new(),
            native_text: false,
            gesture: None,
            bars_sent: None,
        }
    }

    // ---- what the host tells the app ----

    /// The phone draws typed words itself (its typing line lies over the field); the host's
    /// pictures draw them here.
    pub fn set_native_text(&mut self, on: bool) {
        self.native_text = on;
        self.redraw = true;
    }

    /// The screen's refresh rate, when the host knows it.
    pub fn set_display_rate(&mut self, hz: f32) {
        if hz > 1.0 {
            self.clock.set_period(1.0 / hz);
        }
    }

    /// The width of the system's own Back-gesture strip at each side edge, in pixels.
    pub fn set_gesture_insets(&mut self, left: f32, right: f32) {
        self.gesture = Some((left, right));
    }

    /// Asks for one more picture (letters still being made).
    pub fn ask_redraw(&mut self) {
        self.redraw = true;
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        self.screen.w = w;
        self.screen.h = h;
        self.relayout();
    }

    pub fn set_insets(&mut self, top: f32, bottom: f32) {
        self.screen.top_ins = top;
        self.screen.bot_ins = bottom;
        self.relayout();
    }

    pub fn set_keyboard(&mut self, h: f32) {
        self.screen.keyboard_h = h.max(0.0);
        self.relayout();
        self.sync_fields();
    }

    /// The phone's light or dark, and its Reduce motion (which the Reduce motion switch starts at).
    pub fn set_system(&mut self, dark: bool, reduce_motion: bool) {
        self.model.system_dark = dark;
        if !self.reduce_touched {
            self.model.reduce_motion = reduce_motion;
        }
        self.retheme();
    }

    fn relayout(&mut self) {
        self.hits_stale = true;
        self.redraw = true;
    }

    fn retheme(&mut self) {
        let t = self.theme();
        self.motion.set_theme(&t);
        self.relayout();
    }

    // ---- what the tests and the picture path ask ----

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn tab(&self) -> Tab {
        self.model.tab
    }

    pub fn theme(&self) -> Theme {
        self.model.theme()
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn motion(&self) -> &Motion {
        &self.motion
    }

    pub fn overlay(&self) -> Option<Overlay> {
        self.overlay
    }

    pub fn scroll(&self) -> f32 {
        self.scroll[self.model.tab.index()]
    }

    /// Every control of this screen as laid out now, in pixels on the screen (some may be
    /// scrolled out of sight).
    pub fn controls(&mut self) -> Vec<(Control, Rect)> {
        self.ensure_hits();
        let mut out = self.hits.clone();
        out.push((Control::Display, self.gear_rect()));
        if self.overlay == Some(Overlay::Display) {
            if let Lay::Sheet(l) = self.overlay_lay(Overlay::Display) {
                out.extend(display_controls(&l.rows, self.model.look == Look::Modern, self.screen.d));
            }
        }
        if self.model.tab == Tab::Fields {
            out.push((Control::SearchButton, search_layout(&self.screen, false, 0.0).button));
        }
        out
    }

    pub fn control_rect(&mut self, c: Control) -> Option<Rect> {
        self.controls().into_iter().find(|(k, _)| *k == c).map(|(_, r)| r)
    }

    /// Where the message stands now (the words guessed when nothing has been drawn yet).
    pub fn toast_rect(&self) -> Option<Rect> {
        self.toast.map(|(action, _)| self.toast_geo.unwrap_or_else(|| self.toast_rects(action, None)).0)
    }

    /// The open piece's shape, as laid out now.
    pub fn modal_rect(&mut self) -> Option<Rect> {
        self.overlay.map(|o| self.overlay_lay(o).shape())
    }

    // ---- laying the page out ----

    fn theme_now(&self) -> Theme {
        self.model.theme()
    }

    /// Where scrolling content stops when scrolled to the end: 16 dp above the bar.
    fn viewport_bottom(&self) -> f32 {
        self.bar_top() - 16.0 * self.screen.d
    }

    /// The top of the tab bar. As in Holo Manga: Modern's is a floating bar with the page passing
    /// behind it; Classic's is a solid strip along the foot of the screen.
    pub fn bar_top(&self) -> f32 {
        if self.theme().modern() {
            tab_bar_layout(Tab::ALL.len(), &self.screen).top()
        } else {
            self.screen.h - self.screen.bot_ins - CLASSIC_BAR_DP * self.screen.d
        }
    }

    /// One tab's cell in the bar, for taps.
    pub fn tab_cell(&self, i: usize) -> Rect {
        if self.theme().modern() {
            gp::bar_item(tab_bar_layout(Tab::ALL.len(), &self.screen).bar, i, Tab::ALL.len(), self.screen.d)
        } else {
            let w = self.screen.w / Tab::ALL.len() as f32;
            let top = self.bar_top();
            Rect::new(i as f32 * w, top, w, self.screen.h - top)
        }
    }

    fn tab_at(&self, x: f32, y: f32) -> Option<usize> {
        if self.theme().modern() {
            tab_bar_layout(Tab::ALL.len(), &self.screen).hit(x, y, self.screen.d)
        } else if y >= self.bar_top() {
            Some(((x / (self.screen.w / Tab::ALL.len() as f32)) as usize).min(Tab::ALL.len() - 1))
        } else {
            None
        }
    }

    fn max_scroll(&self) -> f32 {
        (content_top(&self.screen) + self.content_h - self.viewport_bottom()).max(0.0)
    }

    /// Lays the page out again without drawing (words measured at a fixed width per letter) when
    /// something changed since the last layout. A drawn frame lays it out with the real words.
    fn ensure_hits(&mut self) {
        for _ in 0..2 {
            if !self.hits_stale {
                return;
            }
            let (theme, i) = (self.theme_now(), self.model.tab.index());
            let top = content_top(&self.screen) - self.scroll[i];
            let mut cx = Cx::new(None, theme, self.screen, 0.0);
            let bottom = page(&mut cx, &self.model, top);
            self.hits = std::mem::take(&mut cx.hits);
            self.content_h = bottom - top;
            self.hits_stale = false;
            self.clamp_scroll();
        }
    }

    fn clamp_scroll(&mut self) {
        let i = self.model.tab.index();
        let s = self.scroll[i].clamp(0.0, self.max_scroll());
        if s != self.scroll[i] {
            self.scroll[i] = s;
            self.hits_stale = true;
            self.redraw = true;
        }
    }

    // ---- the open piece ----

    fn menu_anchor(&mut self) -> Rect {
        self.control_rect(Control::MenuButton).unwrap_or_else(|| Rect::new(self.screen.w - 16.0 * self.screen.d - 44.0 * self.screen.d, self.screen.top_ins, 44.0 * self.screen.d, 44.0 * self.screen.d))
    }

    fn overlay_layout(&self, o: Overlay, anchor: Rect) -> Lay {
        let s = self.screen;
        match o {
            Overlay::Display => Lay::Sheet(sheet_layout(&display_spec(self.model.look == Look::Modern), &s)),
            Overlay::Sheet => Lay::Sheet(sheet_layout(&sheet_spec(self.model.sheet_choice), &s)),
            Overlay::Alert | Overlay::Notice => Lay::Alert(alert_layout(&alert_spec(o), &s)),
            Overlay::Rename => Lay::Text(text_entry_layout(&text_spec("", values::TEXT_HINT), &s)),
            Overlay::List => {
                let words = samples::ListWords::new();
                let cur = self.model.list_current;
                let line = |i: usize| {
                    let mut l = words.line(i);
                    l.current = i == cur;
                    l
                };
                let list = List { title: values::LIST_TITLE, count: values::LIST_COUNT, rows: values::LIST_ROWS, line: &line, scroll: 0.0 };
                Lay::List(list_layout(&list, ListPlace::Sheet, &s))
            }
            Overlay::Menu => {
                let items = samples::menu_items();
                let bar_top = self.bar_top();
                Lay::Menu(menu_layout(&Menu { items: &items }, anchor, values::MENU_W_DP * s.d, &s, Some(bar_top)))
            }
        }
    }

    /// The open piece's layout from where the page has its controls now.
    fn overlay_lay(&mut self, o: Overlay) -> Lay {
        let anchor = if o == Overlay::Menu { self.menu_anchor() } else { Rect::default() };
        self.overlay_layout(o, anchor)
    }

    fn open_overlay(&mut self, o: Overlay) {
        self.overlay = Some(o);
        self.shown = Some(o);
        if o == Overlay::Rename {
            self.model.rename_text = values::TEXT_VALUE.to_string();
        }
        if o == Overlay::List {
            self.list_scroll = 0.0;
        }
        self.motion.aim(o.channel(), 1.0);
        self.redraw = true;
        self.sync_fields();
    }

    fn close_overlay(&mut self) {
        if let Some(o) = self.overlay.take() {
            self.motion.aim(o.channel(), 0.0);
            self.redraw = true;
            self.sync_fields();
        }
    }

    /// The system's Back: closes what is open. False when nothing is.
    pub fn back(&mut self) -> bool {
        if self.overlay.is_some() {
            self.close_overlay();
            true
        } else if self.model.search_open {
            self.close_search();
            true
        } else {
            false
        }
    }

    // ---- search ----

    fn open_search(&mut self) {
        self.model.search_open = true;
        self.search_focus = true;
        self.search_wait = true;
        self.motion.aim(Channel::Search, 1.0);
        self.relayout();
        self.sync_fields();
    }

    fn close_search(&mut self) {
        self.model.search_open = false;
        self.search_focus = false;
        self.search_wait = false;
        self.motion.aim(Channel::Search, 0.0);
        self.relayout();
        self.sync_fields();
    }

    /// Where the phone's search line goes: the field between its Back mark and its cross.
    fn search_line(&self) -> Rect {
        let l = search_layout(&self.screen, !self.model.search_text.is_empty(), 0.0);
        let d = self.screen.d;
        let right = l.clear.map_or(l.field.x + l.field.w - gp::TEXT_FIELD_PAD_DP * d, |c| c.x);
        let x = l.field.x + 44.0 * d;
        Rect::new(x, l.field.y, (right - x).max(8.0 * d), l.field.h)
    }

    fn inks(&self) -> (u32, u32) {
        let pal = self.theme().palette();
        (pal.text & 0xFFFFFF, pal.sub & 0xFFFFFF)
    }

    /// Tells the phone's typing lines where the app's fields are, when that changed.
    fn sync_fields(&mut self) {
        let (text_ink, hint_ink) = self.inks();
        // The dialog's field.
        let want = (self.overlay == Some(Overlay::Rename)).then(|| match self.overlay_lay(Overlay::Rename) {
            Lay::Text(t) => t.field,
            _ => Rect::default(),
        });
        match (want, self.dialog_sent) {
            (Some(f), None) => {
                self.dialog_sent = Some(round4(f));
                let text = self.model.rename_text.clone();
                self.pending.push_back(FieldRequest { field: Field::Dialog, show: true, focus: true, reset: true, rect: f, text, hint: values::TEXT_HINT.to_string(), text_ink, hint_ink });
            }
            (Some(f), Some(old)) if round4(f) != old => {
                self.dialog_sent = Some(round4(f));
                let text = self.model.rename_text.clone();
                self.pending.push_back(FieldRequest { field: Field::Dialog, show: true, focus: false, reset: false, rect: f, text, hint: values::TEXT_HINT.to_string(), text_ink, hint_ink });
            }
            (None, Some(_)) => {
                self.dialog_sent = None;
                self.pending.push_back(FieldRequest { field: Field::Dialog, show: false, focus: false, reset: false, rect: Rect::default(), text: String::new(), hint: String::new(), text_ink, hint_ink });
            }
            _ => {}
        }
        // The search line: not before the field has grown out of its button.
        let grown = !self.theme().modern() || self.motion.reduced || self.motion.form(Channel::Search) >= 0.98;
        let want = (self.model.search_open && grown).then(|| self.search_line());
        match (want, self.search_sent) {
            (Some(f), None) => {
                self.search_sent = Some(round4(f));
                self.search_wait = false;
                self.search_refocus = false;
                self.pending.push_back(self.search_request(f, true));
            }
            (Some(f), Some(old)) if round4(f) != old || self.search_refocus => {
                let focus = self.search_refocus || self.search_focus;
                self.search_sent = Some(round4(f));
                self.search_refocus = false;
                self.pending.push_back(self.search_request(f, focus));
            }
            (None, Some(_)) if !self.model.search_open => {
                self.search_sent = None;
                self.pending.push_back(FieldRequest { field: Field::Search, show: false, focus: false, reset: false, rect: Rect::default(), text: String::new(), hint: String::new(), text_ink, hint_ink });
            }
            _ => {}
        }
    }

    fn search_request(&self, rect: Rect, focus: bool) -> FieldRequest {
        let (text_ink, hint_ink) = self.inks();
        FieldRequest { field: Field::Search, show: true, focus, reset: false, rect, text: self.model.search_text.clone(), hint: values::SEARCH_HINT.to_string(), text_ink, hint_ink }
    }

    /// What the phone's keyboard typed into a field.
    pub fn text_changed(&mut self, f: Field, text: &str) {
        match f {
            Field::Search => {
                let had = !self.model.search_text.is_empty();
                self.model.search_text = text.to_string();
                if had != !text.is_empty() {
                    self.relayout();
                    self.sync_fields();
                }
            }
            Field::Dialog => self.model.rename_text = text.to_string(),
        }
        self.hits_stale = true;
        self.redraw = true;
    }

    /// The keyboard's Done: the dialog's OK, or the search's Search (the keyboard goes, the field stays).
    pub fn text_done(&mut self, f: Field) {
        match f {
            Field::Dialog => {
                if self.overlay == Some(Overlay::Rename) {
                    self.activate(Target::Text(TextHit::Go));
                }
            }
            Field::Search => {
                if self.model.search_open {
                    self.search_focus = false;
                    let r = self.search_line();
                    let req = self.search_request(r, false);
                    self.pending.push_back(req);
                    self.redraw = true;
                }
            }
        }
    }

    pub fn take_field_request(&mut self) -> Option<FieldRequest> {
        self.pending.pop_front()
    }

    /// The page's lightness when it changed since the host was last told: the phone's bar icons
    /// follow it.
    pub fn take_system_bars(&mut self) -> Option<bool> {
        let dark = self.theme().dark();
        (self.bars_sent != Some(dark)).then(|| {
            self.bars_sent = Some(dark);
            dark
        })
    }

    // ---- touch ----

    fn target_at(&mut self, x: f32, y: f32) -> Target {
        let d = self.screen.d;
        if let Some(o) = self.overlay {
            let lay = self.overlay_lay(o);
            if route(Some(lay.shape()), x, y) == Route::Close {
                return Target::OutsideClose;
            }
            if let (Overlay::Display, Lay::Sheet(l)) = (o, &lay) {
                let controls = display_controls(&l.rows, self.model.look == Look::Modern, d);
                if let Some((c, _)) = controls.iter().find(|(_, r)| r.contains(x, y)) {
                    return Target::Page(*c);
                }
            }
            return match &lay {
                Lay::Sheet(l) => l.hit(x, y).map_or(Target::Nothing, Target::Sheet),
                Lay::Alert(l) => l.hit(x, y).map_or(Target::Nothing, Target::Alert),
                Lay::Text(l) => text_entry_hit(l, x, y).map_or(Target::Nothing, Target::Text),
                Lay::List(l) => l.hit(x, y, self.list_scroll).map_or(Target::Nothing, Target::List),
                Lay::Menu(l) => l.hit(x, y).map_or(Target::Nothing, Target::Menu),
            };
        }
        // A plain tap in the system's gesture strip works (as in Holo Manga): the system only takes a
        // swipe that starts there, and then cancels the touch.
        if self.toast.is_some() {
            let (pill, action) = self.toast_geo.unwrap_or_else(|| self.toast_rects(self.toast.map_or(false, |t| t.0), None));
            if let Some(h) = toast_hit(&pill, action, x, y) {
                return Target::Toast(h);
            }
        }
        if !self.model.search_open && self.gear_rect().contains(x, y) {
            return Target::Page(Control::Display);
        }
        if self.model.tab == Tab::Fields {
            let l = search_layout(&self.screen, !self.model.search_text.is_empty(), 0.0);
            if let Some(h) = l.hit(self.model.search_open, x, y) {
                return if h == SearchHit::Button { Target::Page(Control::SearchButton) } else { Target::Search(h) };
            }
        }
        if let Some(i) = self.tab_at(x, y) {
            return Target::Tab(i);
        }
        // The page: only what shows between the header and the tab bar.
        let (top, bottom) = (content_top(&self.screen) - 8.0 * d, self.bar_top());
        if y >= top && y < bottom {
            self.ensure_hits();
            if let Some((c, _)) = self.hits.iter().rev().find(|(_, r)| r.contains(x, y)) {
                return Target::Page(*c);
            }
        }
        Target::Nothing
    }

    /// The round gear button at the right of the title bar (on Fields, left of the magnifier).
    pub fn gear_rect(&self) -> Rect {
        let d = self.screen.d;
        let cy = gp::header_cy(self.screen.top_ins, d);
        let right = if self.model.tab == Tab::Fields { search_layout(&self.screen, false, 0.0).button.x - 8.0 * d } else { self.screen.w - gp::SIDE_DP * d };
        capsule(right, cy, 1, d).rect
    }

    /// Where the message and its action go (the words measured, when the drawing did it).
    fn toast_rects(&self, action: bool, measured: Option<(f32, f32)>) -> (Rect, Option<Rect>) {
        let d = self.screen.d;
        let spec = samples::toast_spec(action);
        let (tw, aw) = measured.unwrap_or((values::TOAST_TEXT.chars().count() as f32 * 7.0 * d, values::TOAST_ACTION.chars().count() as f32 * 7.0 * d));
        toast_layout(&spec, &self.screen, Some(self.bar_top() - 4.0 * self.screen.d), tw, aw)
    }

    pub fn touch(&mut self, kind: TouchKind, x: f32, y: f32) {
        let d = self.screen.d;
        match kind {
            TouchKind::Down => {
                let target = self.target_at(x, y);
                let edge = in_gesture_strip(x, self.screen.w, self.gesture, d);
                self.touch = Touch { target, down: (x, y), last_y: y, drag: Drag::None, down_now: true, edge };
                if let Target::Page(c) = target {
                    if c == Control::Slider && !edge {
                        self.set_slider(x);
                        self.touch.drag = Drag::Slider;
                    }
                    if c.is_glass() {
                        self.press_at = (x, y);
                        self.motion.press(true, true);
                    }
                }
                self.motion.set_touch(Some((x, y)));
                self.redraw = true;
            }
            TouchKind::Move => {
                if !self.touch.down_now {
                    return;
                }
                match self.touch.drag {
                    Drag::Slider => self.set_slider(x),
                    Drag::None => {
                        let (dx, dy) = (x - self.touch.down.0, y - self.touch.down.1);
                        if dx.hypot(dy) > SLOP_DP * d {
                            self.motion.press(false, false);
                            self.motion.set_touch(None);
                            self.touch.drag = match (self.overlay, self.touch.target) {
                                _ if self.touch.edge => Drag::Edge,
                                (None, Target::Tab(_) | Target::Toast(_) | Target::Search(_)) => Drag::None,
                                (None, _) => Drag::Page,
                                (Some(Overlay::List), Target::List(_)) => Drag::List,
                                _ => Drag::None,
                            };
                            self.touch.last_y = self.touch.down.1;
                        }
                    }
                    _ => {}
                }
                match self.touch.drag {
                    Drag::Page => {
                        let dy = y - self.touch.last_y;
                        let i = self.model.tab.index();
                        self.scroll[i] = self.scroll[i] - dy;
                        self.hits_stale = true;
                        self.ensure_hits();
                        self.clamp_scroll();
                        self.redraw = true;
                    }
                    Drag::List => {
                        let dy = y - self.touch.last_y;
                        let max = match self.overlay_lay(Overlay::List) {
                            Lay::List(l) => l.max_scroll,
                            _ => 0.0,
                        };
                        self.list_scroll = (self.list_scroll - dy).clamp(0.0, max);
                        self.redraw = true;
                    }
                    _ => {}
                }
                self.touch.last_y = y;
            }
            TouchKind::Up => {
                if !self.touch.down_now {
                    return;
                }
                self.touch.down_now = false;
                self.motion.press(false, false);
                self.motion.set_touch(None);
                self.redraw = true;
                if self.touch.drag == Drag::None {
                    let now = self.target_at(x, y);
                    if now == self.touch.target {
                        self.activate(now);
                    }
                }
                self.touch.drag = Drag::None;
            }
            TouchKind::Cancel => {
                self.touch.down_now = false;
                self.touch.drag = Drag::None;
                self.motion.press(false, false);
                self.motion.set_touch(None);
                self.redraw = true;
            }
        }
    }

    fn set_slider(&mut self, x: f32) {
        if let Some((_, r)) = self.hits.iter().find(|(c, _)| *c == Control::Slider) {
            self.model.slider = holo_glass::controls::slider_value_at(*r, x, false);
            self.redraw = true;
        }
    }

    fn select_tab(&mut self, i: usize) {
        if self.model.search_open && Tab::ALL[i] != Tab::Fields {
            self.close_search();
            self.motion.place(Channel::Search, 0.0);
        }
        self.model.tab = Tab::ALL[i];
        self.motion.aim(Channel::TabX, i as f32);
        self.relayout();
    }

    fn show_toast(&mut self, action: bool) {
        self.toast = Some((action, 0.0));
        self.toast_shown = Some(action);
        self.motion.aim(Channel::Toast, 1.0);
        self.redraw = true;
    }

    fn activate(&mut self, t: Target) {
        match t {
            Target::Nothing | Target::Sheet(SheetHit::Inside) | Target::Alert(AlertHit::Inside) | Target::Text(TextHit::Inside) | Target::List(ListHit::Empty) | Target::Menu(MenuHit::Inside) => {}
            Target::Tab(i) => self.select_tab(i),
            Target::Page(c) => self.page_action(c),
            Target::Search(h) => match h {
                SearchHit::Cancel => self.close_search(),
                SearchHit::Clear => {
                    self.model.search_text.clear();
                    self.relayout();
                    self.search_focus = true;
                    self.search_refocus = true;
                    self.sync_fields();
                    // The phone's line is emptied by a request with the new (empty) text.
                    let r = self.search_line();
                    let req = self.search_request(r, true);
                    self.pending.push_back(req);
                }
                SearchHit::Field => {
                    self.search_focus = true;
                    self.search_refocus = true;
                    self.sync_fields();
                }
                SearchHit::Button => self.open_search(),
            },
            Target::Toast(_) => {
                self.toast = None;
                self.motion.aim(Channel::Toast, 0.0);
                self.redraw = true;
            }
            Target::OutsideClose => self.close_overlay(),
            Target::Sheet(SheetHit::Row(_)) if self.overlay == Some(Overlay::Display) => {}
            Target::Sheet(SheetHit::Row(i)) => {
                self.model.sheet_choice = i;
                self.model.result = format!("Sorted by: {}", values::SHEET_ROWS[i]);
                self.relayout();
                self.close_overlay();
            }
            Target::Sheet(SheetHit::Cancel) => self.close_overlay(),
            Target::Alert(AlertHit::Cancel) => self.close_overlay(),
            Target::Alert(AlertHit::Go) => {
                self.model.result = if self.overlay == Some(Overlay::Notice) { "Saved: your change is kept.".to_string() } else { "Three items removed (made up).".to_string() };
                self.relayout();
                self.close_overlay();
            }
            Target::Text(TextHit::Cancel) => self.close_overlay(),
            Target::Text(TextHit::Go) => {
                self.model.result = format!("Renamed to: {}", self.model.rename_text);
                self.relayout();
                self.close_overlay();
            }
            Target::Text(TextHit::Field) => {
                let rect = match self.overlay_lay(Overlay::Rename) {
                    Lay::Text(t) => t.field,
                    _ => Rect::default(),
                };
                self.pending.push_back(FieldRequest {
                    field: Field::Dialog,
                    show: true,
                    focus: true,
                    reset: false,
                    rect,
                    text: self.model.rename_text.clone(),
                    hint: values::TEXT_HINT.to_string(),
                    text_ink: self.inks().0,
                    hint_ink: self.inks().1,
                });
            }
            Target::List(ListHit::Row(i)) => {
                self.model.list_current = i;
                self.model.result = format!("{} {} chosen.", values::LIST_NAME, i + 1);
                self.relayout();
                self.close_overlay();
            }
            Target::List(ListHit::Close) => self.close_overlay(),
            Target::Menu(MenuHit::Item(i)) => {
                self.model.result = format!("Picked: {}", values::MENU_LABELS[i]);
                self.relayout();
                self.close_overlay();
            }
        }
    }

    fn page_action(&mut self, c: Control) {
        let m = &mut self.model;
        match c {
            Control::Look(i) => {
                m.look = if i == 0 { Look::Modern } else { Look::Classic };
                self.retheme();
            }
            Control::Theme(i) => {
                m.mode = [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark][i.min(2)];
                self.retheme();
            }
            Control::Display => self.open_overlay(Overlay::Display),
            Control::Frosted => {
                m.frosted = !m.frosted;
                self.retheme();
            }
            Control::ReduceMotion => {
                m.reduce_motion = !m.reduce_motion;
                self.reduce_touched = true;
                self.retheme();
            }
            Control::PlainButton(_) | Control::Capsule(_) | Control::Slider => {}
            Control::Switch(i) => m.switches[i.min(3)] = !m.switches[i.min(3)],
            Control::Row(i) => match i {
                1 => m.size = (m.size + 1) % SIZES.len(),
                2 => m.hints = !m.hints,
                3 => m.offline = !m.offline,
                4 => m.compact = !m.compact,
                _ => {}
            },
            Control::OpenList => self.open_overlay(Overlay::List),
            Control::OpenSheet => self.open_overlay(Overlay::Sheet),
            Control::OpenAlert => self.open_overlay(Overlay::Alert),
            Control::OneButtonAlert => self.open_overlay(Overlay::Notice),
            Control::Rename => self.open_overlay(Overlay::Rename),
            Control::MenuButton => self.open_overlay(Overlay::Menu),
            Control::SearchButton => self.open_search(),
            Control::Segment(i) => m.range = i,
            Control::Chip(i) => m.chip = i,
            Control::ShowMessage => self.show_toast(false),
            Control::ShowMessageAction => self.show_toast(true),
            Control::StartSpinner => m.spinner = true,
            Control::StopSpinner => m.spinner = false,
        }
        self.relayout();
    }

    // ---- frames ----

    /// One display frame, stamped `frame_ns`: steps the motion by the display's own time. Says
    /// whether another frame is wanted.
    pub fn step_frame(&mut self, frame_ns: i64) -> bool {
        let dt = self.clock.dt_from_frame_time(frame_ns);
        self.motion.step(dt);
        if self.model.spinner {
            self.phase += dt;
        }
        if let Some((action, age)) = self.toast {
            let age = age + dt;
            if age >= TOAST_SECONDS {
                self.toast = None;
                self.motion.aim(Channel::Toast, 0.0);
            } else {
                self.toast = Some((action, age));
            }
        }
        if self.toast.is_none() && self.toast_shown.is_some() && self.motion.goal(Channel::Toast) == 0.0 && self.motion.form(Channel::Toast) <= 0.003 {
            self.toast_shown = None;
            self.toast_geo = None;
            self.redraw = true;
        }
        if let Some(o) = self.shown {
            let ch = o.channel();
            if self.overlay.is_none() && self.motion.goal(ch) == 0.0 && self.motion.form(ch) <= 0.003 {
                self.shown = None;
                self.redraw = true;
            }
        }
        if self.search_wait {
            self.sync_fields();
        }
        self.draw_wanted = self.redraw || self.motion.moving();
        self.redraw = false;
        self.needs_frame()
    }

    /// Something moves (a spring, a spinner, a message waiting to go), or an input asked for a picture.
    pub fn needs_frame(&self) -> bool {
        self.redraw || self.motion.moving() || self.toast.is_some()
    }

    /// The frame just stepped has a picture to draw (and says so once).
    pub fn take_draw(&mut self) -> bool {
        std::mem::take(&mut self.draw_wanted)
    }

    // ---- drawing ----

    pub fn draw(&mut self, gl: &Gl, r: &mut Renderer, batch: &mut Batch) {
        let theme = self.theme();
        let pal = theme.palette();
        let d = self.screen.d;
        let tab = self.model.tab;
        let scroll = self.scroll[tab.index()];
        self.motion.set_theme(&theme);
        self.motion.begin_frame(tab.index() as u64 + 1, scroll);
        batch.clear();
        r.begin_frame();
        holo_glass_draw::batch::set_square(pal.square);
        r.press = self.motion.glass_press(self.press_at, self.touch.down_now, d);
        let (w, h) = (self.screen.w, self.screen.h);
        batch.rect(Rect::new(0.0, 0.0, w, h), Rgba::hex(pal.bg), 0.0);
        let screen = self.screen;
        let native = self.native_text;
        let top = content_top(&screen) - scroll;
        // Modern: the busy picture is the page, scrolling behind every piece (it starts under the
        // header). Classic is flat and keeps its plain page.
        if theme.modern() {
            let y0 = content_top(&screen) - 8.0 * d - scroll;
            for k in 0..8 {
                let ty = y0 + k as f32 * h;
                if ty >= h {
                    break;
                }
                if ty + h > 0.0 {
                    let from = batch.len();
                    holo_glass::samples::page::sample_page(batch, w, h, d);
                    let to = batch.len();
                    batch.map_range(from, to, |mut i| {
                        i.rect[1] += ty;
                        i
                    });
                }
            }
        }
        let phase = self.phase;
        let mut toast_geo = self.toast_geo;
        let bar_top = self.bar_top();
        let gear = self.gear_rect();
        let open_lay = self.shown.map(|o| (o, self.overlay_lay(o)));
        let (hits, bottom) = {
            let mut ui = Ui { gl, r: &mut *r, batch: &mut *batch, theme, screen, motion: &mut self.motion };
            let mut cx = Cx::new(Some(&mut ui), theme, screen, phase);
            let bottom = page(&mut cx, &self.model, top);
            let hits = std::mem::take(&mut cx.hits);
            drop(cx);
            // The header: its title goes once the page has come under it.
            let head = TopBar { kind: HeaderKind::Tab, title: tab.label(), icons: &[], text: None };
            let hl = holo_glass::bars::top_bar_layout(&head, &screen, 0.0);
            let grow = ui.motion.form(Channel::Search);
            if tab == Tab::Fields {
                if scroll < 4.0 * d && grow < 0.05 {
                    draw_top_bar(&mut ui, &head, &hl);
                }
                let sl = search_layout(&screen, !self.model.search_text.is_empty(), 0.0);
                let (text, hint) = if native { ("", "") } else { (self.model.search_text.as_str(), values::SEARCH_HINT) };
                draw_search_field(&mut ui, &SearchField { text, hint, focused: self.search_focus && !native }, &sl, grow);
            } else if scroll < 4.0 * d {
                draw_top_bar(&mut ui, &head, &hl);
            } else {
                draw_top_bar_scrolled(&mut ui, &head, &hl);
            }
            // The gear at the right of the title bar (it goes while the search field is open).
            if !(tab == Tab::Fields && grow >= 0.05) {
                let cap = capsule(gear.x + gear.w, gp::header_cy(screen.top_ins, d), 1, d);
                let fill = ui.theme.control_fill();
                ui.batch.mark_controls();
                draw_capsule_icons(&mut ui, &cap, &[Glyph::Icon(Icon::Line(LineIcon::Gear))], fill);
            }
            let items: Vec<TabItem> = Tab::ALL.iter().map(|t| TabItem { label: t.bar_label(!theme.modern()), icon: t.icon() }).collect();
            if theme.modern() {
                draw_tab_bar(&mut ui, &TabBar { items: &items, chosen: tab.index() }, &tab_bar_layout(items.len(), &screen));
            } else {
                draw_classic_bar(&mut ui, bar_top, tab);
            }
            // A message, above the tab bar.
            if let Some(action) = self.toast_shown {
                let spec = samples::toast_spec(action);
                let em = holo_glass::palette::Role::Chip;
                let tw = holo_glass::controls::label_w(&mut ui, spec.text, em);
                let aw = holo_glass::controls::label_w(&mut ui, spec.action.unwrap_or(""), em);
                let (pill, act) = toast_layout(&spec, &screen, Some(bar_top - 4.0 * d), tw, aw);
                toast_geo = Some((pill, act));
                let form = ui.motion.form(Channel::Toast);
                if theme.modern() {
                    draw_toast(&mut ui, &spec, pill, act, form);
                } else {
                    draw_classic_toast(&mut ui, &spec, pill, act, form);
                }
            }
            // What is open over everything.
            if let Some((o, lay)) = open_lay {
                draw_overlay(&mut ui, &self.model, self.list_scroll, native, o, lay);
            }
            (hits, bottom)
        };
        self.toast_geo = toast_geo;
        self.hits = hits;
        self.content_h = bottom - top;
        self.hits_stale = false;
        r.draw(gl, batch, (w as i32, h as i32));
        self.clamp_scroll();
    }
}

/// The open piece: the dim and the piece itself, as far open as its channel says.
fn draw_overlay(ui: &mut Ui, model: &Model, list_scroll: f32, native: bool, o: Overlay, lay: Lay) {
    let form = ui.motion.form(o.channel());
    match lay {
        Lay::Sheet(l) if o == Overlay::Display => {
            let modern = model.look == Look::Modern;
            draw_sheet_with(ui, &display_spec(modern), &l, form, |ui| draw_display_controls(ui, &l.rows, model));
        }
        Lay::Sheet(l) => draw_sheet_with(ui, &sheet_spec(model.sheet_choice), &l, form, |_| {}),
        Lay::Alert(l) => draw_alert(ui, &alert_spec(o), &l, form),
        Lay::Text(l) => {
            let (text, hint) = if native { ("", "") } else { (model.rename_text.as_str(), values::TEXT_HINT) };
            draw_text_entry(ui, &text_spec(text, hint), &l, form);
        }
        Lay::List(l) => {
            let words = samples::ListWords::new();
            let cur = model.list_current;
            let line = |i: usize| {
                let mut x = words.line(i);
                x.current = i == cur;
                x
            };
            let list = List { title: values::LIST_TITLE, count: values::LIST_COUNT, rows: values::LIST_ROWS, line: &line, scroll: list_scroll.clamp(0.0, l.max_scroll) };
            draw_list(ui, &list, &l, ListPlace::Sheet, form);
        }
        Lay::Menu(l) => {
            let items = samples::menu_items();
            draw_menu(ui, &Menu { items: &items }, &l, form);
        }
    }
}

/// Classic's tab strip, as Holo Manga draws it: a solid strip to the foot of the screen with a
/// line along its top, the chosen tab marked by a 2 dp accent line, icons and words in the accent
/// (chosen) or grey.
fn draw_classic_bar(ui: &mut Ui, top: f32, tab: Tab) {
    let (pal, d) = (ui.pal(), ui.d());
    let (w, h) = (ui.screen.w, ui.screen.h);
    ui.batch.rect(Rect::new(0.0, top, w, h - top), Rgba::hex(pal.bar), 0.0);
    ui.batch.rect(Rect::new(0.0, top, w, d), Rgba::hex(pal.div), 0.0);
    let tw = w / Tab::ALL.len() as f32;
    let em = pal.px(Role::NavLabel, d);
    for (i, t) in Tab::ALL.iter().enumerate() {
        let (x0, active) = (i as f32 * tw, *t == tab);
        let cx = x0 + tw * 0.5;
        if active {
            ui.batch.rect(Rect::new(x0, top, tw, 2.0 * d), Rgba::hex(pal.accent), 0.0);
        }
        let col = Rgba::hex(if active { pal.accent } else { pal.sub });
        draw_icon(ui.batch, t.icon(), cx, top + 20.0 * d, 22.0 * d, col, false);
        let label = t.bar_label(true);
        let lw = ui.r.measure(label, em, tw - 4.0 * d, pal.weight(Role::NavLabel));
        ui.r.text(ui.gl, ui.batch, label, x0 + (tw - lw) * 0.5, top + 47.0 * d, em, tw - 4.0 * d, col, pal.weight(Role::NavLabel));
    }
}

/// Classic's message, as Holo Manga draws it: a square box in the toast colour with an accent
/// outline, the words inside and, when there is a button, its word in the accent behind a thin
/// divider. Appears whole.
fn draw_classic_toast(ui: &mut Ui, t: &Toast, pill: Rect, action: Option<Rect>, form: f32) {
    if form <= 0.003 {
        return;
    }
    let (pal, d) = (ui.pal(), ui.d());
    ui.batch.rect(pill, Rgba::hex(pal.toast).with_alpha(0.95), 0.0);
    ui.batch.outline(pill, Rgba::hex(pal.accent), 0.0, d);
    let em = pal.px(Role::Chip, d);
    let stop = action.map_or(pill.x + pill.w - 14.0 * d, |a| a.x - 8.0 * d);
    ui.r.text(ui.gl, ui.batch, t.text, pill.x + 14.0 * d, label_baseline(pill.y, pill.h, em), em, (stop - pill.x - 14.0 * d).max(8.0), Rgba::hex(pal.text), pal.weight(Role::Chip));
    if let (Some(a), Some(label)) = (action, t.action) {
        ui.batch.line(a.x, a.y + 4.0 * d, a.x, a.y + a.h - 4.0 * d, d, Rgba::hex(pal.accent).with_alpha(0.5));
        let w = ui.r.measure(label, em, a.w, pal.weight(Role::Button));
        ui.r.text(ui.gl, ui.batch, label, a.x + (a.w - w) * 0.5, label_baseline(a.y, a.h, em), em, a.w, Rgba::hex(pal.accent), pal.weight(Role::Button));
    }
}
