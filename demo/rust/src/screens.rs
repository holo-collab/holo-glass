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
