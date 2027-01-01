//! WhatsApp as plain data and rules: what a message or a template is, what each function takes
//! and gives, and what Meta allows. This crate knows nothing of the network, of the database
//! or of the screen, so the app and the server can both use it.

mod function;
mod money;
mod refusal;

pub use function::{Function, Reach, Right};
pub use money::Money;
pub use refusal::{Fix, Refusal, stops};
