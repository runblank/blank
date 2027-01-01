//! Every place of WhatsApp: its tabs, full pages, side panels, dialogs and Settings pages.

use std::mem::discriminant;

use blank_protocol::whatsapp::CampaignTab;
use gpui::SharedString;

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

    /// The place the tab opens when it is clicked.
    pub fn place(self) -> Place {
        match self {
            Self::Chats => Place::Chats { chat: None },
            Self::Calls => Place::Calls,
            Self::Templates => Place::Templates,
            Self::Flows => Place::Flows,
            Self::Campaigns => Place::Campaigns,
            Self::Links => Place::Links {
                part: LinksPart::Links,
            },
            Self::Catalog => Place::Catalog,
            Self::Insights => Place::Insights {
                part: InsightsPart::Messages,
            },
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
    Show(Show),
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
            Self::Show(what) => what.name(),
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
    /// Nothing.
    New,
    /// The template itself, to change it.
    Edit(TemplateKey),
    /// A copy of a template under a new name.
    Copy(TemplateKey),
    /// What the ready template of this name says, in words that can be changed.
    Ready(String),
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
    /// The campaign of this name once more, to those it did not reach for this reason.
    Again {
        campaign: String,
        why: String,
    },
}

/// Somebody to write to, perhaps for the first time.
#[derive(Clone, PartialEq, Eq)]
pub struct Somebody {
    /// Empty when only their phone number is known.
    pub name: String,
    pub phone: String,
    /// The number of the business it is from.
    pub number: String,
}

/// A place of WhatsApp. It has no `Debug`, so that names and numbers in it are never
/// printed by accident.
///
/// A chat is known by its id, or by a phone number with its country code when there is no
/// chat yet. A group is known by its id, a product by its code, an order by its number, and
/// everything else by its name.
#[derive(Clone, PartialEq, Eq)]
pub enum Place {
    // The tabs.
    Chats {
        chat: Option<String>,
    },
    /// The chat with somebody, whether there is one already or not.
    ChatWith(Somebody),
    /// The people a campaign did not reach for one reason, in place of all chats. The reason
    /// is named as the server writes it, such as `held_back`.
    Missed {
        campaign: String,
        why: String,
    },
    Calls,
    Templates,
    Flows,
    Campaigns,
    /// The campaigns of one kind, such as the drafts.
    CampaignsIn(CampaignTab),
    Links {
        part: LinksPart,
    },
    Catalog,
    Insights {
        part: InsightsPart,
    },

    // The side panels.
    Template {
        template: TemplateKey,
    },
    /// A template of Meta's ready library, beside the library.
    ReadyTemplate {
        name: String,
    },
    TemplateGroup {
        name: String,
    },
    Flow {
        flow: String,
    },
    Campaign {
        campaign: String,
    },
    Link {
        name: String,
    },
    Greeting {
        name: String,
    },
    SignUpLink {
        name: String,
    },
    Product {
        code: String,
    },
    GroupInfo {
        group: String,
    },

    // The full pages.
    /// Connecting a number, the first or another one. `again` names a number that was
    /// disconnected.
    Connect {
        again: Option<String>,
    },
    /// Taking a number off the phone, so that it is only in Blank.
    MoveNumber {
        number: String,
    },
    TemplateForm {
        start: TemplateStart,
    },
    TemplateLibrary,
    /// Making a template from a ready one of the library.
    UseReady {
        name: String,
    },
    TemplateGroups,
    TemplateGroupForm {
        group: Option<String>,
        /// The templates a new group begins with.
        templates: Vec<TemplateKey>,
    },
    CompareTemplates {
        first: Option<TemplateKey>,
        second: Option<TemplateKey>,
    },
    TemplateResults {
        template: TemplateKey,
    },
    CampaignForm {
        start: CampaignStart,
    },
    Offers,
    SignUpForm {
        link: Option<String>,
    },
    LinkForm {
        link: Option<String>,
    },
    GreetingForm {
        greeting: Option<String>,
    },
    /// The form of a new greeting that starts as this one.
    CopyGreeting {
        greeting: String,
    },
    FlowForm {
        flow: Option<String>,
    },
    /// The form of a new flow that starts as this one.
    CopyFlow {
        flow: String,
    },
    CatalogSetup,
    BusinessDetails,
    GroupForm {
        group: Option<String>,
    },
    Profile {
        number: String,
    },
    /// Ready questions, commands and what else a new chat with a number has.
    NewChats {
        number: String,
    },
    Blocked {
        number: String,
    },
    BlueTick {
        number: String,
    },
    Username {
        number: String,
    },

    // The dialogs.
    NewChat,
    ChooseTemplate {
        /// Empty when the template isn't sent, but chosen for the form under the dialog.
        chat: String,
    },
    Say {
        chat: String,
        what: Say,
    },
    Show {
        chat: String,
        what: Show,
    },
    SendFlow {
        chat: String,
    },
    AskToCall {
        chat: String,
    },
    AskForPayment {
        chat: String,
        /// The order it is for, when it came from the catalog.
        order: Option<String>,
    },
    UpdateOrder {
        order: String,
    },
    SendGroupLink {
        group: String,
    },
    Audience,
    HighestPrice {
        template: Option<TemplateKey>,
    },
    PriceAgreement,
    AddPayments,

    // The pages in Settings.
    Numbers,
    CallSettings {
        number: String,
    },
    PhoneSystem {
        number: String,
    },
    AccountAtMeta,
    PinAndStorage {
        number: String,
    },
    Payments,
}

impl Place {
    /// How the place is shown.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Chats { .. } | Self::ChatWith(_) | Self::Missed { .. } => Kind::Tab(Tab::Chats),
            Self::Calls => Kind::Tab(Tab::Calls),
            Self::Templates => Kind::Tab(Tab::Templates),
            Self::Flows => Kind::Tab(Tab::Flows),
            Self::Campaigns | Self::CampaignsIn(_) => Kind::Tab(Tab::Campaigns),
            Self::Links { .. } => Kind::Tab(Tab::Links),
            Self::Catalog => Kind::Tab(Tab::Catalog),
            Self::Insights { .. } => Kind::Tab(Tab::Insights),
            Self::Template { .. }
            | Self::ReadyTemplate { .. }
            | Self::TemplateGroup { .. }
            | Self::Flow { .. }
            | Self::Campaign { .. }
            | Self::Link { .. }
            | Self::Greeting { .. }
            | Self::SignUpLink { .. }
            | Self::Product { .. }
            | Self::GroupInfo { .. } => Kind::Side,
            Self::Connect { .. }
            | Self::MoveNumber { .. }
            | Self::TemplateForm { .. }
            | Self::TemplateLibrary
            | Self::UseReady { .. }
            | Self::TemplateGroups
            | Self::TemplateGroupForm { .. }
            | Self::CompareTemplates { .. }
            | Self::TemplateResults { .. }
            | Self::CampaignForm { .. }
            | Self::Offers
            | Self::SignUpForm { .. }
            | Self::LinkForm { .. }
            | Self::GreetingForm { .. }
            | Self::CopyGreeting { .. }
            | Self::FlowForm { .. }
            | Self::CopyFlow { .. }
            | Self::CatalogSetup
            | Self::BusinessDetails
            | Self::GroupForm { .. }
            | Self::Profile { .. }
            | Self::NewChats { .. }
            | Self::Blocked { .. }
            | Self::BlueTick { .. }
            | Self::Username { .. } => Kind::Page,
            Self::NewChat
            | Self::ChooseTemplate { .. }
            | Self::Say { .. }
            | Self::Show { .. }
            | Self::SendFlow { .. }
            | Self::AskToCall { .. }
            | Self::AskForPayment { .. }
            | Self::UpdateOrder { .. }
            | Self::SendGroupLink { .. }
            | Self::Audience
            | Self::HighestPrice { .. }
            | Self::PriceAgreement
            | Self::AddPayments => Kind::Dialog,
            Self::Numbers
            | Self::CallSettings { .. }
            | Self::PhoneSystem { .. }
            | Self::AccountAtMeta
            | Self::PinAndStorage { .. }
            | Self::Payments => Kind::Settings,
        }
    }

    /// Whether the same view shows both, such as two chats.
    pub(super) fn shares_view(&self, other: &Self) -> bool {
        let is_chat = |place: &Self| matches!(place, Self::Chats { .. } | Self::ChatWith(_));
        let campaigns = |place: &Self| matches!(place, Self::Campaigns | Self::CampaignsIn(_));
        discriminant(self) == discriminant(other)
            || is_chat(self) && is_chat(other)
            || campaigns(self) && campaigns(other)
    }

    /// The tab or page a side panel stands beside.
    pub fn beside(&self) -> Option<Place> {
        let links = |part| Some(Self::Links { part });
        match self {
            Self::Template { .. } => Some(Self::Templates),
            Self::ReadyTemplate { .. } => Some(Self::TemplateLibrary),
            Self::TemplateGroup { .. } => Some(Self::TemplateGroups),
            Self::Flow { .. } => Some(Self::Flows),
            Self::Campaign { .. } => Some(Self::Campaigns),
            Self::Link { .. } => links(LinksPart::Links),
            Self::Greeting { .. } => links(LinksPart::Greetings),
            Self::SignUpLink { .. } => links(LinksPart::SignUps),
            Self::Product { .. } => Some(Self::Catalog),
            Self::GroupInfo { group } => Some(Self::Chats {
                chat: Some(group.clone()),
            }),
            _ => None,
        }
    }

    /// Whether the page is about a number's own settings, so the top bar marks Settings
    /// while it shows.
    pub fn is_about_settings(&self) -> bool {
        matches!(
            self,
            Self::MoveNumber { .. }
                | Self::Profile { .. }
                | Self::NewChats { .. }
                | Self::Blocked { .. }
                | Self::BlueTick { .. }
                | Self::Username { .. }
        ) || self.kind() == Kind::Settings
    }
}

impl Place {
    /// The name at the top of the place. A name that has to be read first comes from the
    /// place's own view.
    pub fn title(&self) -> SharedString {
        let form = |old: bool, edit: &'static str, new: &'static str| {
            SharedString::from(if old { edit } else { new })
        };
        match self {
            Self::Template { template } | Self::TemplateResults { template } => {
                template.name.clone().into()
            }
            Self::ReadyTemplate { name }
            | Self::UseReady { name }
            | Self::TemplateGroup { name }
            | Self::Flow { flow: name }
            | Self::Campaign { campaign: name }
            | Self::Missed { campaign: name, .. }
            | Self::Link { name }
            | Self::Greeting { name }
            | Self::SignUpLink { name } => name.clone().into(),
            // A draft is still being made, and only the form knows whether it is one.
            Self::TemplateForm {
                start: TemplateStart::Edit(_),
            }
            | Self::Product { .. }
            | Self::GroupInfo { .. } => SharedString::default(),
            Self::Connect { .. } => "Connect WhatsApp".into(),
            Self::MoveNumber { number } => format!("Use {number} only in Blank").into(),
            Self::TemplateForm { .. } => "Create template".into(),
            Self::TemplateLibrary => "Template library".into(),
            Self::TemplateGroups => "Template groups".into(),
            Self::TemplateGroupForm { group, .. } | Self::GroupForm { group } => {
                form(group.is_some(), "Edit group", "New group")
            }
            Self::CompareTemplates { .. } => "Compare templates".into(),
            Self::CampaignForm { start } => form(
                matches!(start, CampaignStart::Edit(_)),
                "Edit campaign",
                "New campaign",
            ),
            Self::Offers => "Offers".into(),
            Self::SignUpForm { link } => {
                form(link.is_some(), "Edit sign-up link", "Create sign-up link")
            }
            Self::LinkForm { link } => form(link.is_some(), "Edit link", "Create link"),
            Self::GreetingForm { greeting } => {
                form(greeting.is_some(), "Edit ad greeting", "Create ad greeting")
            }
            Self::CopyGreeting { .. } => "Create ad greeting".into(),
            Self::FlowForm { flow } => form(flow.is_some(), "Edit flow", "Create flow"),
            Self::CopyFlow { .. } => "Create flow".into(),
            Self::CatalogSetup => "Catalog".into(),
            Self::BusinessDetails => "Business details".into(),
            Self::Profile { number } => format!("Business profile of {number}").into(),
            Self::NewChats { number } => format!("New chats with {number}").into(),
            Self::Blocked { number } => format!("Blocked on {number}").into(),
            Self::BlueTick { number } => format!("Blue tick for {number}").into(),
            Self::Username { number } => format!("Username of {number}").into(),
            Self::NewChat => "New chat".into(),
            Self::ChooseTemplate { .. } => "Choose a template".into(),
            Self::Say { what, .. } => what.name().into(),
            Self::Show { what, .. } => what.name().into(),
            Self::SendFlow { .. } => "Send a flow".into(),
            Self::AskToCall { .. } | Self::SendGroupLink { .. } => SharedString::default(),
            Self::AskForPayment { .. } => "Ask for a payment".into(),
            Self::UpdateOrder { .. } => "Update the order".into(),
            Self::Audience => "Choose an audience".into(),
            Self::HighestPrice { .. } | Self::PriceAgreement => "Highest price".into(),
            Self::AddPayments => "Add a way to take payments".into(),
            Self::Numbers => "WhatsApp".into(),
            Self::CallSettings { number } => format!("Calls to {number}").into(),
            Self::PhoneSystem { number } => format!("Phone system of {number}").into(),
            Self::AccountAtMeta => "Account at Meta".into(),
            Self::PinAndStorage { number } => format!("PIN and storage of {number}").into(),
            Self::Payments => "Payments".into(),
            Self::Chats { .. }
            | Self::ChatWith(_)
            | Self::Calls
            | Self::Templates
            | Self::Flows
            | Self::Campaigns
            | Self::CampaignsIn(_)
            | Self::Links { .. }
            | Self::Catalog
            | Self::Insights { .. } => match self.kind() {
                Kind::Tab(tab) => tab.name().into(),
                _ => SharedString::default(),
            },
        }
    }
}
