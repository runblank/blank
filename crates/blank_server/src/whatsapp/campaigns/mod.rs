//! One template to many people of the owner's own lists.

#![allow(dead_code)]

mod audience;
mod change;
mod chosen_by_meta;
mod columns;
mod draft;
mod due;
mod first;
pub(crate) mod going;
mod kept;
mod ready;
mod save;
mod start;
mod stops;
mod values;

pub(super) use audience::{audience, lists};
pub(super) use change::{change_campaign, end_campaign};
pub(super) use first::first_message;
pub(super) use kept::saved;
pub(super) use save::save_campaign;
pub(super) use start::start_campaign;
