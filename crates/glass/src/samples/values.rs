// Every word and number the samples use. Made up; nothing here belongs to a real title or person.

/// How wide one letter is when a sample measures its words, in dp (layout only, no font).
pub const LETTER_DP: f32 = 8.0;
/// The side margin and the header height the sample pages keep, in dp.
pub const SIDE_DP: f32 = 16.0;
pub const HEADER_DP: f32 = 54.0;
/// The gap between stacked sample parts, in dp.
pub const STACK_GAP_DP: f32 = 16.0;

pub const BUTTON_PRIMARY: &str = "Continue";
pub const BUTTON_TINTED: &str = "Add";
pub const BUTTON_QUIET: &str = "Later";
pub const BUTTON_DANGER: &str = "Delete";
pub const BUTTON_TEXT_CAPSULE: &str = "Edit";
pub const CAPSULE_BUTTONS: usize = 3;

pub const SWITCH_ROWS: [bool; 2] = [true, false];
pub const TICK_ROWS: [bool; 2] = [true, false];

pub const CHIPS: [&str; 5] = ["All", "Unread", "Today", "Starred", "Longer chip"];
pub const CHIPS_SCROLL_DP: f32 = 0.0;

pub const SEGMENTS: [&str; 3] = ["Day", "Week", "Month"];
pub const SEGMENT_ACTIVE: usize = 1;
pub const SEGMENT_W_DP: f32 = 300.0;

pub const SLIDER_FRAC: f32 = 0.4;
