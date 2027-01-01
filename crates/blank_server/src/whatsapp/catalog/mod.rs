//! The products the business sells on WhatsApp, and what customers ask about them and order.

mod at_meta;
pub(super) mod came;
mod details;
mod from_meta;
pub(crate) mod keeping;
mod list;
mod look;
mod orders;
pub(super) mod parts;
pub(super) mod pictures;
mod review;
mod set;
mod setup;

pub(super) use details::set_business_details;
pub(super) use look::look;
pub(super) use review::ask_product_review;
pub(super) use set::set_catalog;
