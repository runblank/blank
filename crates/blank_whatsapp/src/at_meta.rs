//! A number and the account it is in, as Meta describes them when it is asked.

use std::cmp::Reverse;

use serde_json::Value;

use crate::digits;

/// A number as Meta describes it. It has no `Debug`, so that the phone number is never
/// printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub struct NumberAtMeta {
    pub id: String,
    /// As Meta writes it, such as `+1 555-010-0100`.
    pub phone: String,
    /// The name customers see, and a new one that Meta is still checking.
    pub name: String,
    pub name_in_review: Option<String>,
    /// It is also used on a phone, in the WhatsApp Business app.
    pub on_phone: bool,
    /// Messages go through Meta's service for it, and so through Blank.
    pub works: bool,
    pub quality: Option<Quality>,
    pub blue_tick: bool,
    /// Missing when Meta doesn't say.
    pub people_a_day: Option<PeopleADay>,
    /// It may send 1,000 messages a second, and not only 80.
    pub fast: bool,
    /// When it last joined, as Meta writes it: the year first, so a later one sorts later.
    pub joined: String,
}

/// How good Meta finds what a number sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    High,
    Medium,
    Low,
}

impl Quality {
    pub fn name(self) -> &'static str {
        match self {
            Quality::High => "High",
            Quality::Medium => "Medium",
            Quality::Low => "Low",
        }
    }
}

/// How many people can be written to first in a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeopleADay {
    Most(u32),
    NoLimit,
}

impl PeopleADay {
    /// Reads Meta's name for it, such as `TIER_2K`.
    fn read(tier: &str) -> Option<PeopleADay> {
        let most = tier.strip_prefix("TIER_")?;
        if most == "UNLIMITED" {
            return Some(PeopleADay::NoLimit);
        }
        let (count, times) = match most.strip_suffix('K') {
            Some(thousands) => (thousands, 1000),
            None => (most, 1),
        };
        count
            .parse::<u32>()
            .ok()?
            .checked_mul(times)
            .map(PeopleADay::Most)
    }
}

impl NumberAtMeta {
    /// What Meta has to be asked for, so that a number can be read.
    pub const FIELDS: &'static str = "id,display_phone_number,verified_name,status,\
         platform_type,is_on_biz_app,quality_rating,is_official_business_account,\
         whatsapp_business_manager_messaging_limit,throughput,last_onboarded_time,\
         new_display_name,new_name_status";

    pub fn read(said: &Value) -> Option<NumberAtMeta> {
        let text = |name: &str| said[name].as_str().unwrap_or_default();
        let id = text("id");
        let phone = text("display_phone_number");
        if id.is_empty() || digits(phone).is_empty() {
            return None;
        }
        let gone = matches!(
            text("status"),
            "BANNED" | "DELETED" | "DISCONNECTED" | "MIGRATED" | "PENDING"
        );
        Some(NumberAtMeta {
            id: id.to_string(),
            phone: phone.to_string(),
            name: text("verified_name").to_string(),
            name_in_review: (text("new_name_status") == "PENDING_REVIEW")
                .then(|| text("new_display_name").to_string()),
            on_phone: said["is_on_biz_app"] == true,
            works: text("platform_type") == "CLOUD_API" && !gone,
            quality: match text("quality_rating") {
                "GREEN" => Some(Quality::High),
                "YELLOW" => Some(Quality::Medium),
                "RED" => Some(Quality::Low),
                _ => None,
            },
            blue_tick: said["is_official_business_account"] == true,
            fast: said["throughput"]["level"] == "HIGH",
            people_a_day: PeopleADay::read(text("whatsapp_business_manager_messaging_limit")),
            joined: text("last_onboarded_time").to_string(),
        })
    }

    /// Whether this is the phone number, however it is written.
    pub fn has_phone(&self, phone: &str) -> bool {
        digits(&self.phone) == digits(phone)
    }
}

/// An account as Meta describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountAtMeta {
    pub id: String,
    /// The business it belongs to, by Meta's id and by name.
    pub business_id: Option<String>,
    pub business: String,
    pub verified: bool,
    pub currency: Option<String>,
    /// As an ISO code of two letters.
    pub country: Option<String>,
    /// It accepted Meta's terms for offers.
    pub offer_terms: bool,
    /// Meta says that it can send.
    pub can_send: bool,
    /// Meta couldn't charge what it has to charge.
    pub not_paid: bool,
    /// What Meta says is wrong with the account or the business.
    pub problem: Option<String>,
}

/// Meta's number for a payment method that doesn't work.
const NOT_PAID: i64 = 141_006;

/// What Meta says about the health of one thing, such as `PHONE_NUMBER`.
fn health<'a>(said: &'a Value, of: &str) -> Option<&'a Value> {
    let all = said["health_status"]["entities"].as_array()?;
    all.iter().find(|entity| entity["entity_type"] == of)
}

/// What Meta says is wrong with this, in its own words, and what it says to do about it.
fn wrong(entity: &Value) -> Option<String> {
    if entity["can_send_message"] == "AVAILABLE" {
        return None;
    }
    let errors = entity["errors"].as_array().into_iter().flatten();
    let errors =
        errors.flat_map(|error| [&error["error_description"], &error["possible_solution"]]);
    let limits = entity["additional_info"].as_array().into_iter().flatten();
    let words: Vec<&str> = errors.chain(limits).filter_map(Value::as_str).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// What Meta says about a number only when it is asked for that by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MoreOfNumber {
    pub blue_tick: Option<TickAtMeta>,
    /// Whether it has a PIN. Meta no longer asks for one for every number.
    pub has_pin: Option<bool>,
    /// What is wrong with it, or that nothing is.
    pub problem: Option<Option<String>>,
}

/// How a request for the blue tick stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickAtMeta {
    NotAsked,
    Waiting,
    Given,
    Refused,
}

impl MoreOfNumber {
    /// What Meta can be asked for. Not every number has each of them.
    pub const FIELDS: [&'static str; 3] = [
        "official_business_account",
        "is_pin_enabled",
        "health_status",
    ];

    pub fn read(said: &Value) -> MoreOfNumber {
        let tick = said["official_business_account"]["oba_status"].as_str();
        MoreOfNumber {
            blue_tick: tick.and_then(|status| match status {
                "APPROVED" => Some(TickAtMeta::Given),
                "REJECTED" => Some(TickAtMeta::Refused),
                "PENDING" | "UNDER_REVIEW" => Some(TickAtMeta::Waiting),
                "NOT_STARTED" | "EXPIRED" | "CANCELLED" => Some(TickAtMeta::NotAsked),
                _ => None,
            }),
            has_pin: said["is_pin_enabled"].as_bool(),
            problem: health(said, "PHONE_NUMBER").map(wrong),
        }
    }
}

impl AccountAtMeta {
    /// What Meta has to be asked for, so that an account can be read.
    pub const FIELDS: &'static str = "id,name,currency,country,owner_business_info,\
         business_verification_status,marketing_messages_onboarding_status,health_status";

    pub fn read(said: &Value) -> Option<AccountAtMeta> {
        let text = |value: &Value| {
            let text = value.as_str().unwrap_or_default();
            (!text.is_empty()).then(|| text.to_string())
        };
        let owner = &said["owner_business_info"];
        let of_account = health(said, "WABA");
        let errors = of_account.and_then(|account| account["errors"].as_array());
        let problems = [of_account, health(said, "BUSINESS")];
        let problems: Vec<String> = problems.into_iter().flatten().filter_map(wrong).collect();
        Some(AccountAtMeta {
            id: text(&said["id"])?,
            business_id: text(&owner["id"]),
            business: text(&owner["name"])
                .or_else(|| text(&said["name"]))
                .unwrap_or_default(),
            verified: said["business_verification_status"] == "verified",
            currency: text(&said["currency"]),
            country: text(&said["country"]),
            offer_terms: said["marketing_messages_onboarding_status"] == "ONBOARDED",
            can_send: of_account.is_some_and(|entity| entity["can_send_message"] == "AVAILABLE"),
            not_paid: (errors.into_iter().flatten()).any(|error| error["error_code"] == NOT_PAID),
            problem: (!problems.is_empty()).then(|| problems.join(" ")),
        })
    }
}

/// Which number somebody has just connected, out of those in the account. Meta doesn't always
/// say it, so the one that joined last goes first. `known` are the numbers that already work
/// in Blank by Meta's ids, `wanted` is the phone number when one was to be connected again.
pub fn just_connected<'a>(
    numbers: &'a [NumberAtMeta],
    known: &[String],
    wanted: Option<&str>,
    on_phone: bool,
) -> Option<&'a NumberAtMeta> {
    // A number on the phone works right away, the other ones only once they are registered.
    let as_chosen =
        |number: &&NumberAtMeta| number.on_phone == on_phone && (number.works || !on_phone);
    let asked_for = wanted.and_then(|phone| numbers.iter().find(|number| number.has_phone(phone)));
    let mut latest: Vec<&NumberAtMeta> = numbers.iter().collect();
    latest.sort_by_key(|number| {
        let new = !known.contains(&number.id);
        // A new number without a time has only just joined.
        Reverse((new && number.joined.is_empty(), &number.joined, new))
    });
    asked_for
        .filter(as_chosen)
        .or_else(|| latest.iter().copied().find(as_chosen))
        .or(asked_for)
        .or(latest.first().copied())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn number(id: &str, phone: &str, on_phone: bool) -> NumberAtMeta {
        let said = json!({
            "id": id,
            "last_onboarded_time": format!("2027-01-0{id}T10:00:00+0000"),
            "display_phone_number": phone,
            "verified_name": "Name",
            "status": "CONNECTED",
            "platform_type": "CLOUD_API",
            "is_on_biz_app": on_phone,
            "quality_rating": "GREEN",
            "whatsapp_business_manager_messaging_limit": "TIER_2K",
        });
        NumberAtMeta::read(&said).expect("a number")
    }

    #[test]
    fn a_number_works_only_on_metas_service() {
        let read = number("1", "+91 90000 00001", true);
        assert!(read.works && read.on_phone && !read.blue_tick);
        assert!(read.quality == Some(Quality::High));
        assert!(read.people_a_day == Some(PeopleADay::Most(2000)));
        assert!(PeopleADay::read("TIER_250") == Some(PeopleADay::Most(250)));
        assert!(PeopleADay::read("TIER_UNLIMITED") == Some(PeopleADay::NoLimit));
        let left = json!({
            "id": "1",
            "display_phone_number": "+91 90000 00001",
            "status": "DISCONNECTED",
            "platform_type": "NOT_APPLICABLE",
        });
        assert!(NumberAtMeta::read(&left).is_some_and(|number| !number.works));
        assert!(NumberAtMeta::read(&json!({ "id": "1" })).is_none());
    }

    #[test]
    fn what_meta_says_is_wrong() {
        let health = json!({ "entities": [
            {
                "entity_type": "PHONE_NUMBER",
                "can_send_message": "LIMITED",
                "additional_info": ["The name has not been approved yet."],
            },
            {
                "entity_type": "WABA",
                "can_send_message": "BLOCKED",
                "errors": [{
                    "error_code": 141_006,
                    "error_description": "There is an error with your payment method.",
                    "possible_solution": "Add another one.",
                }],
            },
            { "entity_type": "BUSINESS", "can_send_message": "AVAILABLE" },
        ] });
        let account = AccountAtMeta::read(&json!({ "id": "1", "health_status": health }));
        let account = account.expect("an account");
        assert!(account.not_paid && !account.can_send);
        let words = "There is an error with your payment method. Add another one.";
        assert_eq!(account.problem.as_deref(), Some(words));
        let more = MoreOfNumber::read(&json!({ "health_status": health }));
        let words = "The name has not been approved yet.".to_string();
        assert_eq!(more.problem, Some(Some(words)));
        assert_eq!(MoreOfNumber::read(&json!({})), MoreOfNumber::default());
    }

    #[test]
    fn the_number_that_was_connected() {
        let numbers = [
            number("1", "+91 90000 00001", true),
            number("2", "+91 90000 00002", true),
            number("3", "+91 90000 00003", false),
        ];
        let known = ["1".to_string()];
        let found = |wanted, on_phone| {
            just_connected(&numbers, &known, wanted, on_phone).map(|number| number.id.as_str())
        };
        assert_eq!(found(None, true), Some("2"));
        assert_eq!(found(None, false), Some("3"));
        // One that works here already was connected once more.
        let known = ["2".to_string()];
        let again = just_connected(&numbers, &known, None, true);
        assert!(again.is_some_and(|number| number.id == "2"));
        // The one that was to be connected again goes first, however it is written.
        assert_eq!(found(Some("919000000001"), true), Some("1"));
        // Another number than the wanted one is a new number.
        assert_eq!(found(Some("+1 555 0100"), true), Some("2"));
        assert_eq!(found(Some("919000000001"), false), Some("3"));
        let known: Vec<String> = ["1", "2", "3"].map(String::from).to_vec();
        let again = just_connected(&numbers, &known, None, false);
        assert!(again.is_some_and(|number| number.id == "3"));
    }
}
