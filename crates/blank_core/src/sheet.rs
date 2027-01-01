//! One thing's sheet: what a workspace says about a customer, a job, an invoice.
//! Plain data, filled in by whatever reads the workspace.

use serde::{Deserialize, Serialize};

use crate::today::{quote_pieces, text};
use crate::{ActionButton, Block};
use crate::{EditDecl, FieldSpec, QuotePiece, RowRef};

/// Names one sheet: a kind of thing and which one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetRef {
    /// The kind of thing, as the workspace names it.
    pub kind: String,
    /// Which one.
    pub key: String,
}

impl SheetRef {
    /// Reads `"sheet"` and `"key"` from a JSON object. `None` unless both are there.
    pub(crate) fn from_object(
        object: &serde_json::Map<String, serde_json::Value>,
    ) -> Option<SheetRef> {
        let kind = match object.get("sheet") {
            Some(serde_json::Value::String(kind)) if !kind.is_empty() => kind.clone(),
            _ => return None,
        };
        let key = text(object.get("key"))?;
        Some(SheetRef { kind, key })
    }
}

/// Everything about one thing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sheet {
    pub title: String,
    /// A few words under the title.
    pub sub: String,
    /// The table row the sheet is about, when it says so.
    #[serde(default)]
    pub row: Option<RowRef>,
    pub fields: Vec<SheetField>,
    /// What it is linked to, each under its own heading.
    pub groups: Vec<SheetGroup>,
    /// Figures, a chart or a short list about this one thing.
    #[serde(default)]
    pub blocks: Vec<Block>,
    /// Buttons for the steps a person takes with this thing.
    #[serde(default)]
    pub actions: Vec<ActionButton>,
    /// The addresses whose emails this record shows.
    #[serde(default)]
    pub emails: Vec<String>,
    /// The phone numbers whose WhatsApp chats this record shows.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub whatsapp: Vec<String>,
    /// How the record's parts are arranged, when the workspace says.
    #[serde(default)]
    pub layout: Option<SheetLayout>,
    /// The words captured about it, newest first. Whatever reads the workspace adds them.
    pub memory: Vec<Memory>,
}

/// A size on a record's layout: pixels wide, or a share of what a row leaves over.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SheetSpan(f32);

impl SheetSpan {
    /// The number as written.
    pub fn value(self) -> f32 {
        self.0
    }
}

impl PartialEq for SheetSpan {
    fn eq(&self, other: &Self) -> bool {
        self.0.to_bits() == other.0.to_bits()
    }
}

impl Eq for SheetSpan {}

/// How one part of a record is arranged in its rows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetLayout {
    /// Rows of parts, drawn top to bottom; each row's parts sit side by side.
    pub rows: Vec<Vec<SheetPart>>,
}

/// What a part of a record's layout holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SheetPartKind {
    /// One block of fields.
    Fields,
    /// One group of linked rows, named by its heading.
    Group,
    /// The record's action buttons.
    Actions,
    /// The person's emails with the record's addresses.
    Emails,
    /// The WhatsApp chats with the record's phone numbers.
    #[serde(rename = "whatsapp")]
    WhatsApp,
    /// What happened to the thing.
    History,
    /// The words captured about it.
    Memory,
}

/// One part in a row of a record's layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetPart {
    /// Which part of the record it is.
    #[serde(rename = "part")]
    pub kind: SheetPartKind,
    /// A block of fields' heading, or a group's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Fixed width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<SheetSpan>,
    /// Share of what fixed widths leave over. One when neither is said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<SheetSpan>,
    /// How high each chat is in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<SheetSpan>,
    /// Rows of fields inside a block of fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<Vec<SheetFieldPlace>>,
}

/// One field placed in a block of fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetFieldPlace {
    /// The field's label, as the record's `fields` names it.
    pub label: String,
    /// Fixed width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<SheetSpan>,
    /// Share of what the other fields of its row leave over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<SheetSpan>,
}

fn span(value: Option<&serde_json::Value>) -> Option<SheetSpan> {
    let number = value?.as_f64()?;
    (number.is_finite() && number > 0.0).then_some(SheetSpan(number as f32))
}

/// The phone numbers in a list, each once as it is written. What holds no digit is none.
fn phones(value: Option<&serde_json::Value>) -> Vec<String> {
    let mut phones: Vec<String> = Vec::new();
    let written = value
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten();
    for phone in written.filter_map(|phone| phone.as_str()).map(str::trim) {
        if crate::block::has_digits(phone) && !phones.iter().any(|known| known == phone) {
            phones.push(phone.to_string());
        }
    }
    phones
}

impl SheetLayout {
    fn from_value(value: &serde_json::Value) -> Option<SheetLayout> {
        let rows_json = value.as_array()?;
        let mut rows = Vec::new();
        for row in rows_json {
            let Some(items) = row.as_array() else {
                continue;
            };
            let parts: Vec<SheetPart> = items.iter().filter_map(SheetPart::from_value).collect();
            if !parts.is_empty() {
                rows.push(parts);
            }
        }
        (!rows.is_empty()).then_some(SheetLayout { rows })
    }
}

impl SheetPart {
    /// Which part of the record this is, as its JSON names it.
    pub fn kind_name(&self) -> &'static str {
        match self.kind {
            SheetPartKind::Fields => "fields",
            SheetPartKind::Group => "group",
            SheetPartKind::Actions => "actions",
            SheetPartKind::Emails => "emails",
            SheetPartKind::WhatsApp => "whatsapp",
            SheetPartKind::History => "history",
            SheetPartKind::Memory => "memory",
        }
    }

    /// Whether this part is a block of fields.
    pub fn is_fields(&self) -> bool {
        self.kind == SheetPartKind::Fields
    }

    fn from_value(value: &serde_json::Value) -> Option<SheetPart> {
        let object = value.as_object()?;
        let kind = match object.get("part")?.as_str()? {
            "fields" => SheetPartKind::Fields,
            "group" => SheetPartKind::Group,
            "actions" => SheetPartKind::Actions,
            "emails" => SheetPartKind::Emails,
            "whatsapp" => SheetPartKind::WhatsApp,
            "history" => SheetPartKind::History,
            "memory" => SheetPartKind::Memory,
            _ => return None,
        };
        let name = text(object.get("name"));
        if kind == SheetPartKind::Group && name.is_none() {
            return None;
        }
        let mut rows = Vec::new();
        if kind == SheetPartKind::Fields
            && let Some(raw_rows) = object.get("rows").and_then(|value| value.as_array())
        {
            for raw_row in raw_rows {
                let Some(raw_fields) = raw_row.as_array() else {
                    continue;
                };
                let places: Vec<SheetFieldPlace> = raw_fields
                    .iter()
                    .filter_map(|raw| match raw {
                        serde_json::Value::String(label) if !label.is_empty() => {
                            Some(SheetFieldPlace {
                                label: label.clone(),
                                width: None,
                                grow: None,
                            })
                        }
                        serde_json::Value::Object(field) => Some(SheetFieldPlace {
                            label: text(field.get("label"))?,
                            width: span(field.get("width")),
                            grow: span(field.get("grow")),
                        }),
                        _ => None,
                    })
                    .collect();
                if !places.is_empty() {
                    rows.push(places);
                }
            }
        }
        Some(SheetPart {
            kind,
            name,
            width: span(object.get("width")),
            grow: span(object.get("grow")),
            height: span(object.get("height")),
            rows,
        })
    }
}

/// Words captured about a thing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    /// The day they were captured, for example "Dec 12".
    pub day: String,
    /// Where they came from, for example "Call note".
    pub source: String,
    pub quote: Vec<QuotePiece>,
}

impl Memory {
    /// Builds one from what was stored. `quote` is JSON text, read as leniently as a card's.
    pub fn from_stored(day: String, source: String, quote: &str) -> Memory {
        let quote = serde_json::from_str::<serde_json::Value>(quote).ok();
        Memory {
            day,
            source,
            quote: quote_pieces(quote.as_ref()),
        }
    }
}

/// Whether a flag is false, so that it is left off the wire.
fn is_false(value: &bool) -> bool {
    !*value
}

/// One labelled value on a sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetField {
    pub label: String,
    pub value: String,
    /// The sheet the value opens, if it opens one.
    pub opens: Option<SheetRef>,
    /// How a person may edit the field by hand, when the sheet declares it.
    #[serde(default)]
    pub edit: Option<FieldSpec>,
    /// Whether the machine found no file at the stored value.
    #[serde(default, skip_serializing_if = "is_false")]
    pub missing: bool,
}

/// What a group of a sheet says about adding a row to it by hand.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroupAdd {
    /// The id of the list whose table a new row goes into.
    pub list: String,
    /// Columns of that table and the value every row added here gets by itself.
    pub set: serde_json::Value,
}

impl GroupAdd {
    /// Reads a group's `"add"` declaration leniently. `None` when it has no list, or a
    /// `"set"` that is not an object.
    fn from_object(object: &serde_json::Map<String, serde_json::Value>) -> Option<GroupAdd> {
        let add = object.get("add")?.as_object()?;
        let list = match add.get("list") {
            Some(serde_json::Value::String(list)) if !list.is_empty() => list.clone(),
            _ => return None,
        };
        let set = match add.get("set") {
            None => serde_json::Map::new(),
            Some(serde_json::Value::Object(set)) => set.clone(),
            Some(_) => return None,
        };
        Some(GroupAdd {
            list,
            set: serde_json::Value::Object(set),
        })
    }
}

/// Linked things under one heading.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetGroup {
    pub name: String,
    pub rows: Vec<SheetRow>,
    /// How a person may add a row to this group by hand, when the group declares it.
    #[serde(default)]
    pub add: Option<GroupAdd>,
}

/// One linked thing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SheetRow {
    pub name: String,
    pub detail: String,
    pub amount: String,
    /// The sheet the row opens, if it opens one.
    pub opens: Option<SheetRef>,
}

impl Sheet {
    /// Builds a sheet from what the workspace's own function returned.
    ///
    /// `built` is JSON text written by the workspace, so it is read leniently: a part that
    /// is missing or holds the wrong kind of value is left out, never an error. `None`
    /// when it is not an object with a title, which is how a workspace says there is no
    /// such thing.
    pub fn from_json(built: &str) -> Option<Sheet> {
        let built = match serde_json::from_str::<serde_json::Value>(built) {
            Ok(serde_json::Value::Object(built)) => built,
            _ => return None,
        };
        let title = text(built.get("title"))?;
        let sub = text(built.get("sub")).unwrap_or_default();
        let row = built.get("row").and_then(|value| {
            let object = value.as_object()?;
            let table = match object.get("table") {
                Some(serde_json::Value::String(table)) if !table.is_empty() => table.clone(),
                _ => return None,
            };
            let key = match object.get("key") {
                Some(serde_json::Value::Object(key)) => serde_json::Value::Object(key.clone()),
                _ => return None,
            };
            Some(RowRef { table, key })
        });
        let fields = match built.get("fields") {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(|item| {
                    let item = item.as_object()?;
                    let label = text(item.get("label"))?;
                    let declared = EditDecl::read(item.get("edit"));
                    let value = match text(item.get("value")) {
                        Some(value) => value,
                        None if declared.is_some() => String::new(),
                        None => return None,
                    };
                    let edit = declared.map(|declared| declared.draft_spec());
                    Some(SheetField {
                        label,
                        value,
                        opens: SheetRef::from_object(item),
                        edit,
                        missing: false,
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let groups = match built.get("groups") {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(|item| {
                    let item = item.as_object()?;
                    let name = text(item.get("name"))?;
                    let rows = match item.get("rows") {
                        Some(serde_json::Value::Array(rows)) => rows
                            .iter()
                            .filter_map(|row| {
                                let row = row.as_object()?;
                                Some(SheetRow {
                                    name: text(row.get("name"))?,
                                    detail: text(row.get("detail")).unwrap_or_default(),
                                    amount: text(row.get("amount")).unwrap_or_default(),
                                    opens: SheetRef::from_object(row),
                                })
                            })
                            .collect(),
                        _ => Vec::new(),
                    };
                    Some(SheetGroup {
                        name,
                        rows,
                        add: GroupAdd::from_object(item),
                    })
                })
                .collect(),
            _ => Vec::new(),
        };
        let blocks = match built.get("blocks") {
            Some(serde_json::Value::Array(items)) => {
                let mut blocks = Vec::new();
                for item in items {
                    let Some(block) = Block::from_value(item) else {
                        continue;
                    };
                    if !matches!(
                        block,
                        Block::Number { .. }
                            | Block::Progress { .. }
                            | Block::Chart { .. }
                            | Block::Rows { .. }
                    ) {
                        continue;
                    }
                    blocks.push(block);
                    if blocks.len() == 12 {
                        break;
                    }
                }
                blocks
            }
            _ => Vec::new(),
        };
        let actions = match built.get("actions") {
            Some(serde_json::Value::Array(items)) => items
                .iter()
                .filter_map(ActionButton::from_value)
                .take(6)
                .collect(),
            _ => Vec::new(),
        };
        let emails = match built.get("emails") {
            Some(serde_json::Value::Array(items)) => {
                let mut emails: Vec<String> = Vec::new();
                for item in items {
                    let serde_json::Value::String(email) = item else {
                        continue;
                    };
                    let email = email.trim().to_string();
                    if email.is_empty()
                        || emails
                            .iter()
                            .any(|known| known.eq_ignore_ascii_case(&email))
                    {
                        continue;
                    }
                    emails.push(email);
                }
                emails
            }
            _ => Vec::new(),
        };
        let whatsapp = phones(built.get("whatsapp"));
        let layout = built.get("layout").and_then(SheetLayout::from_value);
        Some(Sheet {
            title,
            sub,
            row,
            fields,
            groups,
            blocks,
            actions,
            emails,
            whatsapp,
            layout,
            memory: Vec::new(),
        })
    }

    /// Drops every link to a kind of sheet that is not in `kinds`, so that whatever still
    /// has a link can be opened.
    pub fn keep_links_to(&mut self, kinds: &[String]) {
        let known = |opens: &Option<SheetRef>| {
            opens
                .as_ref()
                .is_some_and(|opens| kinds.contains(&opens.kind))
        };
        for field in &mut self.fields {
            if !known(&field.opens) {
                field.opens = None;
            }
        }
        for row in self
            .groups
            .iter_mut()
            .flat_map(|group| group.rows.iter_mut())
        {
            if !known(&row.opens) {
                row.opens = None;
            }
        }
        for block in &mut self.blocks {
            block.keep_sheet_links_to(kinds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_read_leniently() {
        let built = r#"{
            "title": "Northstar Co.",
            "sub": "Customer, 2 jobs",
            "fields": [
                {"label": "Open balance", "value": "$8,400"},
                {"label": "Job", "value": "December retainer", "sheet": "job", "key": 5},
                {"label": "No value"},
                "bad item"
            ],
            "groups": [
                {"name": "Invoices", "rows": [
                    {"name": 1041, "detail": "14 days overdue", "amount": "$8,400", "sheet": "invoice", "key": "5"},
                    {"name": "No link", "sheet": "invoice"},
                    {"detail": "no name"}
                ]},
                {"name": "Empty"},
                {"rows": []}
            ]
        }"#;
        let sheet = Sheet::from_json(built);
        assert_eq!(
            sheet,
            Some(Sheet {
                title: "Northstar Co.".to_string(),
                sub: "Customer, 2 jobs".to_string(),
                row: None,
                fields: vec![
                    SheetField {
                        label: "Open balance".to_string(),
                        value: "$8,400".to_string(),
                        opens: None,
                        edit: None,
                        missing: false,
                    },
                    SheetField {
                        label: "Job".to_string(),
                        value: "December retainer".to_string(),
                        opens: Some(SheetRef {
                            kind: "job".to_string(),
                            key: "5".to_string(),
                        }),
                        edit: None,
                        missing: false,
                    },
                ],
                groups: vec![
                    SheetGroup {
                        name: "Invoices".to_string(),
                        add: None,
                        rows: vec![
                            SheetRow {
                                name: "1041".to_string(),
                                detail: "14 days overdue".to_string(),
                                amount: "$8,400".to_string(),
                                opens: Some(SheetRef {
                                    kind: "invoice".to_string(),
                                    key: "5".to_string(),
                                }),
                            },
                            SheetRow {
                                name: "No link".to_string(),
                                detail: String::new(),
                                amount: String::new(),
                                opens: None,
                            },
                        ],
                    },
                    SheetGroup {
                        name: "Empty".to_string(),
                        add: None,
                        rows: Vec::new(),
                    },
                ],
                blocks: Vec::new(),
                actions: Vec::new(),
                emails: Vec::new(),
                whatsapp: Vec::new(),
                layout: None,
                memory: Vec::new(),
            })
        );
        assert_eq!(Sheet::from_json("null"), None);
        assert_eq!(Sheet::from_json(r#""hello""#), None);
        assert_eq!(Sheet::from_json(r#"{"sub": "no title"}"#), None);
    }

    #[test]
    fn a_sheet_keeps_an_editable_field_with_no_value_and_reads_its_row() {
        let built = r#"{
            "title": "One task",
            "row": {"table": "tasks", "key": {"id": 12}},
            "fields": [
                {"label": "Due", "value": "", "edit": "due_on"},
                {"label": "Notes", "edit": "notes"},
                {"label": "Empty", "value": ""}
            ]
        }"#;
        let sheet = Sheet::from_json(built).unwrap();
        assert_eq!(
            sheet.row,
            Some(RowRef {
                table: "tasks".to_string(),
                key: serde_json::json!({"id": 12}),
            })
        );
        assert_eq!(
            sheet.fields,
            vec![
                SheetField {
                    label: "Due".to_string(),
                    value: String::new(),
                    opens: None,
                    edit: Some(FieldSpec {
                        column: "due_on".to_string(),
                        kind: crate::FieldKind::Text,
                        required: false,
                        choices: Vec::new(),
                    }),
                    missing: false,
                },
                SheetField {
                    label: "Notes".to_string(),
                    value: String::new(),
                    opens: None,
                    edit: Some(FieldSpec {
                        column: "notes".to_string(),
                        kind: crate::FieldKind::Text,
                        required: false,
                        choices: Vec::new(),
                    }),
                    missing: false,
                },
            ]
        );
    }

    #[test]
    fn a_sheet_reads_whatsapp_chats_and_actions_leniently() {
        let built = r#"{
            "title": "One customer",
            "whatsapp": [" +91 90000 12345 ", "", 7, null, "none", "+91 90000 12345", "90000 54321"],
            "layout": [[{"part": "fields"}, {"part": "whatsapp", "height": 360}]],
            "actions": [
                {"label": "Chat", "whatsapp": {"to": " +91 90000 12345 "}},
                {"label": "Remind", "whatsapp": {"to": "90000 12345", "template": "visit", "language": "en",
                    "values": {"1": " Ann ", "2": 12, "3": {"text": "10 am"}, "4": null, "5": {"column": "Day"}}}},
                {"label": "No language", "whatsapp": {"to": "90000 12345", "template": "visit"}},
                {"label": "No number", "whatsapp": {"to": "", "template": "visit", "language": "en"}},
                {"label": "No words", "whatsapp": {"to": "ask at the desk"}}
            ]
        }"#;
        let sheet = Sheet::from_json(built).unwrap();
        assert_eq!(sheet.whatsapp, ["+91 90000 12345", "90000 54321"]);
        let chats = &sheet.layout.unwrap().rows[0][1];
        assert_eq!(chats.kind, SheetPartKind::WhatsApp);
        assert_eq!(chats.height, Some(SheetSpan(360.0)));
        let remind = sheet.actions[1].whatsapp.as_ref().unwrap();
        let values = remind.template.as_ref().unwrap().values.iter();
        let values: Vec<(&str, &str)> = values.map(|(at, value)| (&**at, &**value)).collect();
        assert_eq!(values, [("1", "Ann"), ("2", "12"), ("3", "10 am")]);
        let actions = sheet.actions.into_iter();
        let read: Vec<(String, String, Option<String>)> = actions
            .filter_map(|action| {
                let whom = action.whatsapp?;
                Some((action.label, whom.to, whom.template.map(|one| one.name)))
            })
            .collect();
        let chat = |label: &str, to: &str| (label.to_string(), to.to_string(), None);
        assert_eq!(
            read,
            vec![
                chat("Chat", "+91 90000 12345"),
                (
                    "Remind".to_string(),
                    "90000 12345".to_string(),
                    Some("visit".to_string())
                ),
                chat("No language", "90000 12345"),
            ]
        );
    }

    #[test]
    fn a_sheet_reads_emails_and_email_actions_leniently() {
        let built = r#"{
            "title": "One customer",
            "emails": [" Sam@Example.com ", "", 7, "sam@example.com", "other@example.com", null],
            "actions": [
                {"label": "Send email", "email": {"to": [" sam@example.com ", "", 4], "subject": "Hi", "text": "There"}, "ask": [{"name": "x", "label": "X"}]},
                {"label": "Broken", "email": {"to": "not a list", "subject": 3, "text": true}},
                {"label": "Mark paid", "act": "mark_paid"},
                {"label": "Neither"},
                {"label": "No object", "email": "x"}
            ],
            "layout": [[{"part": "fields"}], [{"part": "emails"}]]
        }"#;
        let sheet = Sheet::from_json(built).unwrap();
        assert_eq!(
            sheet.emails,
            vec![
                "Sam@Example.com".to_string(),
                "other@example.com".to_string()
            ]
        );
        assert_eq!(sheet.layout.unwrap().rows[1][0].kind, SheetPartKind::Emails);
        assert_eq!(
            sheet.actions,
            vec![
                ActionButton {
                    label: "Send email".to_string(),
                    act: String::new(),
                    email: Some(crate::ActionEmail {
                        to: vec!["sam@example.com".to_string()],
                        subject: "Hi".to_string(),
                        text: "There".to_string(),
                    }),
                    whatsapp: None,
                    ask: Vec::new(),
                },
                ActionButton {
                    label: "Broken".to_string(),
                    act: String::new(),
                    email: Some(crate::ActionEmail::default()),
                    whatsapp: None,
                    ask: Vec::new(),
                },
                ActionButton {
                    label: "Mark paid".to_string(),
                    act: "mark_paid".to_string(),
                    email: None,
                    whatsapp: None,
                    ask: Vec::new(),
                },
            ]
        );
    }

    #[test]
    fn a_group_reads_what_it_lets_a_person_add_leniently() {
        let built = r#"{
            "title": "One project",
            "groups": [
                {"name": "Tasks",
                 "add": {"list": "task_list", "set": {"project_id": 3}},
                 "rows": []},
                {"name": "No Set", "add": {"list": "task_list"}},
                {"name": "Wrong Set", "add": {"list": "task_list", "set": ["project_id"]}},
                {"name": "No List", "add": {"set": {"project_id": 3}}},
                {"name": "Empty List", "add": {"list": "", "set": {}}}
            ]
        }"#;
        let sheet = Sheet::from_json(built).unwrap();
        let adds: Vec<Option<GroupAdd>> = sheet.groups.into_iter().map(|g| g.add).collect();
        assert_eq!(
            adds,
            vec![
                Some(GroupAdd {
                    list: "task_list".to_string(),
                    set: serde_json::json!({"project_id": 3}),
                }),
                Some(GroupAdd {
                    list: "task_list".to_string(),
                    set: serde_json::json!({}),
                }),
                None,
                None,
                None,
            ]
        );
    }
}
