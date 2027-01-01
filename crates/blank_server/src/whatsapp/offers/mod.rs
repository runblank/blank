//! Offers: how the business stands with Meta's service for them, and what is set there.

use blank_db::WhatsAppAccount;
use blank_protocol::whatsapp::Agreement;
use blank_whatsapp::OfferChanges;
use serde::de::DeserializeOwned;

mod agreement;
mod prices;
mod results;
mod set;
mod settings;
mod standing;
mod website;

pub(super) use agreement::send_agreement;
pub(super) use prices::prices;
pub(super) use results::{count_campaigns, count_offers, on_website};
pub(super) use set::set_offers;
pub(super) use settings::look;
pub(super) use standing::{Looked, look_now, offers, opened};
pub(super) use website::count_website;

/// The names under which an account keeps what is set for offers.
const CHANGES: &str = "changes";
const SHARES_TAPS: &str = "shares_taps";
const WEBSITE: &str = "website";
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

/// Whether Meta lets the business run campaigns where it chooses the people.
pub(super) fn meta_chooses(account: &WhatsAppAccount) -> bool {
    kept(account, META_CHOOSES).unwrap_or_default()
}

/// Whether Meta is told who read and tapped. It is, as long as nobody says no.
fn shares_taps(account: &WhatsAppAccount) -> bool {
    chosen_to_share(account).unwrap_or(true)
}

/// The same as somebody chose it in Blank. Otherwise it is as the account is set at Meta.
pub(super) fn chosen_to_share(account: &WhatsAppAccount) -> Option<bool> {
    kept(account, SHARES_TAPS)
}

/// Whether the business signed what Meta wants before a highest price can be set.
pub(super) fn takes_prices(account: &WhatsAppAccount) -> bool {
    matches!(kept(account, AGREEMENT), Some(Agreement::Signed { .. }))
}
