//! The icons: their names, and their drawing in Classic's and in Modern's manner.

pub(crate) mod filled;
pub(crate) mod line;
pub(crate) mod round;
#[cfg(test)]
mod filled_icon_tests;
#[cfg(test)]
mod icon_style_tests;

use holo_glass_draw::batch::Batch;
use holo_glass_draw::Rgba;

/// The small icons of the Library's notes, menu, tray and empty page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineIcon {
    Book,
    Select,
    Eye,
    EyeOff,
    Down,
    Tag,
    Trash,
    PhoneDown,
    Filter,
    /// A circle missing a quarter: the pill's "working" mark.
    Arc,
    /// A clock face (the note on Updates).
    Clock,
    /// A puzzle piece (Extensions).
    Puzzle,
    /// A globe (Languages).
    Globe,
    /// A pin, outlined; and a filled one for a pinned source.
    Pin,
    PinFilled,
    /// An arrow round a circle (try again).
    Retry,
    /// A circle with an exclamation mark.
    Alert,
    /// A chevron pointing right.
    Chev,
    Plus,
    Search,
    /// A play triangle, outlined.
    PlayOutline,
    /// Two sheets (copy).
    Copy,
    /// The outline icons of the More and Settings rows.
    Lock,
    /// The same padlock with its shackle lifted: the Private chip while it is unlocked.
    LockOpen,
    Gear,
    Info,
    Palette,
    Data,
    Translate,
    Reader,
    Player,
    Compass,
    /// Two sliders (reader settings).
    Sliders,
    /// An arrow against a bar, pointing left: previous chapter, back some seconds.
    SkipPrev,
    /// The same pointing right.
    SkipNext,
    /// Two upright bars.
    Pause,
    /// A play triangle, stroked.
    Play,
    /// A captions box.
    List,
    /// Three bullets with a line each (the chapter and episode list): round dots in Modern, small
    /// squares in Classic.
    Chapters,
    /// Four corners pointing out (go full screen) and in (leave it).
    Expand,
    Shrink,
    /// A phone with an arrow bending round it: turn the screen (the player's rotate button).
    Rotate,
}

/// The five shapes of the bottom bar's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabShape {
    Books,
    Bell,
    Clock,
    Compass,
    Dots,
}

/// Any icon the kit draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Line(LineIcon),
    Tab(TabShape),
}

/// Draws `icon` centred at (`cx`, `cy`), `size` across, in `col`. `round` is Modern's manner: the
/// rounded drawing where an icon has one, else the Classic one; a tab icon is then the filled
/// shape of the glass tab bars, and in Classic its outline.
pub fn draw_icon(batch: &mut Batch, icon: Icon, cx: f32, cy: f32, size: f32, col: Rgba, round: bool) {
    match icon {
        Icon::Line(l) => line::draw_line_icon(batch, l, cx, cy, size, col, round),
        Icon::Tab(t) if round => filled::draw(batch, t, cx, cy, size, col),
        // Classic's outline icons sit in a box 22 across (its density is the size over 22).
        Icon::Tab(t) => {
            let d = size / BAR_ICON_FILLED_DP;
            line::draw_tab_icon(batch, t, cx, cy - 8.0 * d, d, col, false);
        }
    }
}

/// How wide the phone's bottom bar draws its filled icons.
pub const BAR_ICON_FILLED_DP: f32 = 26.0;
