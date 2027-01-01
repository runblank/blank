//! The catalog of a business at Meta, and what the business has to say about itself there.

mod at_meta;
mod details;
mod product;

pub use at_meta::{ProductAtMeta, ProductStands};
pub use product::{
    LONGEST_CODE, ListedProduct, Shop, change_at_meta, is_on_the_web, left_in, price_in,
};
