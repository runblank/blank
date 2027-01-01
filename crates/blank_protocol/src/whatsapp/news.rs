//! What a window is told when something in WhatsApp changed.

use serde::{Deserialize, Serialize};

/// Something in WhatsApp changed: which parts to read again. It goes to every window of
/// everyone who may see WhatsApp, so it never carries a name, a number or words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WhatsAppNews {
    /// The parts that changed, each once.
    pub parts: Vec<Part>,
    /// The id of the only chat that changed. `None` when no chat changed, or several did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
}

/// One part of WhatsApp that is read by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    /// The numbers, the counts on the tabs, a ringing call and what is wrong.
    Standing,
    /// The list of chats.
    Chats,
    /// The messages of a chat.
    Messages,
    Calls,
    Templates,
    Flows,
    Campaigns,
    /// Links, ad greetings and sign-up links.
    Links,
    Catalog,
    /// Payments and the accounts they go to.
    Payments,
    Insights,
    Groups,
    /// What is set for one number: its profile, its hours, its questions and the rest.
    Number,
    Offers,
}

impl Part {
    /// Every part, for a window that missed what changed.
    pub const ALL: [Part; 14] = [
        Part::Standing,
        Part::Chats,
        Part::Messages,
        Part::Calls,
        Part::Templates,
        Part::Flows,
        Part::Campaigns,
        Part::Links,
        Part::Catalog,
        Part::Payments,
        Part::Insights,
        Part::Groups,
        Part::Number,
        Part::Offers,
    ];
}
