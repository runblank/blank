//! WhatsApp: the chats, templates, campaigns and everything else a business does there.

pub mod chats;
mod logo;
pub mod parts;
mod place;

pub use logo::logo;
pub use place::{
    CampaignStart, InsightsPart, Kind, LinksPart, Place, Say, Show, Tab, TemplateKey, TemplateStart,
};
