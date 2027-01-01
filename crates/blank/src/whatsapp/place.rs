//! Every place of WhatsApp: its tabs, full pages, side panels, dialogs and Settings pages.

/// One tab of the title row, in the order the row shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Chats,
    Calls,
    Templates,
    Flows,
    Campaigns,
    Links,
    Catalog,
    Insights,
}

impl Tab {
    /// Every tab, in the order of the title row.
    pub const ALL: [Tab; 8] = [
        Self::Chats,
        Self::Calls,
        Self::Templates,
        Self::Flows,
        Self::Campaigns,
        Self::Links,
        Self::Catalog,
        Self::Insights,
    ];

    /// The name the title row shows.
    pub fn name(self) -> &'static str {
        match self {
            Self::Chats => "Chats",
            Self::Calls => "Calls",
            Self::Templates => "Templates",
            Self::Flows => "Flows",
            Self::Campaigns => "Campaigns",
            Self::Links => "Links",
            Self::Catalog => "Catalog",
            Self::Insights => "Insights",
        }
    }
}

/// How a place is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Under the title row with the tabs.
    Tab(Tab),
    /// Over everything under the top bar, with a back arrow, its name and its buttons.
    Page,
    /// At the right of the tab or page it belongs to.
    Side,
    /// Over the dimmed window.
    Dialog,
    /// In the WhatsApp part of Settings.
    Settings,
}

/// What the Links tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinksPart {
    Links,
    Greetings,
    SignUps,
}

/// What the Insights tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsightsPart {
    Messages,
    Cost,
    Calls,
}

/// A message with more than words in it, each written in a window of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    Buttons,
    List,
    Link,
    CallButton,
    Cards,
    Location,
    Contact,
    AskLocation,
    AskAddress,
    AskNumber,
}

impl Say {
    /// The name at the top of its window.
    pub fn name(self) -> &'static str {
        match self {
            Self::Buttons => "Reply buttons",
            Self::List => "List",
            Self::Link => "Link button",
            Self::CallButton => "Call button",
            Self::Cards => "Carousel",
            Self::Location => "Location",
            Self::Contact => "Contact",
            Self::AskLocation => "Ask for a location",
            Self::AskAddress => "Ask for an address",
            Self::AskNumber => "Ask for the phone number",
        }
    }
}

/// A message that shows something from the catalog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    Catalog,
    OneProduct,
    SeveralProducts,
    ProductCards,
}

impl Show {
    /// The name at the top of its window.
    pub fn name(self) -> &'static str {
        match self {
            Self::Catalog => "Catalog",
            Self::OneProduct => "One product",
            Self::SeveralProducts => "Several products",
            Self::ProductCards => "Product cards",
        }
    }
}

/// A template is known by its name and its language.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct TemplateKey {
    pub name: String,
    pub language: String,
}

/// What a form that makes a template begins with.
#[derive(Clone, PartialEq, Eq)]
pub enum TemplateStart {
    /// Nothing, or the draft that was left.
    New,
    /// The template itself, to change it.
    Edit(TemplateKey),
    /// A copy of a template under a new name.
    Copy(TemplateKey),
    /// A button that opens this flow.
    Flow(String),
}

/// What a form that makes a campaign begins with.
#[derive(Clone, PartialEq, Eq)]
pub enum CampaignStart {
    New,
    /// The campaign of this name, to change it.
    Edit(String),
    /// A copy of the campaign of this name.
    Copy(String),
    /// The template of this name and language.
    Template(TemplateKey),
}
