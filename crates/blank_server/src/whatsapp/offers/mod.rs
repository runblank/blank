//! Offers: how the business stands with Meta's service for them, and what is set there.

use blank_db::WhatsAppAccount;
use blank_whatsapp::OfferChanges;
use serde::de::DeserializeOwned;

mod settings;

pub(super) use settings::look;

/// The names under which an account keeps what is set for offers.
const CHANGES: &str = "changes";
const AGREEMENT: &str = "agreement";
const META_CHOOSES: &str = "meta_chooses";

/// One thing that an account keeps about offers.
fn kept<T: DeserializeOwned>(account: &WhatsAppAccount, name: &str) -> Option<T> {
    serde_json::from_value(account.offers.get(name)?.clone()).ok()
}

/// What Meta may change in an offer when its template says nothing else.
pub(super) fn usual(account: &WhatsAppAccount) -> OfferChanges {
    kept(account, CHANGES).unwrap_or_default()
}
