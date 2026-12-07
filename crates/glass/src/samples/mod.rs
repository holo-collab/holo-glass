//! Made-up sample content for every piece: the demo shows it and the tests measure it.

pub mod page;
pub mod values;

use crate::kind::Kind;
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

/// The piece's frame and corner radius, from layout only.
pub fn frame(kind: Kind, _s: &SampleSetup) -> (Rect, f32) {
    match kind {
        _ => unimplemented!("{kind:?} has no sample yet"),
    }
}

#[cfg(test)]
mod tests {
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
