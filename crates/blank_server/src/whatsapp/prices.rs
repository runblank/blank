//! What Meta charges the business. Every cost that is known before Meta reports it is worked
//! out here.

use blank_db::{Database, WhatsAppBy};
use blank_whatsapp::{Charge, Clock, Money, country_of_phone, list_price};

use crate::{
    shared::{Shared, unix_secs},
    whatsapp::reading::cost,
};

/// Meta's prices of today for the account.
pub(in crate::whatsapp) struct PriceList {
    /// The currency the account pays in.
    pub(in crate::whatsapp) currency: String,
    /// The country of the business, by its code of two letters.
    pub(in crate::whatsapp) home: Option<String>,
    /// Today, like `2027-01-31`.
    day: String,
}

impl PriceList {
    /// Nothing while it isn't known in which currency the account pays.
    pub(in crate::whatsapp) async fn now(
        shared: &Shared,
        db: &Database,
    ) -> anyhow::Result<Option<PriceList>> {
        // The account is Blank's own to know: whoever asks may not see all of it.
        let own = shared.database();
        let own = own.as_ref().unwrap_or(db);
        let account = own.whatsapp_account(WhatsAppBy::Blank).await?;
        let day = Clock::of(Some(db.time_zone())).day(unix_secs() as i64);
        Ok(account.and_then(|account| {
            Some(PriceList {
                currency: account.currency?,
                home: account.country,
                day,
            })
        }))
    }

    /// What one costs in a country, in ten-thousandths of the currency. Nothing when Blank
    /// doesn't know.
    pub(in crate::whatsapp) fn each(&self, charge: Charge, country: &str) -> Option<i64> {
        let each = list_price(charge, country, &self.currency, &self.day)?;
        each.try_into().ok()
    }

    /// What one costs in the country of the business.
    pub(in crate::whatsapp) fn at_home(&self, charge: Charge) -> Option<Money> {
        let each = self.each(charge, self.home.as_deref()?)?;
        Some(cost(each, &self.currency))
    }

    /// What it costs for all of them, counted by their phone numbers or the first four digits
    /// of these. Somebody without one is known by Meta's id. Rounded only in the end.
    pub(in crate::whatsapp) fn sum(
        &self,
        charge: Charge,
        people: &[(String, u64)],
    ) -> Option<Money> {
        let mut sum = 0_i64;
        for (who, count) in people {
            // Meta's ids begin with the country: IN.1234. It has a price for every country, also
            // for those it doesn't name.
            let country = who.split_once('.').map(|(country, _)| country);
            let country = country.or_else(|| country_of_phone(who));
            let each = self.each(charge, country.unwrap_or_default())?;
            sum = sum.saturating_add(each.saturating_mul((*count).try_into().ok()?));
        }
        Some(cost(sum, &self.currency))
    }
}
