//! What Meta tells about the business's account and its numbers: connected or not, stopped,
//! locked, and what it decided. Nothing here is about a chat.

use serde_json::Value;

/// The kinds of change that are about the account or one of its numbers.
pub const ACCOUNT_FIELDS: [&str; 6] = [
    "account_update",
    "account_alerts",
    "account_review_update",
    "business_capability_update",
    "phone_number_name_update",
    "phone_number_quality_update",
];

/// One thing Meta told about an account. It has no `Debug`, so that a phone number in it is
/// never printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountNews {
    /// Meta's id of the account.
    pub account: String,
    /// When Meta told it, in seconds since 1970 (UTC).
    pub at: i64,
    pub said: AccountSaid,
}

/// What Meta told.
#[derive(Clone, PartialEq, Eq)]
pub enum AccountSaid {
    /// Something about the account or its numbers is different now. Meta has to be asked what
    /// it is, which is also right when this comes late or twice.
    Changed,
    /// Numbers stopped working in Blank. Which ones Meta doesn't say, so it has to be asked.
    Disconnected {
        /// Nobody opened WhatsApp on the number's phone for about two weeks.
        phone_unused: bool,
    },
    /// Meta holds these back.
    Stopped(Vec<Stop>),
    /// Nothing can be sent until Meta has reviewed the account.
    Locked,
    /// A review ended well.
    Unlocked,
    /// Meta decided about the name customers see. An approved one only counts once the number
    /// is registered again.
    NameDecided { phone: String, approved: bool },
    /// The business accepted Meta's terms for offers.
    OfferTerms,
    /// Nothing that Blank shows or does anything about.
    Nothing,
}

/// Something Meta holds back until a moment.
#[derive(Clone, PartialEq, Eq)]
pub struct Stop {
    pub what: Stopped,
    /// In seconds since 1970 (UTC).
    pub until: i64,
}

/// What Meta holds back.
#[derive(Clone, PartialEq, Eq)]
pub enum Stopped {
    /// Only templates. Who wrote in the last 24 hours can still be answered.
    Templates,
    /// Every message from every number.
    Messages,
    /// The calls one number makes. People can still call it.
    Calls { phone: String },
}

impl AccountNews {
    /// Reads one change of an event. `entry` is what it stands in, which says when it was and
    /// mostly which account it is about. Gives nothing when it is about something else, or
    /// can't be read.
    pub fn read(entry: &Value, change: &Value) -> Option<AccountNews> {
        let field = change["field"].as_str()?;
        let value = &change["value"];
        if !ACCOUNT_FIELDS.contains(&field) {
            return None;
        }
        // Who shares the account with whom is told under the id of Blank's own business, and
        // names the account inside.
        let account = value["waba_info"]["waba_id"]
            .as_str()
            .or_else(|| entry["id"].as_str())?;
        Some(AccountNews {
            account: account.to_string(),
            at: moment(&entry["time"])?,
            said: match field {
                "account_update" => update(value),
                "phone_number_name_update" => name_decided(value),
                _ => AccountSaid::Changed,
            },
        })
    }
}

fn update(value: &Value) -> AccountSaid {
    match value["event"].as_str().unwrap_or_default() {
        "PARTNER_REMOVED" | "ACCOUNT_DELETED" => AccountSaid::Disconnected {
            phone_unused: value["disconnection_info"]["reason"] == "PRIMARY_INACTIVITY",
        },
        "ACCOUNT_OFFBOARDED"
        | "ACCOUNT_RECONNECTED"
        | "PARTNER_ADDED"
        | "BUSINESS_PRIMARY_LOCATION_COUNTRY_UPDATE" => AccountSaid::Changed,
        "DISABLED_UPDATE" => match value["ban_info"]["waba_ban_state"].as_str() {
            Some("DISABLE") => AccountSaid::Locked,
            Some("REINSTATE") => AccountSaid::Unlocked,
            _ => AccountSaid::Nothing,
        },
        "ACCOUNT_RESTRICTION" => stopped(value),
        "MM_LITE_TERMS_SIGNED" => AccountSaid::OfferTerms,
        _ => AccountSaid::Nothing,
    }
}

fn stopped(value: &Value) -> AccountSaid {
    let phone = value["phone_number"].as_str();
    let stops: Vec<Stop> = value["restriction_info"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|restriction| {
            let what = match restriction["restriction_type"].as_str()? {
                "RESTRICTED_BIZ_INITIATED_MESSAGING" => Stopped::Templates,
                "RESTRICTED_CUSTOMER_INITIATED_MESSAGING" => Stopped::Messages,
                "RESTRICTED_BUSINESS_INITIATED_CALLING"
                | "RESTRICTED_BIZ_INITIATED_AND_USER_INITIATED_CALLING" => Stopped::Calls {
                    phone: digits(phone?),
                },
                _ => return None,
            };
            let until = moment(&restriction["expiration"])?;
            Some(Stop { what, until })
        })
        .collect();
    match stops.is_empty() {
        true => AccountSaid::Nothing,
        false => AccountSaid::Stopped(stops),
    }
}

fn name_decided(value: &Value) -> AccountSaid {
    match value["display_phone_number"].as_str() {
        Some(phone) => AccountSaid::NameDecided {
            phone: digits(phone),
            approved: value["decision"] == "APPROVED",
        },
        None => AccountSaid::Changed,
    }
}

/// A moment, which Meta writes as a number or as a text with one.
fn moment(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_str()?.parse().ok())
        .filter(|at| *at > 0)
}

/// A phone number as Meta writes it in an event: only its digits.
pub fn digits(phone: &str) -> String {
    phone.chars().filter(char::is_ascii_digit).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(field: &str, value: Value) -> Option<AccountNews> {
        let entry = json!({ "id": "102", "time": 1_743_451_903 });
        AccountNews::read(&entry, &json!({ "field": field, "value": value }))
    }

    fn said(value: Value) -> Option<AccountSaid> {
        read("account_update", value).map(|news| news.said)
    }

    #[test]
    fn a_number_left_behind_names_the_account_inside() {
        let news = read(
            "account_update",
            json!({
                "event": "PARTNER_REMOVED",
                "waba_info": { "waba_id": "980", "owner_business_id": "232" },
                "disconnection_info": { "reason": "PRIMARY_INACTIVITY", "initiated_by": "SYSTEM" },
            }),
        );
        let phone_unused = true;
        assert!(
            news == Some(AccountNews {
                account: "980".to_string(),
                at: 1_743_451_903,
                said: AccountSaid::Disconnected { phone_unused },
            })
        );
        assert!(read("messages", json!({})).is_none());
    }

    #[test]
    fn what_is_stopped_and_until_when() {
        let stop =
            |kind: &str, until: Value| json!({ "restriction_type": kind, "expiration": until });
        let value = json!({
            "event": "ACCOUNT_RESTRICTION",
            "restriction_info": [
                stop("RESTRICTED_BIZ_INITIATED_MESSAGING", json!(1_800_000_000)),
                stop("RESTRICTED_CUSTOMER_INITIATED_MESSAGING", json!("1800000001")),
                stop("RESTRICTED_ADD_PHONE_NUMBER_ACTION", json!(1_800_000_002)),
            ],
        });
        let stopped = |what, until| Stop { what, until };
        assert!(
            said(value)
                == Some(AccountSaid::Stopped(vec![
                    stopped(Stopped::Templates, 1_800_000_000),
                    stopped(Stopped::Messages, 1_800_000_001),
                ]))
        );
    }

    #[test]
    fn a_lock_and_its_end() {
        let ban = |state: &str| {
            said(json!({
                "event": "DISABLED_UPDATE",
                "ban_info": { "waba_ban_state": state, "waba_ban_date": "April 17, 2025" },
            }))
        };
        assert!(ban("DISABLE") == Some(AccountSaid::Locked));
        assert!(ban("REINSTATE") == Some(AccountSaid::Unlocked));
        assert!(ban("SCHEDULE_FOR_DISABLE") == Some(AccountSaid::Nothing));
    }
}
