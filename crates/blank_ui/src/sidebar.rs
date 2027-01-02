//! The sidebar at the left of a window: the places with what waits there, the lists and pages
//! under their groups, and Settings. What it shows is given to it, and it says what is pressed.

use gpui::SharedString;

/// One place in the sidebar.
#[derive(Clone, Debug, PartialEq)]
pub struct SidebarRow {
    key: SharedString,
    name: SharedString,
    icon: Option<&'static [u8]>,
    count: Option<SharedString>,
    waits: bool,
}

impl SidebarRow {
    /// Creates a row. The sidebar names it by `key`, which no other row has.
    pub fn new(key: impl Into<SharedString>, name: impl Into<SharedString>) -> Self {
        Self {
            key: key.into(),
            name: name.into(),
            icon: None,
            count: None,
            waits: false,
        }
    }

    /// The icon before the name.
    pub fn icon(mut self, icon: &'static [u8]) -> Self {
        self.icon = Some(icon);
        self
    }

    /// How many there are, in grey at the right.
    pub fn count(mut self, count: impl Into<SharedString>) -> Self {
        self.count = Some(count.into());
        self
    }

    /// How many wait for somebody, in blue at the right.
    pub fn waiting(mut self, count: impl Into<SharedString>) -> Self {
        self.waits = true;
        self.count(count)
    }
}

/// Rows under one name. Those that belong to no group have none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidebarGroup {
    pub name: Option<SharedString>,
    pub rows: Vec<SidebarRow>,
}

/// Everything the sidebar shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SidebarContent {
    /// The rows at the top, which always stand there.
    pub places: Vec<SidebarRow>,
    /// The lists and pages. They scroll when there are many.
    pub groups: Vec<SidebarGroup>,
    /// The row at the bottom.
    pub last: Option<SidebarRow>,
    /// The key of the row whose place is open.
    pub open: Option<SharedString>,
}
