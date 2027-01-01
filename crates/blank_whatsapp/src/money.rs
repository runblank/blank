//! An amount of money.

use serde::{Deserialize, Serialize};

/// A whole number of the smallest unit, such as paise, and the currency it is in.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Money {
    pub amount: i64,
    /// The currency's three letters, such as INR.
    pub currency: String,
}
