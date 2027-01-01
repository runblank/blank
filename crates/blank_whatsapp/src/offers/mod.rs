//! Offers and Meta: what Meta may change in them by itself, the highest price for one, and
//! campaigns where it chooses the people.

mod changes;
mod chooses;
mod chosen;
mod price;
mod results;

pub use chooses::{Chooses, ChosenHas, ChosenStands, Turns};
pub use chosen::ChosenTemplate;
pub use price::{PRICE_COUNTRIES, price_country};
pub use results::{OthersReach, WebsiteDay};
