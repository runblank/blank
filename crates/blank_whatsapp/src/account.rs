//! What Meta tells about the business's account and its numbers: connected or not, stopped,
//! locked, and what it decided. Nothing here is about a chat.

use serde_json::Value;

/// The kinds of change that are about the account or one of its numbers.
pub const ACCOUNT_FIELDS: [&str; 8] = [
    "account_update",
    "account_settings_update",
    "account_alerts",
    "account_review_update",
    "business_capability_update",
    "business_username_updates",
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
    Disconnected(WhyLeft),
    /// Meta holds these back.
    Stopped(Vec<Stop>),
    /// Nothing can be sent until Meta has reviewed the account.
    Locked,
    /// A review ended well.
    Unlocked,
    /// Meta decided about the name customers see. An approved one only counts once the number
    /// is registered again.
    NameDecided { phone: String, approved: bool },
    /// Meta gave the number with this id the blue tick, or said no.
    BlueTick { number: String, given: bool },
    /// The username of a number is another one now, or none. Meta has to be asked which.
    Username { phone: String },
    /// Whether the business may go on writing without a template once the 24 hours are over.
    WithoutTemplate(WithoutTemplate),
    /// The business accepted Meta's terms for offers.
    OfferTerms,
    /// How the number with this id at Meta takes calls is different now. Meta also tells it
    /// when Blank changed it.
    CallsSet { number: String },
    /// Meta turned on the voicemail of a number, because too many calls went unanswered.
    VoicemailForced { phone: String },
    /// Nothing that Blank shows or does anything about.
    Nothing,
}

/// Why a number that is also on a phone stopped working in Blank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhyLeft {
    /// Nobody opened WhatsApp on its phone for about two weeks.
    PhoneUnused,
    /// Somebody disconnected it on its phone.
    OnItsPhone,
    /// Meta doesn't say.
    #[default]
    NotSaid,
}

impl WhyLeft {
    fn read(value: &Value) -> WhyLeft {
        let about = &value["disconnection_info"];
        if about["reason"] == "PRIMARY_INACTIVITY" {
            WhyLeft::PhoneUnused
        } else if about["initiated_by"] == "USER" {
            WhyLeft::OnItsPhone
        } else {
            WhyLeft::NotSaid
        }
    }

    /// The words that stand with the number.
    pub fn words(self) -> Option<&'static str> {
        match self {
            WhyLeft::PhoneUnused => {
                Some("nobody opened WhatsApp Business on its phone for two weeks")
            }
            WhyLeft::OnItsPhone => Some("it was disconnected on its phone"),
            WhyLeft::NotSaid => None,
        }
    }

    /// Finds it again by these words.
    pub fn of(words: Option<&str>) -> WhyLeft {
        let all = [WhyLeft::PhoneUnused, WhyLeft::OnItsPhone];
        let found = all.into_iter().find(|why| why.words() == words);
        found.unwrap_or_default()
    }
}

/// What Meta says about writing without a template. It is only for what is no offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WithoutTemplate {
    /// Meta read messages as offers. The next ones can end it.
    Warned,
    /// It is over until this moment. The largest number when it is for good.
    Stopped {
        until: i64,
    },
    Allowed,
}

impl WithoutTemplate {
    /// Reads what Meta calls the misuse, and until when it restricts the business for it.
    fn read(value: &Value) -> Option<WithoutTemplate> {
        let kind = value["violation_info"]["violation_type"].as_str()?;
        let kind = kind.strip_prefix("DIRECT_SEND_UTILITY_")?;
        let restrictions = value["restriction_info"].as_array();
        let ends = restrictions.into_iter().flatten();
        let until = ends.filter_map(|one| moment(&one["expiration"])).max();
        Some(match (kind.trim_start_matches("CATEGORY_ABUSE_"), until) {
            ("UNBAN" | "RATE_LIMIT_RECOVERY", _) => WithoutTemplate::Allowed,
            ("OFFBOARD", _) => WithoutTemplate::Stopped { until: i64::MAX },
            // Some still go through. Meta refuses the ones that are too many.
            ("RATE_LIMIT", _) | (_, None) => WithoutTemplate::Warned,
            (_, Some(until)) => WithoutTemplate::Stopped { until },
        })
    }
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
    /// The calls of people to one number.
    CallsIn { phone: String },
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
            // What is said of the settings for calls has its time inside.
            at: moment(&entry["time"]).or_else(|| moment(&value["timestamp"]))?,
            said: match field {
                "account_update" => update(value),
                "account_settings_update" => calls_set(value),
                "phone_number_name_update" => name_decided(value),
                "account_alerts" => alert(value),
                "business_username_updates" => username(value),
                _ => AccountSaid::Changed,
            },
        })
    }
}

/// What Meta holds back from an account, as far as it has told. News can come late, twice or
/// in the wrong order, and this is the same in the end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// Since when nothing can be sent until a review ends well.
    pub locked_at: Option<i64>,
    /// When a review last ended well.
    pub unlocked_at: Option<i64>,
    /// Until when only templates, or every message, are held back.
    pub templates_until: Option<i64>,
    pub messages_until: Option<i64>,
    /// When Meta last told one of the two.
    pub stopped_at: Option<i64>,
}

impl Held {
    /// Takes in what Meta told at this moment. What is not about holding back changes nothing.
    pub fn hear(&mut self, at: i64, said: &AccountSaid) {
        if self.unlocked_at.is_some_and(|ended| at <= ended) {
            return;
        }
        match said {
            AccountSaid::Locked => {
                self.locked_at = self.locked_at.max(Some(at));
            }
            AccountSaid::Unlocked => {
                self.unlocked_at = Some(at);
                self.locked_at = self.locked_at.filter(|since| *since > at);
                if self.stopped_at.is_none_or(|told| told <= at) {
                    self.templates_until = None;
                    self.messages_until = None;
                }
            }
            AccountSaid::Stopped(stops) => {
                for stop in stops {
                    let until = match stop.what {
                        Stopped::Templates => &mut self.templates_until,
                        Stopped::Messages => &mut self.messages_until,
                        Stopped::Calls { .. } | Stopped::CallsIn { .. } => continue,
                    };
                    *until = (*until).max(Some(stop.until));
                    self.stopped_at = self.stopped_at.max(Some(at));
                }
            }
            _ => {}
        }
    }
}

fn update(value: &Value) -> AccountSaid {
    match value["event"].as_str().unwrap_or_default() {
        "PARTNER_REMOVED" | "ACCOUNT_DELETED" => AccountSaid::Disconnected(WhyLeft::read(value)),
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
        "CALLING_VOICEMAIL_AUTO_ENABLED" => match value["phone_number"].as_str() {
            Some(phone) => AccountSaid::VoicemailForced {
                phone: digits(phone),
            },
            None => AccountSaid::Changed,
        },
        _ => AccountSaid::Nothing,
    }
}

fn stopped(value: &Value) -> AccountSaid {
    if let Some(said) = WithoutTemplate::read(value) {
        return AccountSaid::WithoutTemplate(said);
    }
    let phone = value["phone_number"].as_str().map(digits);
    let mut stops = Vec::new();
    for restriction in value["restriction_info"].as_array().into_iter().flatten() {
        let Some(until) = moment(&restriction["expiration"]) else {
            continue;
        };
        let kind = restriction["restriction_type"].as_str().unwrap_or_default();
        let calls = phone.clone().map(|phone| Stopped::Calls { phone });
        let calls_in = phone.clone().map(|phone| Stopped::CallsIn { phone });
        let what = match kind {
            "RESTRICTED_BIZ_INITIATED_MESSAGING" => [Some(Stopped::Templates), None],
            "RESTRICTED_CUSTOMER_INITIATED_MESSAGING" => [Some(Stopped::Messages), None],
            "RESTRICTED_BUSINESS_INITIATED_CALLING" => [calls, None],
            "RESTRICTED_USER_INITIATED_CALLING" => [None, calls_in],
            "RESTRICTED_BIZ_INITIATED_AND_USER_INITIATED_CALLING" => [calls, calls_in],
            _ => continue,
        };
        stops.extend(what.into_iter().flatten().map(|what| Stop { what, until }));
    }
    match stops.is_empty() {
        true => AccountSaid::Nothing,
        false => AccountSaid::Stopped(stops),
    }
}

fn alert(value: &Value) -> AccountSaid {
    let given = match value["alert_info"]["alert_type"].as_str() {
        Some("OBA_APPROVED") => true,
        Some("OBA_REJECTED") => false,
        _ => return AccountSaid::Changed,
    };
    let number = match &value["entity_id"] {
        Value::Number(id) => id.to_string(),
        id => id.as_str().unwrap_or_default().to_string(),
    };
    AccountSaid::BlueTick { number, given }
}

fn username(value: &Value) -> AccountSaid {
    match value["display_phone_number"].as_str() {
        Some(phone) => AccountSaid::Username {
            phone: digits(phone),
        },
        None => AccountSaid::Nothing,
    }
}

fn calls_set(value: &Value) -> AccountSaid {
    match value["phone_number_settings"]["phone_number_id"].as_str() {
        Some(number) => AccountSaid::CallsSet {
            number: number.to_string(),
        },
        None => AccountSaid::Nothing,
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

/// A moment as Meta gives it, in seconds since 1970 (UTC), as a number or as text.
pub(crate) fn moment(value: &Value) -> Option<i64> {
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
        assert!(
            news == Some(AccountNews {
                account: "980".to_string(),
                at: 1_743_451_903,
                said: AccountSaid::Disconnected(WhyLeft::PhoneUnused),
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
                stop("RESTRICTED_BIZ_INITIATED_AND_USER_INITIATED_CALLING", json!(1_800_000_003)),
            ],
            "phone_number": "+91 90000 00002",
        });
        let stopped = |what, until| Stop { what, until };
        let phone = || "919000000002".to_string();
        assert!(
            said(value)
                == Some(AccountSaid::Stopped(vec![
                    stopped(Stopped::Templates, 1_800_000_000),
                    stopped(Stopped::Messages, 1_800_000_001),
                    stopped(Stopped::Calls { phone: phone() }, 1_800_000_003),
                    stopped(Stopped::CallsIn { phone: phone() }, 1_800_000_003),
                ]))
        );
    }

    #[test]
    fn writing_without_a_template_ends_and_comes_back() {
        let told = |kind: &str, until: Option<i64>| {
            let kind = format!("DIRECT_SEND_UTILITY_{kind}");
            let mut value = json!({
                "event": "ACCOUNT_RESTRICTION",
                "violation_info": { "violation_type": kind },
            });
            if let Some(until) = until {
                let what = "RESTRICTED_DIRECT_SEND_UTILITY_TEMPLATES";
                let stop = json!({ "restriction_type": what, "expiration": until });
                value["restriction_info"] = json!([stop]);
            }
            match said(value) {
                Some(AccountSaid::WithoutTemplate(said)) => Some(said),
                _ => None,
            }
        };
        let (until, warned) = (1_800_000_000, Some(WithoutTemplate::Warned));
        assert_eq!(told("CATEGORY_ABUSE_WARN", None), warned);
        assert_eq!(told("TEMPLATE_ABUSE", None), warned);
        assert_eq!(told("CATEGORY_ABUSE_RATE_LIMIT", Some(until)), warned);
        let stopped = Some(WithoutTemplate::Stopped { until });
        assert_eq!(told("CATEGORY_ABUSE_STRIKE_1", Some(until)), stopped);
        let stopped = Some(WithoutTemplate::Stopped { until: i64::MAX });
        assert_eq!(told("CATEGORY_ABUSE_OFFBOARD", Some(until)), stopped);
        let allowed = Some(WithoutTemplate::Allowed);
        assert_eq!(told("CATEGORY_ABUSE_UNBAN", None), allowed);
        assert_eq!(told("CATEGORY_ABUSE_RATE_LIMIT_RECOVERY", None), allowed);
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

    #[test]
    fn what_is_held_back_is_the_same_in_any_order() {
        let stop = |until| {
            let what = Stopped::Templates;
            AccountSaid::Stopped(vec![Stop { what, until }])
        };
        let news = [
            (10, stop(500)),
            (20, AccountSaid::Locked),
            (30, AccountSaid::Unlocked),
            (40, stop(900)),
            (50, stop(700)),
            (60, AccountSaid::Locked),
        ];
        let hear = |order: &[usize]| {
            let mut held = Held::default();
            for at in order {
                held.hear(news[*at].0, &news[*at].1);
            }
            held
        };
        let in_order = hear(&[0, 1, 2, 3, 4, 5]);
        assert_eq!(in_order.locked_at, Some(60));
        assert_eq!(in_order.templates_until, Some(900));
        assert_eq!(hear(&[2, 1, 0, 1, 4, 3, 3, 5, 5]), in_order);
        assert_eq!(hear(&[5, 1, 4, 3, 0, 2]), in_order);
        // A lock that is heard of after its end doesn't come back.
        assert_eq!(hear(&[2, 1]).locked_at, None);
    }
}
