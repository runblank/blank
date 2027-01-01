//! WhatsApp: the chats, templates, campaigns and everything else a business does there.

pub mod chats;
mod draw;
mod empty;
mod frame;
mod logo;
mod open;
pub mod parts;
mod place;
mod view;

pub use frame::{Frame, PlaceView};
pub use logo::logo;
pub use place::{
    CampaignStart, InsightsPart, Kind, LinksPart, Place, Say, Show, Tab, TemplateKey, TemplateStart,
};
pub use view::WhatsAppView;
