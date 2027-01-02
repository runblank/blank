//! What Today shows. Plain data, filled in by whatever prepares the rows.

use serde::{Deserialize, Serialize};

use crate::{Place, SheetRef};

/// The opening words `crates/blank_db/src/dry_run.rs` puts before a reason that one of
/// the workspace's own rules raised. The rest of the reason is that rule's message.
const RULE_REFUSAL_PREFIX: &str = "A rule of the workspace refused it: ";

/// The opening words before any other reason that a person can read as it is, such as
/// Meta's for a message it doesn't take.
pub const PLAIN_REFUSAL_PREFIX: &str = "It was refused: ";

/// The opening words before a reason that says everything by itself. It is shown without an
/// opening of its own.
pub const WHOLE_REASON_PREFIX: &str = "In whole words: ";

/// Where a Today row stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemState {
    /// Prepared and waiting for a person.
    Waiting,
    /// Something does not add up. A person should look before approving.
    NeedsLook,
    /// Blank chose not to act, and the row says why. There is nothing to approve.
    Held,
    /// A person approved it.
    Approved,
    /// It could not be applied. The row says what happened.
    Failed,
}

/// One step of the guided tour: where it points, its title and its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TourStep {
    /// The part of the window the card explains.
    pub at: Place,
    pub title: String,
    pub words: String,
}

/// One row on Today.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayItem {
    pub id: i64,
    pub state: ItemState,
    /// Who or what the row is about.
    pub name: String,
    /// The sheet that says more about it, when there is one.
    pub about: Option<SheetRef>,
    /// A few words beside the name: what happened and when.
    pub meta: String,
    /// What will be done, or why nothing was, in a sentence or two.
    pub plan: String,
    /// The sentence shown in place of the plan once the row is approved.
    pub done: Option<String>,
    /// A figure written the way it should be read, such as an amount of money.
    pub amount: Option<String>,
    /// How many things one approval covers, when it is more than one.
    pub count: Option<u32>,
    /// When it was approved, in words that follow "Approved", such as "just now".
    pub approved: Option<String>,
    /// Why taking the approval back was refused, when it was.
    pub refused: Option<String>,
    /// What the row is based on.
    pub proof: Option<Proof>,
    /// The email this row came from, for rows made from a person's own mailbox.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<TodayEmail>,
    /// What each changed record says now and would become, for rows made from email.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lines: Vec<TodayLine>,
    /// What only a person can do, when the row asks for that and not for a yes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<PersonsStep>,
    /// Whether nothing takes it back once it is approved.
    #[serde(default)]
    pub for_good: bool,
    /// When it should happen, in seconds since 1970. `None`: as soon as it is approved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
    /// Whether trying again can help, for a row that couldn't be done.
    #[serde(default)]
    pub again: bool,
    /// The tour steps the row brings, in order.
    #[serde(default)]
    pub tour: Vec<TourStep>,
}

/// Something only a person can do, and what its button opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonsStep {
    /// By its name in the functions of WhatsApp, such as `add money`.
    pub step: String,
    /// The number, the payment account or the person it is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

impl TodayItem {
    /// Whether the row still asks a person to decide.
    pub fn asks(&self) -> bool {
        matches!(self.state, ItemState::Waiting | ItemState::NeedsLook)
    }

    /// Builds a Today row from a stored card.
    ///
    /// `card` is JSON text written by the workspace's own functions, so it is read
    /// leniently: a key that is missing or holds the wrong kind of value is left out,
    /// never an error. `state` is where the row stands; a waiting row whose card says
    /// `"look": true` becomes `NeedsLook`. `reason` is why applying it failed, if it did.
    pub fn from_card(
        id: i64,
        state: ItemState,
        card: &str,
        prepared: &Moment,
        decided: Option<&Moment>,
        reason: Option<&str>,
    ) -> TodayItem {
        let card = match serde_json::from_str::<serde_json::Value>(card) {
            Ok(serde_json::Value::Object(card)) => card,
            _ => serde_json::Map::new(),
        };
        let name = text(card.get("name")).unwrap_or_default();
        let about = card
            .get("about")
            .and_then(serde_json::Value::as_object)
            .and_then(SheetRef::from_object);
        let state = if state == ItemState::Waiting
            && matches!(card.get("look"), Some(serde_json::Value::Bool(true)))
        {
            ItemState::NeedsLook
        } else {
            state
        };
        let when = if prepared.today {
            &prepared.clock
        } else {
            &prepared.day
        };
        let meta = if state == ItemState::Held {
            text(card.get("meta")).unwrap_or_default()
        } else {
            match text(card.get("meta")) {
                Some(meta) => format!("{meta}, {when}"),
                None => when.clone(),
            }
        };
        let plan = if state == ItemState::Failed {
            refusal_sentence(reason, false)
        } else {
            text(card.get("plan")).unwrap_or_default()
        };
        let done = text(card.get("done"));
        let amount = text(card.get("amount"));
        let count = card
            .get("count")
            .and_then(serde_json::Value::as_u64)
            .and_then(|count| u32::try_from(count).ok());
        let approved = match (state, decided) {
            (ItemState::Approved, Some(decided)) => Some(if decided.seconds_ago < 60 {
                "just now".to_string()
            } else if decided.today {
                decided.clock.clone()
            } else {
                decided.day.clone()
            }),
            _ => None,
        };
        let refused = if state == ItemState::Approved {
            reason
                .filter(|reason| !reason.trim().is_empty())
                .map(|reason| refusal_sentence(Some(reason), true))
        } else {
            None
        };
        let source = text(card.get("source")).unwrap_or_default();
        let quote = quote_pieces(card.get("quote"));
        let facts = match card.get("facts") {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(|item| {
                    let item = item.as_object()?;
                    let label = text(item.get("label"))?;
                    let value = text(item.get("value"))?;
                    Some(Fact { label, value })
                })
                .collect(),
            _ => Vec::new(),
        };
        let lines = match card.get("lines") {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(|item| {
                    let item = item.as_object()?;
                    let name = text(item.get("name"))?;
                    let detail = text(item.get("detail")).unwrap_or_default();
                    let amount = text(item.get("amount")).unwrap_or_default();
                    Some(ProofLine {
                        name,
                        detail,
                        amount,
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let more = text(card.get("more"));
        let table = card.get("table").and_then(ProofTable::from_card);
        let step = card
            .get("step")
            .and_then(|step| PersonsStep::deserialize(step).ok());
        let tour = tour_steps(card.get("tour"));
        let proof = if !source.is_empty()
            || !quote.is_empty()
            || !facts.is_empty()
            || !lines.is_empty()
            || more.is_some()
            || table.is_some()
        {
            Some(Proof {
                source,
                quote,
                facts,
                lines,
                more,
                table,
            })
        } else {
            None
        };
        TodayItem {
            id,
            state,
            name,
            about,
            meta,
            plan,
            done,
            amount,
            count,
            approved,
            refused,
            proof,
            email: None,
            lines: Vec::new(),
            step,
            for_good: false,
            at: None,
            again: false,
            tour,
        }
    }
}

/// Puts freshly read rows in the order the screen already shows.
///
/// A row that is on screen keeps its place and takes its fresh contents. Rows that are new
/// come first, in the order they were read. Rows that were not read again drop out.
pub fn keep_places(shown: &[TodayItem], fresh: Vec<TodayItem>) -> Vec<TodayItem> {
    let place = |id: i64| shown.iter().position(|item| item.id == id);
    let (mut kept, new): (Vec<TodayItem>, Vec<TodayItem>) =
        fresh.into_iter().partition(|item| place(item.id).is_some());
    kept.sort_by_key(|item| place(item.id));
    new.into_iter().chain(kept).collect()
}

/// A moment, written the way a person reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moment {
    /// The time of day, for example "9:12 am".
    pub clock: String,
    /// The day, for example "Dec 18".
    pub day: String,
    /// Whether it was today.
    pub today: bool,
    /// How many seconds ago it was.
    pub seconds_ago: i64,
}

/// Why a row could not be done, or not be taken back, in the words its page shows.
pub fn why_not(reason: &str, undo: bool) -> String {
    refusal_sentence(Some(reason), undo)
}

/// The plain words Today shows when an approval or an undo could not be done.
///
/// `undo` is true when taking an approval back was refused. A reason marked as a rule's
/// own message or as plain is shown as it is after "Not done." or "Not taken back.", and one
/// marked as whole is shown alone; a technical reason that says the rows have changed since
/// says so, one about a right the person doesn't have says that, and anything else gives the
/// sentence for an unknown failure.
fn refusal_sentence(reason: Option<&str>, undo: bool) -> String {
    if let Some(whole) = reason.and_then(|reason| reason.strip_prefix(WHOLE_REASON_PREFIX)) {
        return whole.to_string();
    }
    let in_words = [RULE_REFUSAL_PREFIX, PLAIN_REFUSAL_PREFIX]
        .into_iter()
        .find_map(|prefix| reason?.strip_prefix(prefix));
    if let Some(message) = in_words {
        let opening = if undo { "Not taken back." } else { "Not done." };
        return format!("{opening} {message}");
    }
    let line = reason
        .into_iter()
        .flat_map(str::lines)
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    if line.contains("has changed since")
        || line.starts_with("no row in ")
        || line.starts_with("there is no table ")
        || line.contains("violates foreign key constraint")
    {
        return if undo {
            "Not taken back. What it changed has been changed again since."
        } else {
            "This is out of date: what it would change has changed since. Ask for it again."
        }
        .to_string();
    }
    if line.starts_with("permission denied for ") {
        return "You are not allowed to change this. Nothing was saved.".to_string();
    }
    if undo {
        "This could not be taken back, and nothing was changed. Ask for it again in other words."
            .to_string()
    } else {
        "This could not be done, and nothing was changed. Ask for it again in other words."
            .to_string()
    }
}

pub(crate) fn text(value: Option<&serde_json::Value>) -> Option<String> {
    match value {
        Some(serde_json::Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(serde_json::Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

/// Reads a quote's pieces from JSON, leaving out whatever is not a piece.
pub(crate) fn quote_pieces(value: Option<&serde_json::Value>) -> Vec<QuotePiece> {
    match value {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                let item = item.as_object()?;
                let text = match item.get("text") {
                    Some(serde_json::Value::String(text)) if !text.is_empty() => text.clone(),
                    _ => return None,
                };
                let marked = matches!(item.get("marked"), Some(serde_json::Value::Bool(true)));
                Some(QuotePiece { text, marked })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Reads tour steps from JSON, leaving out whatever is not a step.
fn tour_steps(value: Option<&serde_json::Value>) -> Vec<TourStep> {
    match value {
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .filter_map(|item| {
                let item = item.as_object()?;
                let title = item.get("title").and_then(serde_json::Value::as_str)?;
                let words = item.get("words").and_then(serde_json::Value::as_str)?;
                if title.trim().is_empty() || words.trim().is_empty() {
                    return None;
                }
                let at = match (item.get("today"), item.get("list"), item.get("page")) {
                    (Some(serde_json::Value::Bool(true)), None, None) => Place::Today,
                    (None, Some(serde_json::Value::String(list)), None)
                        if !list.trim().is_empty() =>
                    {
                        Place::List(list.clone())
                    }
                    (None, None, Some(serde_json::Value::String(page)))
                        if !page.trim().is_empty() =>
                    {
                        Place::Page(page.clone())
                    }
                    _ => return None,
                };
                Some(TourStep {
                    at,
                    title: title.to_string(),
                    words: words.to_string(),
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_becomes_a_today_row() {
        let card = r#"{
            "name": "Crestline Roof",
            "about": {"sheet": "customer", "key": 12},
            "meta": "Quote signed",
            "plan": "Start the job on Jan 1.",
            "done": "Job starts Jan 1.",
            "amount": "$6,500",
            "count": 14,
            "look": true,
            "source": "Email from Tom",
            "quote": [
                {"text": "Looks good", "marked": true},
                {"text": " signed.", "marked": false},
                {"text": ""},
                "bad item"
            ],
            "facts": [
                {"label": "Starts", "value": "Jan 1"},
                {"label": "Invoice", "value": 1052},
                {"label": "Missing"}
            ],
            "lines": [
                {"name": "Alder", "detail": "Gutter repair", "amount": "$1,450"},
                {"detail": "no name"}
            ],
            "more": "8 more",
            "table": {
                "columns": ["Service", "Now"],
                "rows": [["Gutter cleaning", 180, "left over"], ["Roof inspection"], "bad row"],
                "more": "33 more services"
            }
        }"#;
        let prepared = Moment {
            clock: "9:12 am".to_string(),
            day: "Dec 18".to_string(),
            today: true,
            seconds_ago: 120,
        };
        let row = TodayItem::from_card(1, ItemState::Waiting, card, &prepared, None, None);
        assert_eq!(row.state, ItemState::NeedsLook);
        assert_eq!(row.meta, "Quote signed, 9:12 am");
        assert_eq!(
            row,
            TodayItem {
                id: 1,
                state: ItemState::NeedsLook,
                name: "Crestline Roof".to_string(),
                about: Some(SheetRef {
                    kind: "customer".to_string(),
                    key: "12".to_string(),
                }),
                meta: "Quote signed, 9:12 am".to_string(),
                plan: "Start the job on Jan 1.".to_string(),
                done: Some("Job starts Jan 1.".to_string()),
                amount: Some("$6,500".to_string()),
                count: Some(14),
                approved: None,
                refused: None,
                proof: Some(Proof {
                    source: "Email from Tom".to_string(),
                    quote: vec![
                        QuotePiece {
                            text: "Looks good".to_string(),
                            marked: true,
                        },
                        QuotePiece {
                            text: " signed.".to_string(),
                            marked: false,
                        },
                    ],
                    facts: vec![
                        Fact {
                            label: "Starts".to_string(),
                            value: "Jan 1".to_string(),
                        },
                        Fact {
                            label: "Invoice".to_string(),
                            value: "1052".to_string(),
                        },
                    ],
                    lines: vec![ProofLine {
                        name: "Alder".to_string(),
                        detail: "Gutter repair".to_string(),
                        amount: "$1,450".to_string(),
                    }],
                    more: Some("8 more".to_string()),
                    table: Some(ProofTable {
                        columns: vec!["Service".to_string(), "Now".to_string()],
                        rows: vec![
                            vec!["Gutter cleaning".to_string(), "180".to_string()],
                            vec!["Roof inspection".to_string(), String::new()],
                        ],
                        more: Some("33 more services".to_string()),
                    }),
                }),
                email: None,
                lines: Vec::new(),
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
            }
        );

        let held = TodayItem::from_card(1, ItemState::Held, card, &prepared, None, None);
        assert_eq!(held.state, ItemState::Held);
        assert_eq!(held.meta, "Quote signed");

        let earlier = Moment {
            clock: "9:12 am".to_string(),
            day: "Dec 17".to_string(),
            today: false,
            seconds_ago: 86_400,
        };
        let earlier_row = TodayItem::from_card(
            2,
            ItemState::Waiting,
            r#"{"name":"A"}"#,
            &earlier,
            None,
            None,
        );
        assert_eq!(
            earlier_row,
            TodayItem {
                id: 2,
                state: ItemState::Waiting,
                name: "A".to_string(),
                about: None,
                meta: "Dec 17".to_string(),
                plan: String::new(),
                done: None,
                amount: None,
                count: None,
                approved: None,
                refused: None,
                proof: None,
                email: None,
                lines: Vec::new(),
                step: None,
                for_good: false,
                at: None,
                again: false,
                tour: Vec::new(),
            }
        );

        let just_now = Moment {
            clock: "9:11 am".to_string(),
            day: "Dec 18".to_string(),
            today: true,
            seconds_ago: 30,
        };
        let approved_row = TodayItem::from_card(
            3,
            ItemState::Approved,
            "{}",
            &prepared,
            Some(&just_now),
            None,
        );
        assert_eq!(approved_row.approved.as_deref(), Some("just now"));
        let today_decided = Moment {
            clock: "8:05 am".to_string(),
            day: "Dec 18".to_string(),
            today: true,
            seconds_ago: 4000,
        };
        let approved_row = TodayItem::from_card(
            3,
            ItemState::Approved,
            "{}",
            &prepared,
            Some(&today_decided),
            None,
        );
        assert_eq!(approved_row.approved.as_deref(), Some("8:05 am"));
        let earlier_decided = Moment {
            clock: "8:05 am".to_string(),
            day: "Dec 17".to_string(),
            today: false,
            seconds_ago: 4000,
        };
        let approved_row = TodayItem::from_card(
            3,
            ItemState::Approved,
            "{}",
            &prepared,
            Some(&earlier_decided),
            None,
        );
        assert_eq!(approved_row.approved.as_deref(), Some("Dec 17"));

        let refused_row = TodayItem::from_card(
            6,
            ItemState::Approved,
            "{}",
            &prepared,
            Some(&just_now),
            Some("\n  rows changed since \nsecond line"),
        );
        assert_eq!(
            refused_row.refused,
            Some(
                "This could not be taken back, and nothing was changed. Ask for it again in other words."
                    .to_string()
            )
        );
        let waiting_with_reason = TodayItem::from_card(
            6,
            ItemState::Waiting,
            "{}",
            &prepared,
            None,
            Some("\n  rows changed since \nsecond line"),
        );
        assert_eq!(waiting_with_reason.refused, None);

        let failed_row = TodayItem::from_card(
            4,
            ItemState::Failed,
            r#"{"name":"A"}"#,
            &prepared,
            None,
            Some("\n  the row has changed since \nDetail: more"),
        );
        assert_eq!(
            failed_row.plan,
            "This is out of date: what it would change has changed since. Ask for it again."
        );
        assert_eq!(
            why_not("permission denied for table jobs", false),
            "You are not allowed to change this. Nothing was saved."
        );
        let failed_without_reason = TodayItem::from_card(
            4,
            ItemState::Failed,
            r#"{"name":"A"}"#,
            &prepared,
            None,
            None,
        );
        assert_eq!(
            failed_without_reason.plan,
            "This could not be done, and nothing was changed. Ask for it again in other words."
        );

        let not_json =
            TodayItem::from_card(5, ItemState::Waiting, "not json", &prepared, None, None);
        assert_eq!(not_json.name, "");
        assert_eq!(not_json.proof, None);
        let not_object =
            TodayItem::from_card(5, ItemState::Waiting, "[1, 2]", &prepared, None, None);
        assert_eq!(not_object.name, "");
        assert_eq!(not_object.proof, None);
    }

    #[test]
    fn a_refusal_becomes_plain_words_for_a_person() {
        let prepared = Moment {
            clock: "9:12 am".to_string(),
            day: "Dec 18".to_string(),
            today: true,
            seconds_ago: 120,
        };
        let failed = |reason: &str| {
            TodayItem::from_card(1, ItemState::Failed, "{}", &prepared, None, Some(reason)).plan
        };
        let refused = |reason: &str| {
            TodayItem::from_card(
                1,
                ItemState::Approved,
                "{}",
                &prepared,
                Some(&prepared),
                Some(reason),
            )
            .refused
            .unwrap_or_default()
        };

        let out_of_date = r#"the row {"id": 1} of "invoices" has changed since"#;
        let rule = format!("{RULE_REFUSAL_PREFIX}Stock of soy wax would go below zero.");
        let other =
            r#"null value in column "name" of relation "customers" violates not-null constraint"#;
        let meta = format!("{PLAIN_REFUSAL_PREFIX}Meta paused this template.");
        assert_eq!(failed(&meta), "Not done. Meta paused this template.");
        let whole = format!("{WHOLE_REASON_PREFIX}You stopped it.");
        assert_eq!(failed(&whole), "You stopped it.");

        let shown = vec![
            failed(out_of_date),
            failed(&rule),
            failed(other),
            refused(out_of_date),
            refused(&rule),
            refused(other),
        ];
        assert_eq!(
            shown[0],
            "This is out of date: what it would change has changed since. Ask for it again."
        );
        assert_eq!(shown[1], "Not done. Stock of soy wax would go below zero.");
        assert_eq!(
            shown[2],
            "This could not be done, and nothing was changed. Ask for it again in other words."
        );
        assert_eq!(
            shown[3],
            "Not taken back. What it changed has been changed again since."
        );
        assert_eq!(
            shown[4],
            "Not taken back. Stock of soy wax would go below zero."
        );
        assert_eq!(
            shown[5],
            "This could not be taken back, and nothing was changed. Ask for it again in other words."
        );
        for sentence in shown {
            assert!(!sentence.contains('{'));
            assert!(!sentence.contains('}'));
            assert!(!sentence.contains('"'));
            assert!(!sentence.to_lowercase().contains("row"));
        }
    }

    #[test]
    fn a_row_written_without_a_tour_reads_with_an_empty_tour() {
        let json = r#"{
            "id": 7,
            "state": "waiting",
            "name": "Crestline Roof",
            "meta": "Quote signed",
            "plan": "Start the job on Jan 1."
        }"#;
        let row: TodayItem = serde_json::from_str(json).unwrap();
        assert_eq!(row.id, 7);
        assert!(row.tour.is_empty());
    }

    #[test]
    fn a_card_tour_keeps_its_good_steps_in_order() {
        let prepared = Moment {
            clock: "9:12 am".to_string(),
            day: "Dec 18".to_string(),
            today: true,
            seconds_ago: 120,
        };
        let card = r#"{
            "name": "Crestline Roof",
            "plan": "Set up the workspace.",
            "tour": [
                {"today": true, "title": "Today", "words": "Approve what waits."},
                {"list": "job_list", "title": "Jobs", "words": "Add each job here."},
                {"page": "overview", "title": "Overview", "words": "See what is open."},
                {"today": false, "title": "Not today", "words": "Broken."},
                {"today": true, "list": "job_list", "title": "Both", "words": "Broken."},
                {"list": "job_list", "page": "overview", "title": "Both", "words": "Broken."}
            ]
        }"#;
        let row = TodayItem::from_card(1, ItemState::Waiting, card, &prepared, None, None);
        assert_eq!(
            row.tour,
            vec![
                TourStep {
                    at: Place::Today,
                    title: "Today".to_string(),
                    words: "Approve what waits.".to_string(),
                },
                TourStep {
                    at: Place::List("job_list".to_string()),
                    title: "Jobs".to_string(),
                    words: "Add each job here.".to_string(),
                },
                TourStep {
                    at: Place::Page("overview".to_string()),
                    title: "Overview".to_string(),
                    words: "See what is open.".to_string(),
                },
            ]
        );
        let no_tour = TodayItem::from_card(
            2,
            ItemState::Waiting,
            r#"{"name": "A", "plan": "B"}"#,
            &prepared,
            None,
            None,
        );
        assert!(no_tour.tour.is_empty());
    }

    #[test]
    fn rows_keep_their_place_when_read_again() {
        let row = |id: i64, name: &str| TodayItem {
            id,
            state: ItemState::Waiting,
            name: name.to_string(),
            about: None,
            meta: String::new(),
            plan: String::new(),
            done: None,
            amount: None,
            count: None,
            approved: None,
            refused: None,
            proof: None,
            email: None,
            lines: Vec::new(),
            step: None,
            for_good: false,
            at: None,
            again: false,
            tour: Vec::new(),
        };
        let shown = vec![
            row(5, "five"),
            row(3, "three"),
            row(2, "two"),
            row(1, "one"),
        ];
        let fresh = vec![
            row(4, "four"),
            row(2, "two"),
            row(1, "one"),
            TodayItem {
                state: ItemState::Approved,
                ..row(3, "three")
            },
        ];
        let result = keep_places(&shown, fresh);
        let ids: Vec<i64> = result.iter().map(|item| item.id).collect();
        assert_eq!(ids, vec![4, 3, 2, 1]);
        assert_eq!(
            result
                .iter()
                .find(|item| item.id == 3)
                .map(|item| item.state),
            Some(ItemState::Approved)
        );
    }
}

/// The email thread a row made from email belongs to for the person reading it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayEmail {
    /// The id of the person's own thread.
    pub thread: i64,
    /// Who the newest email in the thread is from.
    pub from: String,
    /// The time of that email, in seconds since 1970 (UTC).
    pub time: i64,
}

/// One record change read with the rights of the person looking at it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodayLine {
    /// The record's name.
    pub record: String,
    /// The field's label.
    pub field: String,
    /// What the field says at this moment.
    pub now: String,
    /// What the field would become.
    pub then: String,
}

/// What a row is based on, shown when the row is opened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proof {
    /// Where it came from and when.
    pub source: String,
    /// The source's own words, in order. Marked pieces are the words a fact was read from.
    pub quote: Vec<QuotePiece>,
    pub facts: Vec<Fact>,
    /// What a batch covers, one line each.
    pub lines: Vec<ProofLine>,
    /// A closing line under the lines, such as how many more there are.
    pub more: Option<String>,
    /// What changes, as a table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<ProofTable>,
}

/// What a row changes, as a table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofTable {
    pub columns: Vec<String>,
    /// The rows, each with one text for every column.
    pub rows: Vec<Vec<String>>,
    /// A closing line under the rows, such as how many more there are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<String>,
}

impl ProofTable {
    /// Reads a table from a card. A cell that is missing is left empty and one too many is
    /// left out, so every row is as wide as the table. `None` without columns or rows.
    fn from_card(table: &serde_json::Value) -> Option<ProofTable> {
        let words = |cells: &[serde_json::Value]| -> Vec<String> {
            cells
                .iter()
                .map(|cell| text(Some(cell)).unwrap_or_default())
                .collect()
        };
        let columns = words(table.get("columns")?.as_array()?);
        let rows: Vec<Vec<String>> = table
            .get("rows")?
            .as_array()?
            .iter()
            .filter_map(|row| {
                let mut cells = words(row.as_array()?);
                cells.resize(columns.len(), String::new());
                Some(cells)
            })
            .collect();
        if columns.is_empty() || rows.is_empty() {
            return None;
        }
        Some(ProofTable {
            columns,
            rows,
            more: text(table.get("more")),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotePiece {
    pub text: String,
    pub marked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofLine {
    pub name: String,
    pub detail: String,
    pub amount: String,
}
