//! The look, the theme choice and the few switches the pieces read.

use crate::palette::*;

/// Which of the two looks is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Modern,
    Classic,
}

/// Modern's light or dark choice (Classic ignores it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

/// How a glass surface is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// The blurred page behind it under the glass tint (the backdrop must be captured).
    Frost,
    /// The glass tint over the page colour.
    Tint,
    /// The glass colour, fully solid.
    Solid,
    /// The glass colour at its strength over whatever is already drawn: nothing is put under
    /// it, so the picture shows through a little.
    Over,
}

/// What the app tells the kit about the look it wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub look: Look,
    pub mode: ThemeMode,
    pub system_dark: bool,
    pub frosted: bool,
    pub reduce_motion: bool,
}

impl Theme {
    /// Classic is always dark; Modern follows its theme choice (System follows the device).
    pub fn dark(&self) -> bool {
        match (self.look, self.mode) {
            (Look::Classic, _) | (_, ThemeMode::Dark) => true,
            (_, ThemeMode::Light) => false,
            (_, ThemeMode::System) => self.system_dark,
        }
    }

    pub fn modern(&self) -> bool {
        self.look == Look::Modern
    }

    /// Classic draws with the flat desk palette; Modern with its dark or light one.
    pub fn palette(&self) -> &'static Palette {
        if !self.modern() {
            &CLASSIC_DESK
        } else if self.dark() {
            &MODERN_DARK
        } else {
            &MODERN_LIGHT
        }
    }

    /// A bar the page scrolls under: frosted where glass is on, else solid.
    pub fn bar_fill(&self) -> Fill {
        if self.frosted && self.modern() { Fill::Frost } else { Fill::Solid }
    }

    /// A control on plain page (a capsule, a sheet, a menu). Classic is plain colour whatever
    /// the frosted switch says.
    pub fn control_fill(&self) -> Fill {
        match (self.look, self.frosted) {
            (Look::Classic, _) => Fill::Solid,
            (Look::Modern, true) => Fill::Frost,
            (Look::Modern, false) => Fill::Solid,
        }
    }

    pub fn page_bg(&self) -> u32 {
        self.palette().bg
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Consts have no fixed address, so palettes are told apart by their contents.
    fn is_palette(a: &Palette, b: &Palette) -> bool {
        format!("{a:?}") == format!("{b:?}")
    }

    #[test]
    fn classic_is_always_dark_and_draws_with_the_flat_palette() {
        for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
            for sys in [false, true] {
                let t = Theme { look: Look::Classic, mode, system_dark: sys, frosted: true, reduce_motion: false };
                assert!(t.dark());
                assert!(is_palette(t.palette(), &CLASSIC_DESK));
                assert_eq!((t.bar_fill(), t.control_fill()), (Fill::Solid, Fill::Solid));
            }
        }
    }

    fn modern(mode: ThemeMode, system_dark: bool) -> Theme {
        Theme { look: Look::Modern, mode, system_dark, frosted: true, reduce_motion: false }
    }

    #[test]
    fn modern_follows_its_theme_choice() {
        assert!(is_palette(modern(ThemeMode::System, true).palette(), &MODERN_DARK));
        assert!(is_palette(modern(ThemeMode::System, false).palette(), &MODERN_LIGHT));
        assert!(is_palette(modern(ThemeMode::Light, true).palette(), &MODERN_LIGHT));
        assert!(is_palette(modern(ThemeMode::Dark, false).palette(), &MODERN_DARK));
        assert!(modern(ThemeMode::Dark, false).dark() && !modern(ThemeMode::Light, true).dark());
        assert!(modern(ThemeMode::Dark, false).modern());
        assert_eq!(modern(ThemeMode::Dark, false).page_bg(), MODERN_DARK.bg);
    }

    #[test]
    fn frosted_glass_decides_modern_fills() {
        let mut t = modern(ThemeMode::Dark, false);
        assert_eq!((t.bar_fill(), t.control_fill()), (Fill::Frost, Fill::Frost));
        t.frosted = false;
        assert_eq!((t.bar_fill(), t.control_fill()), (Fill::Solid, Fill::Solid));
    }
}
