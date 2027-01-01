//! What Meta is told about a campaign where it chooses the people, and how it says that one
//! stands.

use serde_json::{Map, Value, json};

use crate::{
    Clock, HighestPrice, LooksFor,
    failures::{CampaignTrouble, Effect},
};

/// The numbers and the time within which Meta chooses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chooses {
    /// Meta's ids of the number it goes out from, and of the list of people.
    pub number: String,
    pub list: String,
    pub looks_for: LooksFor,
    /// In the smallest unit of the account's currency, in total or for each day.
    pub budget: i64,
    pub each_day: bool,
    /// In seconds since 1970 (UTC). It goes on until somebody ends it when there is no end.
    pub starts: i64,
    pub ends: Option<i64>,
}

/// How a campaign stands at Meta, by the names it has in Blank, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChosenStands {
    pub state: &'static str,
    pub why: Option<String>,
}

fn moment_of(written: &Value) -> Option<i64> {
    Clock::stamped(written.as_str()?)
}

/// What Meta has of the numbers and the time of a campaign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChosenHas {
    pub budget: i64,
    pub each_day: bool,
    pub starts: Option<i64>,
    pub ends: Option<i64>,
}

impl ChosenHas {
    /// Reads it from what Meta says about the template of a campaign. Nothing without a budget.
    pub fn read(said: &Value) -> Option<ChosenHas> {
        let spec = &said[Chooses::AT_META];
        let amount = |name: &str| {
            let amount = &spec[name];
            let amount = amount.as_i64().or_else(|| amount.as_str()?.parse().ok());
            amount.filter(|amount| *amount > 0)
        };
        let each_day = amount("daily_budget");
        Some(ChosenHas {
            budget: each_day.or_else(|| amount("lifetime_budget"))?,
            each_day: each_day.is_some(),
            starts: moment_of(&spec["start_time"]),
            ends: moment_of(&spec["end_time"]),
        })
    }

    /// Whether Meta made this change, by what it says about the campaign after it.
    pub fn took(said: &Value, change: &Value) -> bool {
        let (spec, has) = (&said[Chooses::AT_META], ChosenHas::read(said));
        let mut changed = change.as_object().into_iter().flatten();
        changed.all(|(name, new)| match name.as_str() {
            "start_time" => has.is_some_and(|has| has.starts == moment_of(new)),
            "end_time" => has.is_some_and(|has| has.ends == moment_of(new)),
            "daily_budget" | "lifetime_budget" => has.is_some_and(|has| {
                let has_it = has.each_day == (name == "daily_budget");
                new.as_i64() == has_it.then_some(has.budget)
            }),
            "status" => match new.as_str() {
                Some("DELETED") => matches!(spec["status"].as_str(), Some("DELETED" | "ARCHIVED")),
                _ => spec["status"] == *new,
            },
            _ => false,
        })
    }
}

fn moment(at: i64) -> Value {
    Clock::of(Some("UTC")).stamp(at).into()
}

impl Chooses {
    /// What this is called where a template is made, changed or read.
    pub const AT_META: &'static str = HighestPrice::AT_META;

    /// Whether a template at Meta is the one of a campaign, which nobody sends by themselves.
    pub fn is_one(template: &Value) -> bool {
        !template[Chooses::AT_META]["targeting"].is_null()
    }

    /// Everything, for a new campaign.
    pub fn for_meta(&self) -> Value {
        let mut all = json!({
            "whatsapp_business_phone_number_id": self.number,
            "optimization_goal": match self.looks_for {
                LooksFor::Deliveries => "REACH",
                LooksFor::LinkTaps => "LINK_CLICKS",
            },
            "bid_strategy": "LOWEST_COST_WITHOUT_CAP",
            "start_time": moment(self.starts),
            "targeting": self.targeting(),
            self.budget_is(): self.budget,
        });
        if let Some(ends) = self.ends {
            all["end_time"] = moment(ends);
        }
        all
    }

    /// Only what is new, for a campaign that Meta has. What it looks for and its number stay.
    pub fn for_change(&self, before: &Chooses) -> Value {
        let mut new = Map::new();
        let mut put = |name: &str, value: Value| drop(new.insert(name.to_string(), value));
        if self.starts != before.starts {
            put("start_time", moment(self.starts));
        }
        if self.ends != before.ends {
            put("end_time", self.ends.map_or(Value::Null, moment));
        }
        if (self.budget, self.each_day) != (before.budget, before.each_day) {
            put(self.budget_is(), self.budget.into());
        }
        if self.each_day != before.each_day {
            put(before.budget_is(), Value::Null);
        }
        if self.list != before.list {
            put("targeting", self.targeting());
        }
        new.into()
    }

    fn targeting(&self) -> Value {
        json!({ "custom_audiences": [self.list] })
    }

    fn budget_is(&self) -> &'static str {
        match self.each_day {
            true => "daily_budget",
            false => "lifetime_budget",
        }
    }
}

/// What only turns a campaign on, off or to its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turns {
    On,
    Off,
    ToItsEnd,
}

impl Turns {
    pub fn for_meta(self) -> Value {
        json!({ "status": match self {
            Turns::On => "ACTIVE",
            Turns::Off => "PAUSED",
            Turns::ToItsEnd => "DELETED",
        } })
    }
}

impl ChosenStands {
    /// Reads how the template of a campaign stands. Nothing when Meta says something new.
    pub fn read(said: &Value) -> Option<ChosenStands> {
        let spec = &said[Chooses::AT_META];
        let reasons = spec["delivery_substatuses"].as_array();
        let reasons = reasons.into_iter().flatten().filter_map(Value::as_str);
        // Some only say that it began or goes on.
        let why = reasons
            .clone()
            .find(|reason| CampaignTrouble::of(reason).is_some());
        let stands = |state| {
            Some(ChosenStands {
                state,
                why: why.map(str::to_string),
            })
        };
        if matches!(spec["status"].as_str(), Some("DELETED" | "ARCHIVED")) {
            return stands("finished");
        }
        let is_rejected = said["status"] == "REJECTED" || spec["delivery_status"] == "REJECTED";
        if is_rejected {
            return Some(ChosenStands {
                state: "rejected",
                why: Some("TEMPLATE_REJECTED".to_string()),
            });
        }
        match spec["delivery_status"].as_str()? {
            "IN_REVIEW" => stands("in review"),
            "SCHEDULED" => stands("scheduled"),
            "ACTIVE" | "SENDING_LIMITED" => stands("sending"),
            "NOT_SENDING" => stands("stopped"),
            "OFF" => stands("paused"),
            "COMPLETED" => stands("finished"),
            _ => None,
        }
    }

    /// The same when Meta only said in an event why it stands like that.
    pub fn because(mut self, title: Option<&str>) -> ChosenStands {
        let fits = |title: &&str| {
            let effect = CampaignTrouble::of(title).map(|trouble| trouble.effect);
            matches!(
                (self.state, effect),
                ("stopped", Some(Effect::Stopped)) | ("sending", Some(Effect::Slower))
            )
        };
        if self.why.is_none() {
            self.why = title.filter(fits).map(str::to_string);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_campaign_is_told_to_meta_and_only_what_is_new_later() {
        let before = Chooses {
            number: "1".to_string(),
            list: "2".to_string(),
            looks_for: LooksFor::LinkTaps,
            budget: 150_000,
            each_day: false,
            starts: 1_798_783_200,
            ends: Some(1_799_215_200),
        };
        let all = before.for_meta();
        assert_eq!(all["lifetime_budget"], 150_000);
        assert_eq!(all["start_time"], "2027-01-01T06:00:00+00:00");
        assert_eq!(all["targeting"]["custom_audiences"], json!(["2"]));
        let after = Chooses {
            budget: 20_000,
            each_day: true,
            ..before.clone()
        };
        let new = json!({ "daily_budget": 20_000, "lifetime_budget": null });
        assert_eq!(after.for_change(&before), new);
        assert_eq!(before.for_change(&before), json!({}));
    }

    #[test]
    fn whether_meta_made_a_change_is_read_from_the_campaign() {
        let said = json!({ "optimization_spec": {
            "status": "PAUSED", "lifetime_budget": "1500000", "end_time": "2027-01-06T06:00:00+0000",
        } });
        let has = ChosenHas::read(&said).unwrap();
        assert_eq!((has.budget, has.each_day), (1_500_000, false));
        assert_eq!(has.ends, Some(1_799_215_200));
        let took = |change: Value| ChosenHas::took(&said, &change);
        assert!(took(
            json!({ "lifetime_budget": 1_500_000, "daily_budget": null })
        ));
        assert!(!took(json!({ "lifetime_budget": 150_000 })));
        assert!(!took(
            json!({ "daily_budget": 1_500_000, "lifetime_budget": null })
        ));
        assert!(took(json!({ "end_time": moment(1_799_215_200) })));
        assert!(!took(json!({ "end_time": null })));
        assert!(took(Turns::Off.for_meta()));
        assert!(!took(Turns::ToItsEnd.for_meta()));
    }

    #[test]
    fn how_meta_says_it_stands() {
        let read = |status: &str, delivery: &str, reasons: &[&str]| {
            let spec = json!({
                "status": "ACTIVE", "delivery_status": delivery, "delivery_substatuses": reasons,
            });
            let said = json!({ "status": status, "optimization_spec": spec });
            let stands = ChosenStands::read(&said).unwrap();
            (stands.state, stands.why)
        };
        let why = |why: &str| Some(why.to_string());
        let started = read("APPROVED", "ACTIVE", &["CAMPAIGN_STARTED"]);
        assert_eq!(started, ("sending", None));
        let reasons = ["CAMPAIGN_STARTED", "ACCOUNT_BILLING_LIMIT_REACHED"];
        let slow = read("APPROVED", "SENDING_LIMITED", &reasons);
        assert_eq!(slow, ("sending", why("ACCOUNT_BILLING_LIMIT_REACHED")));
        let rejected = read("REJECTED", "NOT_SENDING", &[]);
        assert_eq!(rejected, ("rejected", why("TEMPLATE_REJECTED")));
        let stands = ChosenStands {
            state: "stopped",
            why: None,
        };
        assert_eq!(stands.clone().because(Some("USER_PAUSED")).why, None);
        let removed = stands.because(Some("CUSTOMER_LIST_REMOVED"));
        assert_eq!(removed.why, why("CUSTOMER_LIST_REMOVED"));
    }
}
