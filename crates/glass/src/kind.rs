//! The list of pieces the kit has.

/// Every piece, in the order the demo shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Button,
    Switch,
    Chips,
    Segmented,
    Slider,
    Rows,
    List,
    Sheet,
    Alert,
    TextDialog,
    Menu,
    TopBar,
    TabBar,
    SearchField,
    Toast,
    Progress,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Controls,
    Lists,
    Overlays,
    Bars,
}

impl Kind {
    pub const ALL: [Kind; 16] = [
        Kind::Button,
        Kind::Switch,
        Kind::Chips,
        Kind::Segmented,
        Kind::Slider,
        Kind::Rows,
        Kind::List,
        Kind::Sheet,
        Kind::Alert,
        Kind::TextDialog,
        Kind::Menu,
        Kind::TopBar,
        Kind::TabBar,
        Kind::SearchField,
        Kind::Toast,
        Kind::Progress,
    ];

    pub fn group(self) -> Group {
        match self {
            Kind::Button | Kind::Switch | Kind::Chips | Kind::Segmented | Kind::Slider => Group::Controls,
            Kind::Rows | Kind::List => Group::Lists,
            Kind::Sheet | Kind::Alert | Kind::TextDialog | Kind::Menu => Group::Overlays,
            Kind::TopBar | Kind::TabBar | Kind::SearchField | Kind::Toast | Kind::Progress => Group::Bars,
        }
    }

    /// Pieces that open over the page and take its touches.
    pub fn is_modal(self) -> bool {
        matches!(self, Kind::List | Kind::Sheet | Kind::Alert | Kind::TextDialog | Kind::Menu)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Button => "button",
            Kind::Switch => "switch",
            Kind::Chips => "chips",
            Kind::Segmented => "segmented",
            Kind::Slider => "slider",
            Kind::Rows => "rows",
            Kind::List => "list",
            Kind::Sheet => "sheet",
            Kind::Alert => "alert",
            Kind::TextDialog => "text-dialog",
            Kind::Menu => "menu",
            Kind::TopBar => "top-bar",
            Kind::TabBar => "tab-bar",
            Kind::SearchField => "search-field",
            Kind::Toast => "toast",
            Kind::Progress => "progress",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_list_is_complete_and_named_once() {
        assert_eq!(Kind::ALL.len(), 16);
        let mut names: Vec<&str> = Kind::ALL.iter().map(|k| k.name()).collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 16);
        let modal: Vec<Kind> = Kind::ALL.iter().copied().filter(|k| k.is_modal()).collect();
        assert_eq!(modal, vec![Kind::List, Kind::Sheet, Kind::Alert, Kind::TextDialog, Kind::Menu]);
        assert_eq!(Kind::TextDialog.name(), "text-dialog");
        assert_eq!(Kind::SearchField.name(), "search-field");
    }
}
