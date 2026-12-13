//! Modern's motion: every moving thing is one spring, stepped by real elapsed time, so the whole
//! app moves the same way (the approved "Subtle" glass mockup's `Spring` and `S` table).
//! Classic has no motion. The app keeps drawing frames only while `Motion::moving` says so and
//! stops when everything has settled, so an idle app costs nothing. Everything that moves is
//! held in one `Motion` the app owns and passes in; nothing lives in thread-locals.

use crate::theme::Theme;
use holo_glass_platform::render::GlassPress;

/// The strength of the glass look the springs were tuned at (0.38 is Subtle).
pub const K: f32 = 0.38;

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a * (1.0 - t) + b * t
}

/// The mockup's `sstep`: 0 up to `a`, 1 from `b`, smooth between.
pub fn sstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A step is never longer than this; a longer frame is split so every host follows the same
/// curve at 60 Hz and at 120 Hz.
const MAX_STEP: f32 = 1.0 / 240.0;
/// `Motion::advance` steps at 60 Hz, matching desktop frames; `Spring::step` splits each into `MAX_STEP`.
const ADVANCE_STEP: f32 = 1.0 / 60.0;

/// `(stiffness, damping at full strength)` of each kind of motion.
pub mod preset {
    pub const MENU: (f32, f32) = (300.0, 25.0);
    pub const PAGE: (f32, f32) = (260.0, 27.0);
    /// Sheets and dialogs: the menu's spring.
    pub const SHEET: (f32, f32) = MENU;
    /// The message pill: the same stiffness, critically damped so it never bounces.
    pub const TOAST: (f32, f32) = (300.0, 34.641_016);
    /// The reader's and the player's bars: quick and critically damped, so they never bounce.
    pub const HUD: (f32, f32) = (420.0, 40.987_803);
    pub const TAB_X: (f32, f32) = (560.0, 12.5);
    pub const MINI: (f32, f32) = (300.0, 28.0);
    pub const PRESS: (f32, f32) = (700.0, 34.0);
    pub const SCALE: (f32, f32) = (520.0, 22.0);
    /// A mouse's light: quick and never bouncing (the damping is critical).
    pub const HOVER: (f32, f32) = (1000.0, 63.0);
    /// Fast lift-up when a finger touches or a tab switch starts; gentle settle back into rest.
    pub const MARK_LIFT_RISE: (f32, f32) = (500.0, 44.721_36);
    /// A tab mark swelling into its lens and settling back: critically damped so it lingers
    /// smoothly while landing before melting back into the flat capsule (~160 ms).
    pub const MARK_LIFT: (f32, f32) = (420.0, 40.987_803);
}

/// One value chasing a target: `x` is where it is, `v` how fast it is going, `to` where it heads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
    pub to: f32,
    k: f32,
    c: f32,
}

impl Spring {
    pub fn new(at: f32, (k, c): (f32, f32)) -> Spring {
        Spring { x: at, v: 0.0, to: at, k, c }
    }

    /// The damping in use: the approved (slightly springy) value scaled by the look's strength,
    /// or, with reduced motion, just past critical so nothing bounces.
    pub fn damping(&self, reduced: bool) -> f32 {
        let crit = 2.0 * self.k.sqrt();
        if reduced { crit * 1.05 } else { crit + (self.c - crit) * K }
    }

    /// Moves on by `dt` seconds. Returns whether it is still moving (false once it has settled
    /// on its target). The mockup's own step, repeated for long frames.
    pub fn step(&mut self, dt: f32, reduced: bool) -> bool {
        if dt <= 0.0 {
            return self.is_moving();
        }
        let n = (dt / MAX_STEP - 1e-3).ceil().max(1.0) as u32;
        let h = dt / n as f32;
        let c = self.damping(reduced);
        for _ in 0..n {
            self.v += (-self.k * (self.x - self.to) - c * self.v) * h;
            self.x += self.v * h;
            if (self.x - self.to).abs() < 0.0008 && self.v.abs() < 0.01 {
                self.x = self.to;
                self.v = 0.0;
                return false;
            }
        }
        true
    }

    /// Aims at a new target; it moves on the next steps.
    pub fn go(&mut self, to: f32) {
        self.to = to;
    }

    pub fn is_moving(&self) -> bool {
        self.x != self.to || self.v != 0.0
    }
}

// ---- the glass menu growing out of its button ----

/// The glass menu at one moment of its growth: one shape (place, size and corner all move
/// together), thicker as it grows, forming by its bend and tint in the first tenth, its words
/// arriving after 55%. `m` is the menu spring (0 the button, 1 the menu); closing is the same
/// function with the spring heading back. Reduced motion shows the finished menu in place and
/// only fades it. (The mockup's `shapes()`.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuShape {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// How far the glass has formed, 0..1 (the shader's `materialise`).
    pub materialise: f32,
    /// 1 to 1.5: bigger glass is thicker.
    pub thickness: f32,
    /// How visible the words are, 0..1.
    pub words: f32,
}

/// The menu's glass is drawn from this `materialise` on (before it, the button is all there is).
pub const MENU_DRAWN_FROM: f32 = 0.15;

pub fn menu_shape(m: f32, reduced: bool, from: [f32; 4], r_from: f32, to: [f32; 4], r_to: f32) -> MenuShape {
    let mm = if reduced { 1.0 } else { m };
    MenuShape {
        x: lerp(from[0], to[0], mm),
        y: lerp(from[1], to[1], mm),
        w: lerp(from[2], to[2], mm),
        h: lerp(from[3], to[3], mm),
        radius: lerp(r_from, r_to, mm.clamp(0.0, 1.0)),
        materialise: if reduced { m.clamp(0.0, 1.0) } else { sstep(0.0, 0.12, m) },
        thickness: 1.0 + 0.5 * m.clamp(0.0, 1.0),
        words: sstep(0.55, 1.0, m),
    }
}

/// How far the tab mark stretches while it travels, in dp: with its speed (dp a second), up to
/// 16 at full strength, scaled by the look's strength (about 6 dp). None with reduced motion.
pub fn tab_stretch(speed_dp_per_s: f32, reduced: bool) -> f32 {
    if reduced { 0.0 } else { (speed_dp_per_s.abs() * 0.012).min(16.0) * K }
}

/// Where the two pages are while one is replacing the other (`q` 0 to 1, the spring's place).
/// The mockup's numbers: the page that comes in slides from the right and fades in over the
/// first 60%; the one it covers drifts 28% of the width to the left and fades out between 10%
/// and 90%. Going back plays the same motion the other way. Reduced motion shows the new
/// page immediately.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSlide {
    pub old_dx: f32,
    pub old_a: f32,
    pub new_dx: f32,
    pub new_a: f32,
}

pub fn page_slide(q: f32, back: bool, reduced: bool, w: f32) -> PageSlide {
    let q = q.clamp(0.0, 1.0);
    if reduced {
        return PageSlide { old_dx: 0.0, old_a: 0.0, new_dx: 0.0, new_a: 1.0 };
    }
    let p = if back { 1.0 - q } else { q };
    let upper = ((1.0 - p) * w, sstep(0.0, 0.6, p));
    let lower = (-p * w * 0.28, 1.0 - sstep(0.1, 0.9, p));
    if back {
        PageSlide { old_dx: upper.0, old_a: upper.1, new_dx: lower.0, new_a: lower.1 }
    } else {
        PageSlide { old_dx: lower.0, old_a: lower.1, new_dx: upper.0, new_a: upper.1 }
    }
}

/// A tab's content dissolves in place, using elapsed time and the same smoothstep as page
/// fades. The incoming page is already visible at the start; loading never waits on motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TabEnter {
    elapsed: f32,
}

impl TabEnter {
    pub const DURATION: f32 = 0.25;

    pub fn start(&mut self) { self.elapsed = 0.0; }
    pub fn finish(&mut self) { self.elapsed = Self::DURATION; }
    pub fn is_moving(&self) -> bool { self.elapsed < Self::DURATION }

    pub fn step(&mut self, dt: f32) {
        self.elapsed = (self.elapsed + dt.max(0.0)).min(Self::DURATION);
        if Self::DURATION - self.elapsed < 1e-6 {
            self.finish();
        }
    }

    pub fn frame(&self) -> PageSlide {
        let q = sstep(0.0, Self::DURATION, self.elapsed);
        PageSlide { old_dx: 0.0, old_a: 1.0 - q, new_dx: 0.0, new_a: lerp(0.5, 1.0, q) }
    }
}

impl Default for TabEnter {
    fn default() -> Self { Self { elapsed: Self::DURATION } }
}

/// What shows of the bar while it shrinks to the current tab (`mn` 0 whole, 1 shrunk).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarParts {
    /// The other tabs' icons.
    pub others: f32,
    /// Every tab's word.
    pub labels: f32,
    /// The shrunk bar's own word.
    pub word: f32,
}

pub fn bar_parts(mn: f32) -> BarParts {
    BarParts { others: 1.0 - sstep(0.0, 0.45, mn), labels: 1.0 - sstep(0.0, 0.5, mn), word: sstep(0.5, 1.0, mn) }
}

/// The bar's box between the whole bar and the shrunk one. Reduced motion has no in-between.
pub fn bar_rect(mn: f32, full: [f32; 4], mini: [f32; 4], reduced: bool) -> [f32; 4] {
    if reduced {
        return if mn > 0.5 { mini } else { full };
    }
    let t = mn.clamp(-0.05, 1.05);
    [lerp(full[0], mini[0], t), lerp(full[1], mini[1], t), lerp(full[2], mini[2], t), lerp(full[3], mini[3], t)]
}

/// How many times slower motions run: 1 always in a release build; in a debug build the
/// number `HOLO_SLOWMO` holds.
pub(crate) fn slowmo_factor(debug: bool, value: Option<&str>) -> f32 {
    if !debug {
        return 1.0;
    }
    value.and_then(|v| v.parse().ok()).unwrap_or(1.0)
}

/// The kinds of motion the store holds one spring for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    /// A glass menu growing out of its button.
    Menu,
    /// The glass list from a control (a Settings row's value, a held cover): the menu's spring.
    Pop,
    /// One list inside a grown panel giving way to another (0 the old, 1 the new).
    Swap,
    /// A sheet or dialog opening (1) or closing (0).
    Sheet,
    /// The message pill.
    Toast,
    /// The tab bar's mark.
    TabX,
    /// The inline search's field growing out of its button (1) and back into it (0).
    Search,
}

const CHANNELS: [Channel; 7] = [Channel::Menu, Channel::Pop, Channel::Swap, Channel::Sheet, Channel::Toast, Channel::TabX, Channel::Search];

impl Channel {
    fn index(self) -> usize {
        self as usize
    }

    fn spring(self) -> Spring {
        match self {
            Channel::Menu | Channel::Pop | Channel::Search => Spring::new(0.0, preset::MENU),
            Channel::Swap => Spring::new(1.0, preset::HOVER),
            Channel::Sheet => Spring::new(0.0, preset::SHEET),
            Channel::Toast => Spring::new(0.0, preset::TOAST),
            Channel::TabX => Spring::new(0.0, preset::TAB_X),
        }
    }
}

/// How many knobs (and lifts) are kept; the oldest settled one is dropped past this.
const MAX_KNOBS: usize = 48;

#[derive(Clone, Debug, PartialEq)]
struct Knob {
    key: u64,
    spring: Spring,
}

/// A control's glass lift: it follows the pointer being held on the control and the control's
/// knob or thumb being on its way. The spring itself decides, as it is stepped, when the knob
/// has settled, so a control left alone goes back to plain even if nothing else is drawn.
#[derive(Clone, Debug, PartialEq)]
struct Lift {
    key: u64,
    spring: Spring,
    held: bool,
    follow: Option<u64>,
}

/// Everything that moves, in one place the app owns and passes in. The app asks `moving()` after
/// each frame and draws another only while it says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Motion {
    channels: [Spring; 7],
    /// Press light per control slot (0..1), and the slight growth under a press.
    pub press: Vec<Spring>,
    pub scale: Vec<Spring>,
    /// The light on the control under a mouse: coming in on the one it is on, going out on the
    /// one it just left (0..1 each).
    pub hover_in: Spring,
    pub hover_out: Spring,
    knobs: Vec<Knob>,
    /// How far each switch and segmented control is lifted into glass (0 plain, 1 glass).
    lifts: Vec<Lift>,
    /// Where the finger or mouse button is down (the page's own positions), if it is.
    down: Option<(f32, f32)>,
    /// Modern with Frosted glass on: switches and segmented controls may take on glass.
    lens: bool,
    page: u64,
    scroll: f32,
    /// Plain (no bounce, no morph) when the person or the system asks for less motion.
    pub reduced: bool,
    /// Classic: every channel sits on its goal at once.
    classic: bool,
    /// Testing only: real time no longer moves anything; `advance` does.
    pub frozen: bool,
    /// 1.0 normally; testing stretches time (a value of 10 runs ten times slower).
    pub slow: f32,
    /// A spinner is on screen this frame: the next `moving()` is true.
    hold: bool,
    pub tab_enter: TabEnter,
}

impl Default for Motion {
    fn default() -> Motion {
        Motion::new()
    }
}

impl Motion {
    pub fn new() -> Motion {
        Motion {
            channels: CHANNELS.map(Channel::spring),
            press: (0..5).map(|_| Spring::new(0.0, preset::PRESS)).collect(),
            scale: (0..5).map(|_| Spring::new(1.0, preset::SCALE)).collect(),
            hover_in: Spring::new(0.0, preset::HOVER),
            hover_out: Spring::new(0.0, preset::HOVER),
            knobs: Vec::with_capacity(MAX_KNOBS),
            lifts: Vec::with_capacity(MAX_KNOBS),
            down: None,
            lens: false,
            page: 0,
            scroll: 0.0,
            reduced: false,
            classic: false,
            frozen: false,
            // Testing only: HOLO_SLOWMO=10 runs every motion ten times slower (debug builds).
            slow: slowmo_factor(cfg!(debug_assertions), std::env::var("HOLO_SLOWMO").ok().as_deref()),
            hold: false,
            tab_enter: TabEnter::default(),
        }
    }

    /// Takes the look: Reduce motion, Classic (never moves) and whether glass lenses are on.
    /// Entering Classic puts every spring, knob and lift on its target at once.
    pub fn set_theme(&mut self, t: &Theme) {
        self.reduced = t.reduce_motion;
        self.lens = t.modern() && t.frosted;
        let was = self.classic;
        self.classic = !t.modern();
        if self.classic && !was {
            self.settle_all();
        }
        if self.reduced {
            // Reduced springs must not carry a bounce over from before: from rest they cannot overshoot.
            for s in self.springs_mut() {
                s.v = 0.0;
            }
            for n in &mut self.knobs {
                n.spring.v = 0.0;
            }
            for n in &mut self.lifts {
                n.spring.v = 0.0;
            }
        }
    }

    fn springs_mut(&mut self) -> impl Iterator<Item = &mut Spring> {
        self.channels.iter_mut().chain([&mut self.hover_in, &mut self.hover_out]).chain(self.press.iter_mut()).chain(self.scale.iter_mut())
    }

    fn springs(&self) -> impl Iterator<Item = &Spring> {
        self.channels.iter().chain([&self.hover_in, &self.hover_out]).chain(self.press.iter()).chain(self.scale.iter())
    }

    fn settle_all(&mut self) {
        for s in self.springs_mut() {
            s.x = s.to;
            s.v = 0.0;
        }
        for n in &mut self.knobs {
            n.spring.x = n.spring.to;
            n.spring.v = 0.0;
        }
        for n in &mut self.lifts {
            n.spring.x = n.spring.to;
            n.spring.v = 0.0;
        }
        self.tab_enter.finish();
    }

    /// Aims a channel at `goal`. Classic puts it there at once.
    pub fn aim(&mut self, ch: Channel, goal: f32) {
        let s = &mut self.channels[ch.index()];
        s.go(goal);
        if self.classic {
            s.x = goal;
            s.v = 0.0;
        }
    }

    /// Where a channel is, 0 to 1 (the tab mark's place is not clamped). Classic: the goal.
    pub fn form(&self, ch: Channel) -> f32 {
        let s = &self.channels[ch.index()];
        if self.classic {
            s.to
        } else if ch == Channel::TabX {
            s.x
        } else {
            s.x.clamp(0.0, 1.0)
        }
    }

    pub fn goal(&self, ch: Channel) -> f32 {
        self.channels[ch.index()].to
    }

    /// Puts a channel at `at` and at rest there at once (a piece that is simply there when it is
    /// first drawn, such as the tab mark on the tab the page opened on).
    pub fn place(&mut self, ch: Channel, at: f32) {
        let s = &mut self.channels[ch.index()];
        s.x = at;
        s.to = at;
        s.v = 0.0;
    }

    /// The channel has never been aimed anywhere: at 0, aimed at 0, at rest.
    pub fn untouched(&self, ch: Channel) -> bool {
        let s = &self.channels[ch.index()];
        s.x == 0.0 && s.to == 0.0 && s.v == 0.0
    }

    /// Turns the glass lens on or off for what is drawn next, and says what it was: pieces on a
    /// panel's own glass draw their buttons flat, because a lens there would show the page
    /// behind the panel. The caller puts it back.
    pub fn set_lens(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.lens, on)
    }

    pub fn spring(&self, ch: Channel) -> &Spring {
        &self.channels[ch.index()]
    }

    /// Called at the start of each frame's drawing: which page, and how far it is scrolled.
    /// Also forgets that a spinner was on screen.
    pub fn begin_frame(&mut self, page: u64, scroll: f32) {
        self.page = page;
        self.scroll = scroll;
        self.hold = false;
    }

    /// Where the pointer is held down this frame, if it is.
    pub fn set_touch(&mut self, down: Option<(f32, f32)>) {
        self.down = down;
    }

    /// A spinner is on screen: the next `moving()` is true, so the app draws the next frame.
    pub fn hold_frame(&mut self) {
        self.hold = true;
    }

    /// Aims the press springs: the glass lights at once, and grows 2.7% when `grow` (reduced
    /// motion keeps the light but not the growth).
    pub fn press(&mut self, on: bool, grow: bool) {
        let g = if on && grow && !self.reduced { 1.0 + 0.027 } else { 1.0 };
        self.press[0].go(if on { 1.0 } else { 0.0 });
        self.scale[0].go(g);
        if self.classic {
            self.settle_all();
        }
    }

    /// The press state the renderer needs (`d` is the screen density).
    pub fn glass_press(&self, at: (f32, f32), down: bool, d: f32) -> GlassPress {
        GlassPress { down, at, value: self.press[0].x, scale: self.scale[0].x, max_h: 200.0 * d }
    }

    pub fn lens_on(&self) -> bool {
        self.lens
    }

    /// Whether a control's knob should jump instead of slide: Reduce motion and Classic.
    fn plain(&self) -> bool {
        self.reduced || self.classic
    }

    /// Where a control that has `target` (0 or 1 for a switch, a place for a mark) is now. The
    /// control is found by where it sits on the page; the first time it is seen it is already at
    /// its target, and when the target changes it slides there with the tab mark's spring.
    pub fn knob_at(&mut self, x: f32, y: f32, target: f32) -> f32 {
        self.knob_state(x, y, target).0
    }

    fn knob_moving_now(knobs: &[Knob], key: u64) -> bool {
        knobs.iter().any(|n| n.key == key && n.spring.is_moving())
    }

    /// `knob_at`, and whether the knob is still on its way.
    pub fn knob_state(&mut self, x: f32, y: f32, target: f32) -> (f32, bool) {
        if self.plain() {
            return (target, false);
        }
        let key = knob_key(self.page, x, y, self.scroll);
        let i = match self.knobs.iter().position(|n| n.key == key) {
            Some(i) => i,
            None => {
                if self.knobs.len() >= MAX_KNOBS {
                    let at = self.knobs.iter().position(|n| !n.spring.is_moving()).unwrap_or(0);
                    self.knobs.remove(at);
                }
                self.knobs.push(Knob { key, spring: Spring::new(target, preset::TAB_X) });
                self.knobs.len() - 1
            }
        };
        let n = &mut self.knobs[i];
        if n.spring.to != target {
            n.spring.go(target);
        }
        (n.spring.x, n.spring.is_moving())
    }

    /// How far the control in `r` (x, y, w, h) is lifted into glass, 0 to 1: up while the pointer
    /// is held on it and while the knob or thumb at `follow` (its position, as given to `knob_at`)
    /// is on its way, back down after, with the mouse light's quick spring. Always 0 without the
    /// lens or with Reduce motion, and nothing is kept for a control that is at rest.
    pub fn lift_at(&mut self, r: (f32, f32, f32, f32), follow: Option<(f32, f32)>) -> f32 {
        self.lift_with(r, follow, false)
    }

    /// `lift_at`, and also up while `moving` (a piece that travels by its own spring, such as the
    /// tab bar's mark, tells it so here).
    pub fn lift_with(&mut self, r: (f32, f32, f32, f32), follow: Option<(f32, f32)>, moving: bool) -> f32 {
        if !self.lens {
            return 0.0;
        }
        self.lift_free(r, follow, moving)
    }

    /// `lift_with` for a motion that does not need the lens (a switch's knob swells under a finger
    /// and on its way whether Frosted glass is on or not; only what it is made of differs). Still 0
    /// with Reduce motion.
    pub fn lift_free(&mut self, r: (f32, f32, f32, f32), follow: Option<(f32, f32)>, moving: bool) -> f32 {
        self.lift_spring(r, follow, moving, preset::HOVER)
    }

    /// `lift_with` for a tab mark or a segmented control's thumb: the same lift, on its own gentler
    /// spring (`preset::MARK_LIFT`). `follow` is as for `lift_at`.
    pub fn lift_mark_follow(&mut self, r: (f32, f32, f32, f32), follow: Option<(f32, f32)>, moving: bool) -> f32 {
        if !self.lens {
            return 0.0;
        }
        self.lift_spring(r, follow, moving, preset::MARK_LIFT)
    }

    /// `lift_mark_follow` for a mark that is told by its owner when it moves (no follower).
    pub fn lift_mark(&mut self, r: (f32, f32, f32, f32), moving: bool) -> f32 {
        self.lift_mark_follow(r, None, moving)
    }

    fn lift_spring(&mut self, r: (f32, f32, f32, f32), follow: Option<(f32, f32)>, moving: bool, spring: (f32, f32)) -> f32 {
        if self.plain() {
            return 0.0;
        }
        let held = moving || self.down.is_some_and(|(px, py)| px >= r.0 && px <= r.0 + r.2 && py >= r.1 && py <= r.1 + r.3);
        let follow = follow.map(|(x, y)| knob_key(self.page, x, y, self.scroll));
        let target = if held || follow.is_some_and(|k| Motion::knob_moving_now(&self.knobs, k)) { 1.0 } else { 0.0 };
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (self.page, 0x6c69_6674u32, r.0.round() as i32, (r.1 + self.scroll).round() as i32).hash(&mut h);
            h.finish()
        };
        let k = &mut self.lifts;
        let i = match k.iter().position(|n| n.key == key) {
            Some(i) => i,
            None if target == 0.0 => return 0.0,
            None => {
                if k.len() >= MAX_KNOBS {
                    let at = k.iter().position(|n| !n.spring.is_moving()).unwrap_or(0);
                    k.remove(at);
                }
                k.push(Lift { key, spring: Spring::new(0.0, spring), held, follow });
                k.len() - 1
            }
        };
        let n = &mut k[i];
        n.held = held;
        n.follow = follow;
        if n.spring.to != target {
            n.spring.go(target);
        }
        n.spring.x.clamp(0.0, 1.0)
    }

    /// Steps every knob, then every lift (which looks at whether its knob has settled), by `dt`.
    /// True while any is still moving. Allocates nothing.
    fn step_knobs(&mut self, dt: f32) -> bool {
        let reduced = self.reduced;
        let mut any = false;
        for n in &mut self.knobs {
            if n.spring.is_moving() {
                any |= n.spring.step(dt, reduced);
            }
        }
        let knobs = &self.knobs;
        for n in &mut self.lifts {
            let keep = n.held || n.follow.is_some_and(|k| Motion::knob_moving_now(knobs, k));
            let target = if keep { 1.0 } else { 0.0 };
            if n.spring.to != target {
                n.spring.go(target);
            }
            if n.spring.is_moving() {
                any |= n.spring.step(dt, reduced);
            }
        }
        any
    }

    fn knobs_moving(&self) -> bool {
        self.knobs.iter().any(|n| n.spring.is_moving()) || self.lifts.iter().any(|n| n.spring.is_moving())
    }

    /// Steps every spring by `dt` real seconds (a frame's display time). Returns whether
    /// anything is still moving. A frozen motion (tests) ignores the clock.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.frozen {
            return self.moving();
        }
        let dt = dt.clamp(0.0, 0.1) / self.slow.max(0.01);
        self.step_exact(dt)
    }

    /// Steps by exactly `dt` seconds (no stretching, no clamp but the spring's own sub-steps).
    pub fn step_exact(&mut self, dt: f32) -> bool {
        if self.classic {
            self.settle_all();
            return self.moving();
        }
        let reduced = self.reduced;
        for s in self.springs_mut() {
            if s.is_moving() {
                s.step(dt, reduced);
            }
        }
        self.tab_enter.step(dt);
        self.step_knobs(dt);
        self.moving()
    }

    /// Testing: moves everything on by `ms` milliseconds of exact time, in 60 Hz steps, and
    /// freezes the clock so real time moves nothing.
    pub fn advance(&mut self, ms: f32) {
        self.frozen = true;
        let mut left = ms / 1000.0;
        while left > 1e-6 {
            let h = left.min(ADVANCE_STEP);
            self.step_exact(h);
            left -= h;
        }
    }

    /// True while any spring has not settled (or a spinner is on screen): the app keeps drawing
    /// frames while this is so, and none when it is not.
    pub fn moving(&self) -> bool {
        self.hold || self.tab_enter.is_moving() || self.springs().any(Spring::is_moving) || self.knobs_moving()
    }
}

fn knob_key(page: u64, x: f32, y: f32, scroll: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (page, x.round() as i32, (y + scroll).round() as i32).hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mockup's `Spring.step`, written out here as it is in the page, as the reference.
    fn mockup_step(x: &mut f32, v: &mut f32, to: f32, k: f32, c0: f32, dt: f32, reduced: bool) -> bool {
        let crit = 2.0 * k.sqrt();
        let c = if reduced { crit * 1.05 } else { crit + (c0 - crit) * 0.38 };
        *v += (-k * (*x - to) - c * *v) * dt;
        *x += *v * dt;
        if (*x - to).abs() < 0.0008 && v.abs() < 0.01 {
            *x = to;
            *v = 0.0;
            return false;
        }
        true
    }

    #[test]
    fn it_matches_the_mockup_step_for_step_on_a_fixed_time_step() {
        for (k, c) in [preset::MENU, preset::PAGE, preset::TAB_X, preset::MINI, preset::PRESS, preset::SCALE] {
            for reduced in [false, true] {
                let mut s = Spring::new(0.0, (k, c));
                s.go(1.0);
                let (mut x, mut v) = (0.0f32, 0.0f32);
                for i in 0..400 {
                    // All hosts use the 1/240 s sub-step so 60 Hz and 120 Hz follow the same curve.
                    let mut a = false;
                    for _ in 0..4 {
                        a = mockup_step(&mut x, &mut v, 1.0, k, c, 1.0 / 240.0, reduced);
                        if !a {
                            break;
                        }
                    }
                    let b = s.step(1.0 / 60.0, reduced);
                    assert_eq!(a, b, "k={k} step {i}");
                    assert!((s.x - x).abs() < 1e-6 && (s.v - v).abs() < 1e-5, "k={k} reduced={reduced} step {i}: {} vs {x}", s.x);
                }
            }
        }
    }

    #[test]
    fn every_spring_settles_on_its_target() {
        for (k, c) in [preset::MENU, preset::PAGE, preset::TAB_X, preset::MINI, preset::PRESS, preset::SCALE] {
            let mut s = Spring::new(0.0, (k, c));
            s.go(1.0);
            let mut frames = 0;
            while s.step(1.0 / 60.0, false) {
                frames += 1;
                assert!(frames < 600, "k={k} never settles");
            }
            assert_eq!(s.x, 1.0);
            assert!(!s.is_moving());
        }
    }

    #[test]
    fn reduced_motion_never_overshoots() {
        for (k, c) in [preset::MENU, preset::PAGE, preset::TAB_X, preset::MINI, preset::PRESS, preset::SCALE] {
            let mut s = Spring::new(0.0, (k, c));
            s.go(1.0);
            while s.step(1.0 / 60.0, true) {
                assert!(s.x <= 1.0 + 1e-4, "k={k}: reduced motion went past its target ({})", s.x);
            }
        }
    }

    #[test]
    fn at_subtle_the_springs_barely_bounce() {
        let mut s = Spring::new(0.0, preset::MENU);
        s.go(1.0);
        let mut peak = 0.0f32;
        while s.step(1.0 / 60.0, false) {
            peak = peak.max(s.x);
        }
        assert!(peak > 0.9 && peak < 1.05, "peak {peak}");
    }

    #[test]
    fn a_long_frame_gives_the_same_answer_as_short_ones() {
        let mut a = Spring::new(0.0, preset::PAGE);
        let mut b = a;
        a.go(1.0);
        b.go(1.0);
        a.step(0.05, false);
        for _ in 0..3 {
            b.step(0.05 / 3.0, false);
        }
        assert!((a.x - b.x).abs() < 0.01, "{} vs {}", a.x, b.x);
    }

    #[test]
    fn moving_turns_false_when_everything_settles() {
        let mut m = Motion::default();
        assert!(!m.moving());
        m.aim(Channel::Menu, 1.0);
        m.press[2].go(1.0);
        m.scale[2].go(1.027);
        assert!(m.moving());
        let mut frames = 0;
        while m.step(1.0 / 60.0) {
            frames += 1;
            assert!(frames < 600);
        }
        assert!(!m.moving());
        assert_eq!(m.spring(Channel::Menu).x, 1.0);
    }

    #[test]
    fn slow_motion_stretches_time() {
        let mut fast = Motion { slow: 1.0, ..Motion::default() };
        let mut slow = Motion { slow: 10.0, ..Motion::default() };
        fast.aim(Channel::Menu, 1.0);
        slow.aim(Channel::Menu, 1.0);
        for _ in 0..6 {
            fast.step(1.0 / 60.0);
            slow.step(1.0 / 60.0);
        }
        assert!(slow.spring(Channel::Menu).x < fast.spring(Channel::Menu).x * 0.3, "{} vs {}", slow.spring(Channel::Menu).x, fast.spring(Channel::Menu).x);
    }

    // ---- the glass menu growing out of its button (the mockup's `shapes()` menu) ----

    /// The mockup's numbers (from the page's own script, node): the button is 44 by 44 at
    /// (330, 52) with radius 22, the menu 232 by 208 at (142, 52) with radius 26.
    const FROM: [f32; 4] = [330.0, 52.0, 44.0, 44.0];
    const TO: [f32; 4] = [142.0, 52.0, 232.0, 208.0];

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn the_menu_is_the_button_at_the_start_and_the_menu_at_the_end() {
        let s0 = menu_shape(0.0, false, FROM, 22.0, TO, 26.0);
        assert_eq!([s0.x, s0.y, s0.w, s0.h, s0.radius], [330.0, 52.0, 44.0, 44.0, 22.0]);
        assert_eq!((s0.materialise, s0.thickness, s0.words), (0.0, 1.0, 0.0));
        let s1 = menu_shape(1.0, false, FROM, 22.0, TO, 26.0);
        assert_eq!([s1.x, s1.y, s1.w, s1.h, s1.radius], [142.0, 52.0, 232.0, 208.0, 26.0]);
        assert_eq!((s1.materialise, s1.thickness, s1.words), (1.0, 1.5, 1.0));
    }

    #[test]
    fn the_menu_shape_in_between_matches_the_mockup() {
        let s = menu_shape(0.25, false, FROM, 22.0, TO, 26.0);
        assert!(near(s.x, 283.0) && near(s.y, 52.0) && near(s.w, 91.0) && near(s.h, 85.0) && near(s.radius, 23.0), "{s:?}");
        assert!(near(s.materialise, 1.0) && near(s.thickness, 1.125) && near(s.words, 0.0), "the glass has formed and is thicker, no words yet: {s:?}");
        let s = menu_shape(0.55, false, FROM, 22.0, TO, 26.0);
        assert!(near(s.x, 226.6) && near(s.w, 147.4) && near(s.h, 134.2) && near(s.radius, 24.2), "{s:?}");
        assert!(near(s.thickness, 1.275) && near(s.words, 0.0), "words start after 55%: {s:?}");
        assert!(menu_shape(0.8, false, FROM, 22.0, TO, 26.0).words > 0.5);
    }

    #[test]
    fn the_glass_forms_in_the_first_tenth_by_its_bend_and_tint() {
        let m = |p| menu_shape(p, false, FROM, 22.0, TO, 26.0).materialise;
        assert_eq!(m(0.0), 0.0);
        assert!(m(0.06) > 0.4 && m(0.06) < 0.6, "{}", m(0.06));
        assert_eq!(m(0.12), 1.0);
    }

    #[test]
    fn reduced_motion_shows_the_menu_in_place_and_fades_it() {
        for (p, a) in [(0.0, 0.0), (0.25, 0.25), (0.55, 0.55), (1.0, 1.0)] {
            let s = menu_shape(p, true, FROM, 22.0, TO, 26.0);
            assert_eq!([s.x, s.y, s.w, s.h, s.radius], [142.0, 52.0, 232.0, 208.0, 26.0], "no morph at {p}");
            assert!(near(s.materialise, a), "a plain fade at {p}: {s:?}");
        }
    }

    #[test]
    fn closing_runs_the_same_shapes_backwards() {
        // The spring just heads for 0 instead of 1: the shape is a function of the spring only.
        let mut s = Spring::new(1.0, preset::MENU);
        s.go(0.0);
        let mut last = menu_shape(s.x, false, FROM, 22.0, TO, 26.0).w;
        while s.step(1.0 / 60.0, false) {
            last = menu_shape(s.x, false, FROM, 22.0, TO, 26.0).w;
        }
        assert!(near(last, 44.0) || last < 60.0);
        assert_eq!(menu_shape(s.x, false, FROM, 22.0, TO, 26.0).w, 44.0);
    }

    // ---- the tab bar ----

    #[test]
    fn the_tab_mark_stretches_with_speed_up_to_six_dp_and_not_at_all_when_reduced() {
        assert_eq!(tab_stretch(0.0, false), 0.0);
        assert!(tab_stretch(400.0, false) > 1.0 && tab_stretch(400.0, false) < 6.2);
        assert!((tab_stretch(100000.0, false) - 6.08).abs() < 0.01, "the cap is 16 x 0.38");
        assert_eq!(tab_stretch(-400.0, false), tab_stretch(400.0, false));
        assert_eq!(tab_stretch(400.0, true), 0.0);
    }

    #[test]
    fn the_bar_shrink_fades_the_other_tabs_first_and_brings_the_word_in_last() {
        let p = bar_parts(0.0);
        assert_eq!((p.others, p.labels, p.word), (1.0, 1.0, 0.0));
        let p = bar_parts(0.25);
        assert!(near(p.others, 0.417) && near(p.labels, 0.5) && near(p.word, 0.0), "{p:?}");
        let p = bar_parts(0.5);
        assert!(near(p.others, 0.0) && near(p.labels, 0.0) && near(p.word, 0.0));
        let p = bar_parts(1.0);
        assert_eq!((p.others, p.labels, p.word), (0.0, 0.0, 1.0));
    }

    #[test]
    fn the_bar_rectangle_goes_from_the_whole_bar_to_the_small_one() {
        let full = [20.0, 696.0, 350.0, 62.0];
        let mini = [20.0, 702.0, 62.0, 50.0];
        assert_eq!(bar_rect(0.0, full, mini, false), full);
        assert_eq!(bar_rect(1.0, full, mini, false), mini);
        let m = bar_rect(0.25, full, mini, false);
        assert!(near(m[0], 20.0) && near(m[1], 697.5) && near(m[2], 278.0) && near(m[3], 59.0), "{m:?}");
        // Reduced: no morph, it is simply one or the other.
        assert_eq!(bar_rect(0.25, full, mini, true), full);
        assert_eq!(bar_rect(0.75, full, mini, true), mini);
    }

    #[test]
    fn a_page_comes_in_from_the_right_while_the_old_one_drifts_left_and_fades() {
        let w = 1000.0;
        let start = page_slide(0.0, false, false, w);
        assert_eq!((start.old_dx, start.old_a, start.new_dx, start.new_a), (0.0, 1.0, w, 0.0));
        let end = page_slide(1.0, false, false, w);
        assert_eq!((end.old_dx, end.old_a, end.new_dx, end.new_a), (-280.0, 0.0, 0.0, 1.0), "the old one has drifted 28% and gone");
        let mid = page_slide(0.5, false, false, w);
        assert!(mid.old_dx < 0.0 && mid.old_dx > -280.0 && mid.new_dx > 0.0 && mid.new_dx < w);
        assert!(mid.old_a > 0.0 && mid.old_a < 1.0 && mid.new_a > 0.0);
    }

    #[test]
    fn going_back_is_the_same_motion_the_other_way() {
        let w = 1000.0;
        for q in [0.0, 0.2, 0.5, 0.8, 1.0] {
            let fwd = page_slide(1.0 - q, false, false, w);
            let back = page_slide(q, true, false, w);
            // On Back the page that leaves is the one that came in, and the one that returns is the old one.
            assert!((back.old_dx - fwd.new_dx).abs() < 1e-3 && (back.old_a - fwd.new_a).abs() < 1e-3);
            assert!((back.new_dx - fwd.old_dx).abs() < 1e-3 && (back.new_a - fwd.old_a).abs() < 1e-3);
        }
    }

    #[test]
    fn reduced_motion_shows_the_new_page_immediately() {
        for back in [false, true] {
            for q in [0.0, 0.4, 1.0] {
                let s = page_slide(q, back, true, 1000.0);
                assert_eq!((s.old_dx, s.new_dx), (0.0, 0.0));
                assert_eq!((s.old_a, s.new_a), (0.0, 1.0));
            }
        }
    }



    // ---- switches, segmented marks, hover ----

    #[test]
    fn a_knob_is_at_rest_the_first_time_it_is_seen_then_slides_when_its_target_changes() {
        let mut m = Motion::new();
        m.begin_frame(7, 0.0);
        assert_eq!(m.knob_at(10.0, 20.0, 0.0), 0.0);
        assert!(!m.knobs_moving());
        assert_eq!(m.knob_at(10.0, 20.0, 1.0), 0.0, "heads for 1, not there yet");
        assert!(m.knobs_moving());
        let mut mid = 0.0f32;
        for i in 0..200 {
            m.step_knobs(1.0 / 60.0);
            let v = m.knob_at(10.0, 20.0, 1.0);
            if i == 4 {
                mid = v;
            }
        }
        assert!(mid > 0.05 && mid < 0.95, "partway after 5 steps: {mid}");
        assert_eq!(m.knob_at(10.0, 20.0, 1.0), 1.0);
        assert!(!m.knobs_moving());
    }

    #[test]
    fn a_knob_does_not_slide_when_the_page_scrolls_under_it() {
        let mut m = Motion::new();
        m.reduced = false;
        m.begin_frame(9, 0.0);
        m.knob_at(10.0, 500.0, 1.0);
        m.reduced = false;
        m.begin_frame(9, 100.0);
        assert_eq!(m.knob_at(10.0, 400.0, 1.0), 1.0, "the same control, 100 up and the page 100 down");
        assert!(!m.knobs_moving());
    }

    #[test]
    fn with_reduced_motion_a_knob_jumps() {
        let mut m = Motion::new();
        m.reduced = true;
        m.begin_frame(11, 0.0);
        m.knob_at(5.0, 5.0, 0.0);
        assert_eq!(m.knob_at(5.0, 5.0, 1.0), 1.0);
        assert!(!m.knobs_moving());
    }

    // ---- the glass moment of switches and segmented controls ----

    fn settle(m: &mut Motion, frames: usize) {
        for _ in 0..frames {
            m.step_knobs(1.0 / 60.0);
        }
    }

    const CTL: (f32, f32, f32, f32) = (100.0, 100.0, 150.0, 40.0);

    #[test]
    fn a_control_at_rest_is_not_lifted_and_keeps_nothing_moving() {
        let mut m = Motion::new();
        m.reduced = false;
        m.begin_frame(21, 0.0);
        m.lens = true;
        m.set_touch(None);
        assert_eq!(m.lift_at(CTL, None), 0.0);
        assert!(!m.knobs_moving());
    }

    #[test]
    fn a_held_control_lifts_into_glass_and_settles_back_after_release() {
        let mut m = Motion::new();
        m.reduced = false;
        m.begin_frame(22, 0.0);
        m.lens = true;
        m.set_touch(Some((120.0, 110.0)));
        assert_eq!(m.lift_at(CTL, None), 0.0, "it has only just gone down");
        assert!(m.knobs_moving());
        let mut peak = 0.0f32;
        for _ in 0..20 {
            m.step_knobs(1.0 / 60.0);
            peak = peak.max(m.lift_at(CTL, None));
        }
        assert!(peak > 0.95, "fully lifted within a third of a second: {peak}");
        m.set_touch(None);
        m.lift_at(CTL, None);
        settle(&mut m, 40);
        assert_eq!(m.lift_at(CTL, None), 0.0, "back to plain");
        assert!(!m.knobs_moving(), "and nothing asks for frames");
    }

    #[test]
    fn a_pointer_elsewhere_does_not_lift_it() {
        let mut m = Motion::new();
        m.reduced = false;
        m.begin_frame(23, 0.0);
        m.lens = true;
        m.set_touch(Some((500.0, 500.0)));
        assert_eq!(m.lift_at(CTL, None), 0.0);
        settle(&mut m, 10);
        assert_eq!(m.lift_at(CTL, None), 0.0);
        assert!(!m.knobs_moving());
        m.set_touch(None);
    }

    #[test]
    fn a_control_stays_lifted_while_its_knob_is_on_the_way_and_drops_when_it_settles_with_no_further_drawing() {
        let mut m = Motion::new();
        m.reduced = false;
        m.begin_frame(24, 0.0);
        m.lens = true;
        m.set_touch(Some((120.0, 110.0)));
        m.knob_at(10.0, 20.0, 0.0);
        m.lift_at(CTL, Some((10.0, 20.0)));
        settle(&mut m, 3);
        // The tap lets go and flips the switch: the knob heads for the other end.
        m.set_touch(None);
        m.knob_at(10.0, 20.0, 1.0);
        m.lift_at(CTL, Some((10.0, 20.0)));
        settle(&mut m, 10);
        assert!(m.lift_at(CTL, Some((10.0, 20.0))) > 0.9, "still glass on the way");
        // Nobody draws any more: the stepping alone brings it back to plain, then stops.
        let mut frames = 0;
        while m.knobs_moving() && frames < 600 {
            m.step_knobs(1.0 / 60.0);
            frames += 1;
        }
        assert!(frames < 600, "it comes to rest");
        assert_eq!(m.lift_at(CTL, Some((10.0, 20.0))), 0.0, "plain again once it has settled");
    }

    #[test]
    fn reduce_motion_and_a_plain_look_never_lift() {
        let mut m = Motion::new();
        m.set_touch(Some((120.0, 110.0)));
        m.reduced = true;
        m.begin_frame(25, 0.0);
        m.lens = true;
        assert_eq!(m.lift_at(CTL, Some((1.0, 1.0))), 0.0);
        m.reduced = false;
        m.begin_frame(26, 0.0);
        m.lens = false;
        assert_eq!(m.lift_at(CTL, Some((1.0, 1.0))), 0.0);
        assert!(!m.knobs_moving());
        m.set_touch(None);
        m.lens = true;
    }

    #[test]
    fn the_hover_light_comes_in_and_goes_out_quickly_without_bouncing() {
        let mut s = Spring::new(0.0, preset::HOVER);
        s.go(1.0);
        let mut frames = 0;
        let mut peak = 0.0f32;
        let mut nearly = None;
        while s.step(1.0 / 60.0, false) {
            frames += 1;
            peak = peak.max(s.x);
            if s.x > 0.95 && nearly.is_none() {
                nearly = Some(frames);
            }
        }
        assert!(nearly.unwrap() <= 10, "lit to 95% within about a sixth of a second: {nearly:?} frames");
        assert!(frames <= 40, "{frames} frames");
        assert!(peak <= 1.0 + 1e-3, "no overshoot: {peak}");
        assert!(s.x == 1.0);
    }

    #[test]
    fn a_frozen_motion_ignores_the_clock_and_advance_moves_it_by_exact_time() {
        let mut m = Motion { frozen: true, slow: 1.0, ..Motion::default() };
        m.aim(Channel::Menu, 1.0);
        m.step(0.05);
        assert_eq!(m.spring(Channel::Menu).x, 0.0, "real time does nothing");
        assert!(m.moving());
        m.advance(100.0);
        let a = m.spring(Channel::Menu).x;
        assert!(a > 0.05 && a < 1.2, "{a}");
        let mut b = Motion { slow: 1.0, ..Motion::default() };
        b.aim(Channel::Menu, 1.0);
        for _ in 0..6 {
            b.step_exact(1.0 / 60.0);
        }
        b.step_exact(0.1 - 6.0 / 60.0);
        assert!((a - b.spring(Channel::Menu).x).abs() < 0.02, "{a} vs {}", b.spring(Channel::Menu).x);
    }

    // ---- the store (new here: Holo Manga kept these in thread-locals) ----

    fn modern() -> Theme {
        Theme { look: crate::theme::Look::Modern, mode: crate::theme::ThemeMode::Dark, system_dark: true, frosted: true, reduce_motion: false }
    }

    fn classic() -> Theme {
        Theme { look: crate::theme::Look::Classic, ..modern() }
    }

    #[test]
    fn classic_puts_every_channel_on_its_goal_at_once() {
        let mut m = Motion::new();
        m.set_theme(&classic());
        m.aim(Channel::Sheet, 1.0);
        assert_eq!(m.form(Channel::Sheet), 1.0);
        assert!(!m.moving());
    }

    #[test]
    fn switching_to_classic_mid_motion_settles_at_once() {
        let mut m = Motion::new();
        m.set_theme(&modern());
        m.aim(Channel::Sheet, 1.0);
        m.advance(50.0);
        assert!(m.moving());
        m.set_theme(&classic());
        assert!(!m.moving());
        assert_eq!(m.form(Channel::Sheet), 1.0);
    }

    #[test]
    fn switching_to_classic_mid_motion_settles_knobs_and_lifts_too() {
        let mut m = Motion::new();
        m.set_theme(&modern());
        m.begin_frame(3, 0.0);
        m.knob_at(10.0, 20.0, 0.0);
        m.knob_at(10.0, 20.0, 1.0);
        m.set_touch(Some((120.0, 110.0)));
        m.lift_free((100.0, 100.0, 150.0, 40.0), None, false);
        m.advance(30.0);
        assert!(m.moving());
        m.set_theme(&classic());
        assert!(!m.moving());
        assert_eq!(m.knob_at(10.0, 20.0, 1.0), 1.0);
        assert_eq!(m.lift_free((100.0, 100.0, 150.0, 40.0), None, true), 0.0);
    }

    #[test]
    fn reduce_motion_on_mid_motion_stops_the_bounce() {
        let mut m = Motion::new();
        m.set_theme(&modern());
        m.aim(Channel::Menu, 1.0);
        m.advance(40.0);
        let mut t = modern();
        t.reduce_motion = true;
        m.set_theme(&t);
        let mut peak = 0.0f32;
        for _ in 0..120 {
            m.advance(1000.0 / 60.0);
            peak = peak.max(m.spring(Channel::Menu).x);
        }
        assert!(peak <= 1.0, "bounced to {peak}");
    }

    #[test]
    fn reduce_motion_on_zeroes_every_spring_velocity() {
        let mut m = Motion::new();
        m.set_theme(&modern());
        m.begin_frame(3, 0.0);
        m.aim(Channel::Menu, 1.0);
        m.knob_at(10.0, 20.0, 0.0);
        m.knob_at(10.0, 20.0, 1.0);
        m.set_touch(Some((120.0, 110.0)));
        m.lift_free((100.0, 100.0, 150.0, 40.0), None, false);
        m.hover_in.go(1.0);
        m.press(true, true);
        m.advance(30.0);
        let moving = |m: &Motion| m.springs().any(|s| s.v != 0.0) || m.knobs.iter().any(|n| n.spring.v != 0.0) || m.lifts.iter().any(|n| n.spring.v != 0.0);
        assert!(moving(&m), "the setup must have something in flight");
        let mut t = modern();
        t.reduce_motion = true;
        m.set_theme(&t);
        assert!(!moving(&m), "a spring kept its velocity");
    }

    #[test]
    fn knobs_live_in_the_store_not_the_thread() {
        let mut m1 = Motion::new();
        let mut m2 = Motion::new();
        m1.knob_at(10.0, 10.0, 0.0);
        let first = m1.knob_at(10.0, 10.0, 1.0);
        assert_eq!(first, 0.0);
        assert!(m1.moving(), "m1's knob slides");
        assert_eq!(m2.knob_at(10.0, 10.0, 1.0), 1.0, "m2 has never seen it: already at its target");
        assert!(!m2.moving());
    }

    #[test]
    fn a_spinner_holds_frames_only_while_drawn() {
        let mut m = Motion::new();
        assert!(!m.moving());
        m.hold_frame();
        assert!(m.moving());
        m.begin_frame(0, 0.0);
        assert!(!m.moving());
    }

    #[test]
    fn a_press_lights_the_glass_and_grows_it_only_when_asked_and_not_reduced() {
        let mut m = Motion::new();
        m.press(true, true);
        assert_eq!((m.press[0].to, m.scale[0].to), (1.0, 1.027));
        m.press(true, false);
        assert_eq!(m.scale[0].to, 1.0);
        m.press(false, true);
        assert_eq!(m.press[0].to, 0.0);
        m.reduced = true;
        m.press(true, true);
        assert_eq!((m.press[0].to, m.scale[0].to), (1.0, 1.0));
        let g = m.glass_press((5.0, 6.0), true, 3.0);
        assert_eq!((g.down, g.at, g.max_h), (true, (5.0, 6.0), 600.0));
    }

    #[test]
    fn form_clamps_every_channel_but_the_tab_mark() {
        let mut m = Motion::new();
        m.aim(Channel::Menu, 1.0);
        m.aim(Channel::TabX, 3.0);
        m.advance(2000.0);
        assert_eq!(m.form(Channel::Menu), 1.0);
        assert_eq!(m.form(Channel::TabX), 3.0);
        assert_eq!(m.form(Channel::Swap), 1.0, "the swap starts on the new list");
        assert_eq!(m.goal(Channel::Menu), 1.0);
    }
}

#[cfg(test)]
mod slowmo_tests {
    use super::*;

    #[test]
    fn a_piece_that_travels_by_its_own_spring_lifts_while_it_does_and_settles_after() {
        let mut m = Motion::new();
        m.lens = true;
        m.set_touch(None);
        m.begin_frame(9100, 0.0);
        let r = (10.0, 10.0, 200.0, 60.0);
        assert_eq!(m.lift_with(r, None, false), 0.0, "at rest, down");
        let mut up = 0.0;
        for _ in 0..30 {
            m.step_knobs(1.0 / 60.0);
            up = m.lift_with(r, None, true);
        }
        assert!(up > 0.9, "up while it travels: {up}");
        for _ in 0..90 {
            m.step_knobs(1.0 / 60.0);
            m.lift_with(r, None, false);
        }
        m.step_knobs(1.0 / 60.0);
        assert!(m.lift_with(r, None, false) < 0.01, "back down after");
        assert!(!m.knobs_moving());
    }

    #[test]
    fn a_marks_lift_rises_and_falls_by_small_steps_and_never_overshoots() {
        let mut m = Motion::new();
        m.lens = true;
        m.set_touch(None);
        m.begin_frame(9200, 0.0);
        let r = (10.0, 10.0, 200.0, 60.0);
        let mut up = vec![0.0];
        for _ in 0..90 {
            m.step_knobs(1.0 / 60.0);
            up.push(m.lift_mark(r, true));
        }
        let mut down = vec![*up.last().unwrap()];
        for _ in 0..180 {
            m.step_knobs(1.0 / 60.0);
            down.push(m.lift_mark(r, false));
        }
        assert!(up.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.14), "up in small steps: {up:?}");
        assert!(down.windows(2).all(|w| w[1] <= w[0] && w[0] - w[1] < 0.14), "down in small steps: {down:?}");
        assert!(up.iter().chain(&down).all(|l| (0.0..=1.0).contains(l)), "never past either end");
        assert!(*up.last().unwrap() > 0.99 && *down.last().unwrap() == 0.0);
        m.step_knobs(1.0 / 60.0);
        assert!(!m.knobs_moving(), "and at rest nothing steps");
        m.reduced = true;
        m.begin_frame(9201, 0.0);
        assert_eq!(m.lift_mark(r, true), 0.0, "Reduce motion: no lift");
    }

    #[test]
    fn slow_motion_is_for_debug_builds_only() {
        assert_eq!(slowmo_factor(true, Some("10")), 10.0);
        assert_eq!(slowmo_factor(true, None), 1.0);
        assert_eq!(slowmo_factor(true, Some("fast")), 1.0);
        assert_eq!(slowmo_factor(false, Some("10")), 1.0, "a release build ignores the switch");
    }
}

#[cfg(test)]
mod ios_timing_tests {
    use super::*;

    #[test]
    fn iphone_page_and_tab_springs_follow_elapsed_time_at_both_rates() {
        for preset in [preset::PAGE, preset::TAB_X, preset::MENU, preset::SHEET, preset::TOAST, preset::HUD, preset::MINI, preset::PRESS, preset::SCALE, preset::HOVER, preset::MARK_LIFT] {
            for reduced in [false, true] {
                let run = |dt: f32, steps: usize| {
                    let mut spring = Spring::new(0.0, preset);
                    spring.go(1.0);
                    for _ in 0..steps {
                        spring.step(dt, reduced);
                    }
                    (spring.x, spring.v)
                };
                let (a, b) = (run(1.0 / 60.0, 15), run(1.0 / 120.0, 30));
                assert!((a.0 - b.0).abs() < 0.0001 && (a.1 - b.1).abs() < 0.0001, "{preset:?} reduced={reduced}: {a:?} {b:?}");
                let jitter = run(1.0 / 120.0 + 1e-6, 30);
                assert!((a.0 - jitter.0).abs() < 0.001 && (a.1 - jitter.1).abs() < 0.01, "{preset:?} reduced={reduced} jitter: {a:?} {jitter:?}");
            }
        }
    }
}
