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
pub const CHIP_CHOSEN: usize = 0;

pub const SEGMENTS: [&str; 3] = ["Day", "Week", "Month"];
pub const SEGMENT_ACTIVE: usize = 1;
pub const SEGMENT_W_DP: f32 = 300.0;

pub const SLIDER_FRAC: f32 = 0.4;

pub const ROWS_LABEL: &str = "General";
pub const ROWS_TITLES: [&str; 5] = ["Appearance", "Size", "Show hints", "Offline copies", "Compact view"];
pub const ROWS_DESCS: [&str; 5] = ["", "", "", "Keeps what you opened last on this device so it opens without a connection.", ""];
pub const ROWS_DESC_LINES: [usize; 5] = [0, 0, 0, 2, 0];
pub const ROWS_VALUE: &str = "Medium";
pub const ROWS_NOTE: &str = "Changes take effect at once.";

pub const LIST_TITLE: &str = "Items";
pub const LIST_COUNT: &str = "40 items";
pub const LIST_ROWS: usize = 40;
pub const LIST_NAME: &str = "Item";
pub const LIST_CURRENT: usize = 12;
pub const LIST_MARKED: usize = 30;
pub const LIST_HEADINGS: [usize; 2] = [1, 21];
pub const LIST_HEADING_NAMES: [&str; 2] = ["Earlier", "Later"];

pub const SHEET_TITLE: &str = "Sort by";
pub const SHEET_ROWS: [&str; 3] = ["Name", "Date added", "Size"];
pub const SHEET_CHOSEN: usize = 0;
pub const SHEET_CANCEL: &str = "Cancel";

pub const ALERT_TITLE: &str = "Delete three items?";
pub const ALERT_MESSAGE: &str = "They will be removed from this device. You can add them again later from your list.";
pub const ALERT_CANCEL: &str = "Cancel";
pub const ALERT_GO: &str = "Delete";

pub const TEXT_TITLE: &str = "Rename";
pub const TEXT_MESSAGE: &str = "Give it a new name.";
pub const TEXT_VALUE: &str = "Blue folder";
pub const TEXT_HINT: &str = "Name";
pub const TEXT_CANCEL: &str = "Cancel";
pub const TEXT_GO: &str = "OK";

pub const MENU_LABELS: [&str; 5] = ["Share", "Copy", "Move", "Rename", "Delete"];
/// The item with a rule above it, and the dangerous one.
pub const MENU_RULE_BEFORE: usize = 3;
pub const MENU_DANGER: usize = 4;
pub const MENU_W_DP: f32 = 240.0;

pub const TOPBAR_TAB_TITLE: &str = "Glass";
pub const TOPBAR_ICONS: usize = 3;
pub const TOPBAR_OPENED_TITLE: &str = "Details";
pub const TOPBAR_OPENED_TEXT: &str = "Edit";

pub const TAB_LABELS: [&str; 5] = ["Home", "Alerts", "Recent", "Explore", "More"];
pub const TAB_CHOSEN: usize = 2;

pub const SEARCH_TEXT: &str = "blue";
pub const SEARCH_HINT: &str = "Search";

pub const TOAST_TEXT: &str = "Saved to your list";
pub const TOAST_ACTION: &str = "Undo";

pub const PROGRESS_FRAC: f32 = 0.4;

/// A made-up sentence, 120 characters, for the tests that put too many words in a piece.
pub const LONG: &str = "Quiet harbour lanterns drift over slow green water while patient boats wait for the morning tide to carry them out today";
