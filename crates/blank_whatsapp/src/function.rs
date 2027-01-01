//! What every function of the library has in common. A button and an agent call the same one.

use serde::{Deserialize, Serialize, de::DeserializeOwned};

/// How far a function reaches. Whether something waits for a person's yes is decided from this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// Changes nothing.
    Looks,
    /// Changes something here or at Meta that can be put back. No customer gets a message.
    Inside,
    /// One person or one group gets a message.
    Person,
    /// Many people get a message, and it costs money.
    Many,
    /// Gives money back.
    Money,
    /// Can't be taken back.
    Final,
}

/// What somebody must be allowed to do with a table before a function runs for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Right {
    See,
    Add,
    Change,
    Delete,
}

/// One function: what it is called, how far it reaches, what it needs, takes and gives.
pub trait Function {
    const NAME: &'static str;
    const REACH: Reach;
    /// The table and the right on it that Postgres is asked for.
    const NEEDS: (&'static str, Right);
    type With: Serialize + DeserializeOwned;
    type Gives: Serialize + DeserializeOwned;
}
