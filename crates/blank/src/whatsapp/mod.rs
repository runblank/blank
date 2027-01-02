//! WhatsApp: the chats, templates, campaigns and everything else a business does there.

pub mod account;
pub mod call;
pub mod call_sound;
pub mod calls;
pub mod campaign_form;
pub mod campaigns;
pub mod catalog;
pub mod chats;
mod draw;
pub mod flows;
mod frame;
pub mod groups;
mod in_settings;
pub mod insights;
mod leaving;
pub mod links;
mod logo;
pub mod offers;
mod open;
pub mod parts;
pub mod payments;
mod persons_step;
mod place;
pub mod playing;
pub mod settings;
mod tab_strip;
pub mod template_form;
pub mod template_kinds;
pub mod templates;
mod view;
pub mod write;

pub use frame::{Frame, PlaceView};
pub use in_settings::SettingsPane;
pub use logo::logo;
pub use persons_step::{open_step, step_button};
pub use place::{
    CampaignStart, InsightsPart, Kind, LinksPart, Place, Say, Show, Somebody, Tab, TemplateKey,
    TemplateStart,
};
pub use view::{ShownIn, WhatsAppEvent, WhatsAppView};
