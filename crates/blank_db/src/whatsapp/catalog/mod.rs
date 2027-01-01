//! The catalog: the owner's list its products come from, and what Meta has of them.

mod at_meta;
mod kept;
mod list;

pub use at_meta::WhatsAppProductAtMeta;
pub use kept::{WhatsAppInCatalog, WhatsAppProductPicture};
pub use list::{WhatsAppProductColumns, WhatsAppProductList, WhatsAppProductRow};
