//! What Meta tells about a template by itself: what its review said, a pause, another
//! category, how good it is, and that somebody changed or deleted it at Meta.

use serde_json::Value;

use crate::{Category, account::moment};

use super::{
    from_meta::language,
    state::{
        ARCHIVED_FOR, FIRST_PAUSE, PAUSED_BECAUSE, SECOND_PAUSE, TemplateState, rejected_because,
    },
};

/// The kinds of change that are about a template.
pub const TEMPLATE_FIELDS: [&str; 5] = [
    "message_template_status_update",
    "message_template_quality_update",
    "message_template_components_update",
    "template_category_update",
    "message_template_optimization_spec_update",
];

/// The kind of change that says a template is an offer although it was sent as something else.
/// It may be one that Meta made of a message that was written without a template.
pub const OFFER_FIELD: &str = "template_correct_category_detection";

/// Meta's id of the template it read as an offer.
pub fn read_as_offer(change: &Value) -> Option<String> {
    let value = &change["value"];
    let is_one = change["field"] == OFFER_FIELD && value["correct_category"] == "MARKETING";
    match &value["message_template_id"] {
        Value::Number(id) if is_one => Some(id.to_string()),
        id if is_one => id.as_str().map(str::to_string),
        _ => None,
    }
}

/// One thing Meta told about a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TemplateNews {
    /// Meta's id of the account and of the template.
    pub account: String,
    pub id: String,
    pub name: String,
    pub language: String,
    /// When Meta told it, in seconds since 1970 (UTC).
    pub at: i64,
    pub said: TemplateSaid,
    /// Meta's word for why, which for a campaign where Meta chooses is one of its reasons.
    pub title: Option<String>,
}

/// What Meta told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TemplateSaid {
    /// How it stands now.
    Stands(Stands),
    /// Its words, its highest price or how good it is are others now, or it is back from being
    /// archived. Meta has to be asked what it is, which is also right when this comes late or
    /// twice.
    Changed,
    Deleted,
    /// Meta will move it at this moment.
    Moves {
        to: Category,
        on: i64,
    },
    Moved {
        from: Category,
        to: Category,
    },
    /// Nothing that Blank shows or does anything about.
    Nothing,
}

/// How Meta says a template stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stands {
    pub state: TemplateState,
    pub why: Option<String>,
    /// When it became so.
    pub since: i64,
    /// When a pause is over, or when an archived one is deleted.
    pub until: Option<i64>,
}

impl TemplateNews {
    /// Reads one change out of an event. Nothing when it is about something else or can't be
    /// read.
    pub fn read(entry: &Value, change: &Value) -> Option<TemplateNews> {
        let field = change["field"].as_str()?;
        let value = &change["value"];
        if !TEMPLATE_FIELDS.contains(&field) {
            return None;
        }
        let text = |name: &str| value[name].as_str().map(str::to_string);
        let id = match &value["message_template_id"] {
            Value::Number(id) => id.to_string(),
            id => id.as_str()?.to_string(),
        };
        let at = moment(&entry["time"])?;
        Some(TemplateNews {
            account: entry["id"].as_str()?.to_string(),
            id,
            name: text("message_template_name")?,
            language: language(&text("message_template_language")?),
            at,
            said: match field {
                "message_template_status_update" => status(value, at),
                "template_category_update" => category(value),
                _ => TemplateSaid::Changed,
            },
            title: value["other_info"]["title"].as_str().map(str::to_string),
        })
    }
}

fn status(value: &Value, at: i64) -> TemplateSaid {
    let event = value["event"].as_str().unwrap_or_default();
    let state = match event {
        "DELETED" | "PENDING_DELETION" => return TemplateSaid::Deleted,
        "UNARCHIVED" => return TemplateSaid::Changed,
        // The account has all its templates. That is no state of this one.
        "LIMIT_EXCEEDED" => return TemplateSaid::Nothing,
        "REINSTATED" => TemplateState::Active,
        event => match TemplateState::read(event) {
            Some(state) => state,
            None => return TemplateSaid::Nothing,
        },
    };
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let pause = match value["other_info"]["title"].as_str() {
        Some("FIRST_PAUSE") => Some(FIRST_PAUSE),
        Some("SECOND_PAUSE") => Some(SECOND_PAUSE),
        _ => None,
    };
    let disabled = moment(&value["disable_info"]["disable_date"]);
    TemplateSaid::Stands(Stands {
        state,
        why: match state {
            TemplateState::Rejected => rejected_because(
                &text(&value["reason"]),
                &text(&value["rejection_info"]["reason"]),
            ),
            TemplateState::Paused => pause.map(|_| PAUSED_BECAUSE.to_string()),
            _ => None,
        },
        since: match state {
            TemplateState::Disabled => disabled.unwrap_or(at),
            _ => at,
        },
        until: match state {
            TemplateState::Paused => pause.map(|time| at + time),
            TemplateState::Archived => Some(at + ARCHIVED_FOR),
            _ => None,
        },
    })
}

/// Meta tells a move a day ahead and again when it is done. Ahead of it the new category is
/// still the one it has.
fn category(value: &Value) -> TemplateSaid {
    let read = |name: &str| value[name].as_str().and_then(Category::read);
    let on = moment(&value["category_update_timestamp"]);
    if let (Some(to), Some(on)) = (read("correct_category"), on) {
        return TemplateSaid::Moves { to, on };
    }
    match (read("previous_category"), read("new_category")) {
        (Some(from), Some(to)) => TemplateSaid::Moved { from, to },
        _ => TemplateSaid::Changed,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(field: &str, more: Value) -> TemplateSaid {
        let mut value = json!({
            "message_template_id": 1689556908129832_u64,
            "message_template_name": "order_confirmation",
            "message_template_language": "en-US",
        });
        let all = value.as_object_mut().expect("an object");
        all.extend(more.as_object().cloned().unwrap_or_default());
        let entry = json!({ "id": "102290129340398", "time": 1751247548 });
        let change = json!({ "field": field, "value": value });
        let news = TemplateNews::read(&entry, &change).expect("news");
        assert_eq!(news.id, "1689556908129832");
        assert_eq!(news.language, "English (US)");
        news.said
    }

    #[test]
    fn a_pause_says_when_it_is_over() {
        let paused = |title: &str| {
            let more = json!({ "event": "PAUSED", "other_info": { "title": title } });
            match read("message_template_status_update", more) {
                TemplateSaid::Stands(stands) => (stands.state, stands.until),
                _ => panic!("no state"),
            }
        };
        let state = TemplateState::Paused;
        assert_eq!(paused("FIRST_PAUSE"), (state, Some(1751247548 + 10_800)));
        assert_eq!(paused("SECOND_PAUSE"), (state, Some(1751247548 + 21_600)));
        assert_eq!(paused("RATE_LIMITING_PAUSE"), (state, None));
    }

    #[test]
    fn a_rejection_says_why() {
        let more = json!({
            "event": "REJECTED",
            "reason": "INVALID_FORMAT",
            "rejection_info": { "reason": "Two variables stand next to each other." },
        });
        let TemplateSaid::Stands(stands) = read("message_template_status_update", more) else {
            panic!("no state");
        };
        let why = "Reason from Meta: invalid format. Two variables stand next to each other.";
        assert_eq!(stands.why.as_deref(), Some(why));
    }

    #[test]
    fn a_move_is_told_ahead_and_when_it_is_done() {
        let field = "template_category_update";
        let ahead = json!({
            "new_category": "UTILITY",
            "correct_category": "MARKETING",
            "category_update_timestamp": 1746169200,
        });
        let (from, to) = (Category::Utility, Category::Marketing);
        let on = 1746169200;
        assert_eq!(read(field, ahead), TemplateSaid::Moves { to, on });
        let done = json!({ "previous_category": "UTILITY", "new_category": "MARKETING" });
        assert_eq!(read(field, done), TemplateSaid::Moved { from, to });
    }
}
