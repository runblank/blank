//! The functions of the library: what each one takes and gives, how far it reaches and which
//! right it needs. A button and an agent call the same one, by the same name.
//!
//! A field that only a form fills in says so; an agent never needs it.

mod calls;
mod campaigns;
mod chats;
mod draft;
mod flows;
mod groups;
mod links;
mod list;
mod numbers;
mod selling;
mod templates;

use serde::{Deserialize, Serialize};

pub use calls::*;
pub use campaigns::*;
pub use chats::*;
pub use flows::*;
pub use groups::*;
pub use links::*;
pub use list::{FUNCTIONS, Listed, function};
pub use numbers::*;
pub use selling::*;
pub use templates::*;

/// Makes a type one function of the library: what it is called, how far it reaches, which right
/// on which table it needs, and what it gives. The type itself is what it takes.
macro_rules! library {
    ($takes:ident, $name:literal, $reach:ident, $right:ident $table:literal, $gives:ty) => {
        impl crate::Function for $takes {
            const NAME: &'static str = $name;
            const REACH: crate::Reach = crate::Reach::$reach;
            const NEEDS: (&'static str, crate::Right) =
                (concat!("whatsapp.", $table), crate::Right::$right);
            type With = Self;
            type Gives = $gives;
        }
    };
}
use library;

/// What a function gives when there is nothing more to say than that it is done.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Done {}

/// A message that Meta took. Whether it arrived stands on the message itself later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sent {
    /// The message's id.
    pub message: String,
    /// How it stands now, in the words of the table of messages.
    pub state: String,
}

/// How something stands now, in the words of its table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stands {
    pub name: String,
    pub state: String,
}

#[cfg(test)]
mod tests;
