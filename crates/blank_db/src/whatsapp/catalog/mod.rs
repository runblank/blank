//! The catalog: the owner's list its products come from, and what Meta has of them.

mod kept;
mod list;

pub use kept::{WhatsAppInCatalog, WhatsAppProductPicture};
pub use list::{WhatsAppProductColumns, WhatsAppProductList, WhatsAppProductRow};
