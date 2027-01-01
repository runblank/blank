//! Templates and Meta: how one is written for its review, how Meta lists it, and what Meta tells
//! about it by itself.

mod compared;
mod figures;
mod files;
mod from_meta;
mod group_link;
mod news;
mod ready;
mod special;
mod special_read;
mod state;
#[cfg(test)]
mod tests;
mod to_meta;

pub use compared::{COMPARED_DAYS, ComparedAtMeta, FEWEST_COMPARED};
pub use figures::TemplateDayAtMeta;
pub use files::SampleFile;
pub use from_meta::TemplateAtMeta;
pub use group_link::{TAKES_GROUP, group_link_text};
pub use news::{
    OFFER_FIELD, Stands as TemplateStands, TEMPLATE_FIELDS, TemplateNews, TemplateSaid,
    read_as_offer,
};
pub use ready::{ReadyAtMeta, best_ready};
pub(crate) use special::SEE_PRODUCT;
pub use state::{ARCHIVED_FOR, MOST_EDITS, NAME_TAKEN_FOR, TemplateState, editable_again};
pub use to_meta::TemplateIds;
