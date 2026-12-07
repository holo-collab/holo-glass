//! The demo's app logic: what is on screen, what a touch does, and the frames it asks for. No
//! Android in here, so the host's picture tests run the very code the phone runs.

use crate::screens::Tab;
use holo_glass::bars::{draw_tab_bar, tab_bar_layout, TabBar, TabItem};
use holo_glass::frame_clock::FrameClock;
use holo_glass::motion::{Channel, Motion};
use holo_glass::samples::page::sample_page;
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

pub struct DemoApp {
    screen: Screen,
    look: Look,
    mode: ThemeMode,
    system_dark: bool,
    frosted: bool,
    reduce_motion: bool,
    tab: Tab,
    motion: Motion,
    clock: FrameClock,
    /// An input changed what is drawn: the next frame draws.
    redraw: bool,
    /// The frame just stepped has something to draw.
    draw_wanted: bool,
    /// Where a touch went down on the tab bar, until it comes up.
    tab_down: Option<usize>,
    native_text: bool,
    gesture: Option<(f32, f32)>,
    bars_sent: Option<bool>,
}

impl DemoApp {
    pub fn new(d: f32) -> DemoApp {
        let mut motion = Motion::new();
        motion.place(Channel::TabX, 0.0);
        DemoApp {
            screen: Screen { d, ..Screen::default() },
            look: Look::Modern,
            mode: ThemeMode::System,
            system_dark: true,
            frosted: true,
            reduce_motion: false,
            tab: Tab::Buttons,
            motion,
            clock: FrameClock::default(),
            redraw: true,
            draw_wanted: false,
            tab_down: None,
            native_text: false,
            gesture: None,
            bars_sent: None,
        }
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn theme(&self) -> Theme {
        Theme { look: self.look, mode: self.mode, system_dark: self.system_dark, frosted: self.frosted, reduce_motion: self.reduce_motion }
    }

    /// The phone draws typed words itself (its typing line lies over the field); the host's
    /// pictures draw them here.
    pub fn set_native_text(&mut self, on: bool) {
        self.native_text = on;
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
        self.redraw = true;
    }

    pub fn set_insets(&mut self, top: f32, bottom: f32) {
        self.screen.top_ins = top;
        self.screen.bot_ins = bottom;
        self.redraw = true;
    }

    pub fn set_keyboard(&mut self, h: f32) {
        self.screen.keyboard_h = h.max(0.0);
        self.redraw = true;
    }

    pub fn set_system(&mut self, dark: bool, reduce_motion: bool) {
        self.system_dark = dark;
        self.reduce_motion = reduce_motion;
        self.motion.set_theme(&self.theme());
        self.redraw = true;
    }

    pub fn touch(&mut self, kind: TouchKind, x: f32, y: f32) {
        let bar = tab_bar_layout(Tab::ALL.len(), &self.screen);
        match kind {
            TouchKind::Down => self.tab_down = bar.hit(x, y, self.screen.d),
            TouchKind::Up => {
                if let (Some(was), Some(now)) = (self.tab_down.take(), bar.hit(x, y, self.screen.d)) {
                    if was == now {
                        self.tab = Tab::ALL[now];
                        self.motion.aim(Channel::TabX, now as f32);
                    }
                }
            }
            TouchKind::Cancel => self.tab_down = None,
            TouchKind::Move => {}
        }
        self.redraw = true;
    }

    /// The system's Back: closes what is open. False when nothing is.
    pub fn back(&mut self) -> bool {
        false
    }

    pub fn text_changed(&mut self, _f: Field, _text: &str) {}

    pub fn text_done(&mut self, _f: Field) {}

    /// One display frame, stamped `frame_ns`: steps the motion by the display's own time. Says
    /// whether another frame is wanted.
    pub fn step_frame(&mut self, frame_ns: i64) -> bool {
        let dt = self.clock.dt_from_frame_time(frame_ns);
        self.motion.step(dt);
        self.draw_wanted = self.redraw || self.motion.moving();
        self.redraw = false;
        self.needs_frame()
    }

    /// Something moves, or an input asked for a picture.
    pub fn needs_frame(&self) -> bool {
        self.redraw || self.motion.moving()
    }

    /// The frame just stepped has a picture to draw (and says so once).
    pub fn take_draw(&mut self) -> bool {
        std::mem::take(&mut self.draw_wanted)
    }

    pub fn draw(&mut self, gl: &Gl, r: &mut Renderer, batch: &mut Batch) {
        let theme = self.theme();
        let pal = theme.palette();
        self.motion.set_theme(&theme);
        self.motion.begin_frame(self.tab.index() as u64 + 1, 0.0);
        batch.clear();
        r.begin_frame();
        holo_glass_draw::batch::set_square(pal.square);
        let (w, h, d) = (self.screen.w, self.screen.h, self.screen.d);
        batch.rect(Rect::new(0.0, 0.0, w, h), Rgba::hex(pal.bg), 0.0);
        sample_page(batch, w, h, d);
        {
            let mut ui = Ui { gl, r: &mut *r, batch: &mut *batch, theme, screen: self.screen, motion: &mut self.motion };
            let items: Vec<TabItem> = Tab::ALL.iter().map(|t| TabItem { label: t.label(), icon: t.icon() }).collect();
            draw_tab_bar(&mut ui, &TabBar { items: &items, chosen: self.tab.index() }, &tab_bar_layout(items.len(), &self.screen));
        }
        r.draw(gl, batch, (w as i32, h as i32));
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

    pub fn take_field_request(&mut self) -> Option<FieldRequest> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use holo_glass::bars::tab_bar_layout;
    use holo_glass::glass_parts::bar_item;

    const PHONE: (f32, f32, f32) = (1080.0, 2520.0, 2.625);

    fn app() -> DemoApp {
        let mut a = DemoApp::new(PHONE.2);
        a.resize(PHONE.0, PHONE.1);
        a.set_insets(24.0 * PHONE.2, 16.0 * PHONE.2);
        a
    }

    /// Steps 120 Hz frames until nothing is asked for, or two seconds have passed.
    fn settle(a: &mut DemoApp, t: &mut i64) -> bool {
        for _ in 0..240 {
            *t += 8_333_333;
            if !a.step_frame(*t) {
                return true;
            }
        }
        false
    }

    #[test]
    fn a_new_app_needs_one_frame_then_rests() {
        let mut a = app();
        assert!(a.needs_frame(), "a new app must ask for its first frame");
        let mut t = 1_000_000_000i64;
        assert!(settle(&mut a, &mut t), "still asking for frames after two seconds");
        assert!(!a.needs_frame());
    }

    #[test]
    fn tapping_a_tab_moves_the_mark_and_frames_stop_after() {
        let mut a = app();
        let mut t = 1_000_000_000i64;
        assert!(settle(&mut a, &mut t));
        let bar = tab_bar_layout(Tab::ALL.len(), &a.screen());
        let cell = bar_item(bar.bar, 3, Tab::ALL.len(), PHONE.2);
        let (x, y) = (cell.x + cell.w * 0.5, cell.y + cell.h * 0.5);
        a.touch(TouchKind::Down, x, y);
        a.touch(TouchKind::Up, x, y);
        assert!(a.needs_frame(), "a tap on a tab must ask for frames");
        assert!(settle(&mut a, &mut t), "the mark never came to rest");
        assert_eq!(a.tab(), Tab::ALL[3]);
        assert!(!a.needs_frame());
    }

    #[test]
    fn back_with_nothing_open_is_not_used() {
        let mut a = app();
        assert!(!a.back());
    }
}
