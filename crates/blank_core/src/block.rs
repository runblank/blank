//! The blocks a page, a list's tiles or a sheet is made of, and the actions a sheet
//! offers. Plain data, filled in by whatever reads the workspace.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Number, Value};

use crate::{FieldKind, Filter, today::text};

/// The most labels a chart keeps.
const MOST_LABELS: usize = 60;
/// The most series a chart keeps.
const MOST_SERIES: usize = 6;
/// The most periods a chart keeps.
const MOST_PERIODS: usize = 5;
/// The most rows a rows block keeps.
const MOST_ROWS: usize = 50;
/// The most columns a board keeps.
const MOST_COLUMNS: usize = 12;
/// The most cards a board column keeps.
const MOST_CARDS: usize = 200;
/// The most items a calendar keeps.
const MOST_ITEMS: usize = 1000;
/// The most bars a timeline keeps.
const MOST_BARS: usize = 200;
/// The most characters a text block's body keeps.
const MOST_BODY: usize = 2000;
/// The most entries an action's ask keeps.
const MOST_ASK: usize = 6;
/// The most filters a block's open keeps.
const MOST_OPEN_FILTERS: usize = 6;
/// The most tiles a list keeps.
const MOST_TILES: usize = 4;
/// A figure's tone, when it is plainly good or bad.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// A figure that is plainly good.
    Good,
    /// A figure that is plainly bad.
    Bad,
}

/// Something a block opens when a person clicks it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Open {
    /// A list, perhaps only one of its processes and with filters in place.
    List {
        /// The list's id, which is its view's name.
        list: String,
        /// The process, when only one is shown.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
        /// The filters to put in place, empty when the person's own stay.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        filters: Vec<Filter>,
    },
    /// One thing's sheet.
    Sheet {
        /// The kind of thing.
        sheet: String,
        /// Which one.
        key: String,
    },
}

impl std::fmt::Debug for Open {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Open::List {
                list,
                scope,
                filters,
            } => f
                .debug_struct("List")
                .field("list", list)
                .field("scope", scope)
                .field("filters", &filters.len())
                .finish(),
            Open::Sheet { sheet, key } => f
                .debug_struct("Sheet")
                .field("sheet", sheet)
                .field("key", key)
                .finish(),
        }
    }
}

/// One line of a rows block, written as in a sheet's group.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockRow {
    /// The thing's name.
    pub name: String,
    /// One quiet line under the name.
    #[serde(default)]
    pub detail: String,
    /// A short text at the right: the amount, a day or a way.
    #[serde(default)]
    pub amount: String,
    /// The kind of sheet the row opens, if it opens one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The key of the sheet the row opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// One card of a board.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardCard {
    /// The card's name.
    pub name: String,
    /// One quiet line under the name.
    #[serde(default)]
    pub detail: String,
    /// A short text at the right.
    #[serde(default)]
    pub amount: String,
    /// The kind of sheet the card opens, if it opens one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The key of the sheet the card opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The key of the table row behind the card, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<Value>,
}

/// One column of a board.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardColumn {
    /// The column's name.
    pub name: String,
    /// The value a card takes when moved here.
    #[serde(default)]
    pub value: String,
    /// The cards in the column.
    #[serde(default)]
    pub cards: Vec<BoardCard>,
}

/// What moving a card does: sets a table column to its new column's value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardMove {
    /// The table behind the cards.
    pub table: String,
    /// The column of the table that holds the value.
    pub column: String,
}

/// One item of a calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarItem {
    /// The day as `YYYY-MM-DD`.
    pub day: String,
    /// The last day as `YYYY-MM-DD` when it lasts several days.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// The thing's name.
    pub name: String,
    /// One quiet line under the name.
    #[serde(default)]
    pub detail: String,
    /// The kind of sheet the item opens, if it opens one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The key of the sheet the item opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// The key of the table row behind the item, when it has one. An item with a row may
    /// be moved to another day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<Value>,
}

/// One bar of a timeline: one thing from its first day to its last.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimelineBar {
    /// The bar's name.
    pub name: String,
    /// One quiet line under the name.
    #[serde(default)]
    pub detail: String,
    /// The first day as `YYYY-MM-DD`.
    pub start: String,
    /// The last day as `YYYY-MM-DD`, when it lasts later than its first day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
    /// The id other bars name in `after`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The ids of the bars this one comes after.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<String>,
    /// The kind of sheet the bar opens, if it opens one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sheet: Option<String>,
    /// The key of the sheet the bar opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// How a chart draws its series.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartShape {
    /// One bar per series for each label.
    Bar,
    /// A line through each series.
    Line,
    /// How a whole splits into parts; only the first series is used.
    Share,
    /// The parts of one whole as a ring; only the first series is used.
    Ring,
}

/// One of the colours a chart may draw a series or a part in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartColor {
    /// Blue.
    Blue,
    /// Amber.
    Amber,
    /// Teal.
    Teal,
    /// Red.
    Red,
    /// Violet.
    Violet,
    /// Green.
    Green,
    /// Grey.
    Grey,
}

/// One series of a chart.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartSeries {
    /// The series' name.
    pub name: String,
    /// One value for each label.
    #[serde(default)]
    pub values: Vec<Number>,
    /// Each value written ready to read, one for each value.
    #[serde(default)]
    pub shown: Vec<String>,
    /// The colour to draw the series in, when it names one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ChartColor>,
}

/// A line across a bar or line chart at one value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartTarget {
    /// The value the line crosses at.
    pub value: Number,
    /// The line's name, when it gives one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The value written ready to read, as the chart writes figures.
    #[serde(default)]
    pub shown: String,
}

/// One period of a chart: its name, data, target and per-label clicks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChartPeriod {
    /// The period's name, as its switch shows it.
    pub name: String,
    /// One text for each group or part.
    #[serde(default)]
    pub labels: Vec<String>,
    /// The series, each with one value for each label.
    #[serde(default)]
    pub series: Vec<ChartSeries>,
    /// A line across a bar or line chart at one value, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ChartTarget>,
    /// What a click on each label opens, empty or one for each label.
    #[serde(default, skip_serializing_if = "opens_say_nothing")]
    pub opens_each: Vec<Option<Open>>,
}

/// One entry of what an action button asks for first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskField {
    /// The name the answer goes by in `input`.
    pub name: String,
    /// What the person reads.
    pub label: String,
    /// The kind of field.
    #[serde(default)]
    pub kind: FieldKind,
    /// Whether a value is needed.
    #[serde(default)]
    pub required: bool,
    /// The words to choose from, when the kind is `choice`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// What an email action already fills in. Every part may be missing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionEmail {
    /// Who the email goes to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<String>,
    /// The subject line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    /// The words of the email.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

impl ActionEmail {
    /// Reads `"email"` from an action leniently. Parts of the wrong kind are left out.
    pub(crate) fn from_value(value: &Value) -> Option<ActionEmail> {
        let object = value.as_object()?;
        let to = match object.get("to") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|item| match item {
                    Value::String(address) => Some(address.trim().to_string()),
                    _ => None,
                })
                .filter(|address| !address.is_empty())
                .collect(),
            _ => Vec::new(),
        };
        let subject = match object.get("subject") {
            Some(Value::String(subject)) => subject.clone(),
            _ => String::new(),
        };
        let text = match object.get("text") {
            Some(Value::String(text)) => text.clone(),
            _ => String::new(),
        };
        Some(ActionEmail { to, subject, text })
    }
}

/// Whom a WhatsApp action writes to. It has no derived `Debug`, so that a phone number is
/// never printed by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionWhatsApp {
    /// Their phone number, as the record writes it.
    pub to: String,
    /// The template it starts with. Without one the chat opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<ActionTemplate>,
}

impl std::fmt::Debug for ActionWhatsApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionWhatsApp")
            .field("template", &self.template)
            .finish_non_exhaustive()
    }
}

/// A WhatsApp template, which is known by its name and its language. It has no derived `Debug`,
/// because what it starts with is about somebody.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionTemplate {
    pub name: String,
    pub language: String,
    /// What the fields of its variables hold at first, by the variable. The person can change
    /// it before they send it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

impl std::fmt::Debug for ActionTemplate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionTemplate")
            .field("name", &self.name)
            .field("language", &self.language)
            .finish_non_exhaustive()
    }
}

impl ActionWhatsApp {
    /// Reads `"whatsapp"` from an action leniently. `None` without a phone number, and a
    /// template that lacks its name or its language is left out. A value is text, as it is or
    /// as `{"text": …}`, or a number.
    pub(crate) fn from_value(value: &Value) -> Option<ActionWhatsApp> {
        let object = value.as_object()?;
        let words = |name: &str| {
            let words = object.get(name)?.as_str()?.trim();
            (!words.is_empty()).then(|| words.to_string())
        };
        let value = |(key, value): (&String, &Value)| {
            let text = match value.get("text").unwrap_or(value) {
                Value::String(text) => text.trim().to_string(),
                Value::Number(number) => number.to_string(),
                _ => return None,
            };
            (!text.is_empty()).then(|| (key.clone(), text))
        };
        let values = object.get("values").and_then(Value::as_object);
        let values = values.into_iter().flatten().filter_map(value).collect();
        let template = words("template").zip(words("language"));
        Some(ActionWhatsApp {
            to: words("to").filter(|to| has_digits(to))?,
            template: template.map(|(name, language)| ActionTemplate {
                name,
                language,
                values,
            }),
        })
    }
}

/// What the rows of a list offer on WhatsApp.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RowsWhatsApp {
    /// What the button says.
    pub label: String,
    /// Whom each row is about, when it has a phone number.
    pub rows: Vec<Option<ActionWhatsApp>>,
}

impl RowsWhatsApp {
    /// The button that a list's settings give its rows, with what each row puts into it: the
    /// phone number and the values. `None` when it has no words.
    pub fn new(button: &Value, rows: Vec<Option<Map<String, Value>>>) -> Option<RowsWhatsApp> {
        let button = button.as_object()?;
        let label = text(button.get("label"))?;
        let whom = |row: Option<Map<String, Value>>| {
            let mut whom = button.clone();
            whom.extend(row?);
            ActionWhatsApp::from_value(&Value::Object(whom))
        };
        Some(RowsWhatsApp {
            label,
            rows: rows.into_iter().map(whom).collect(),
        })
    }
}

/// Whether there is anything in it that a phone number is made of.
pub(crate) fn has_digits(phone: &str) -> bool {
    phone.bytes().any(|byte| byte.is_ascii_digit())
}

/// A button on a sheet, behind which an action stands, or that writes an email or a WhatsApp
/// message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionButton {
    /// What the button says.
    pub label: String,
    /// The action's name without `act_`. Empty when the button writes something instead.
    pub act: String,
    /// What the email starts with, when the button writes an email instead of acting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<ActionEmail>,
    /// Whom it is for, when the button writes on WhatsApp instead of acting.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub whatsapp: Option<ActionWhatsApp>,
    /// What the button asks for first. Empty when it asks nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ask: Vec<AskField>,
}

/// How a block is sized on a page: its width in its row, its height, and the sizes of the
/// parts inside it. A key that was not given or could not be read is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockLayout {
    /// A fixed width in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Number>,
    /// Its share of the width left over in the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grow: Option<Number>,
    /// A fixed height in pixels, for a block without a natural height.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Number>,
    /// The width of each column of a board, in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_width: Option<Number>,
    /// The least number of week rows a calendar shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weeks: Option<Number>,
    /// The most rows a short list draws.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rows: Option<Number>,
}

impl BlockLayout {
    /// Reads the layout keys of one block's JSON, leniently. A key that is missing or
    /// holds a value that cannot be read is left out.
    pub(crate) fn from_value(value: &Value) -> BlockLayout {
        let Some(object) = value.as_object() else {
            return BlockLayout::default();
        };
        BlockLayout {
            width: positive_number(object.get("width")),
            grow: positive_number(object.get("grow")),
            height: positive_number(object.get("height")),
            column_width: positive_number(object.get("column_width")),
            weeks: whole_number(object.get("weeks"), 6),
            max_rows: whole_number(object.get("max_rows"), u64::MAX),
        }
    }

    /// The fixed width in pixels, when the block has one.
    pub fn width_px(&self) -> Option<f32> {
        pixels(self.width.as_ref())
    }

    /// The block's share of the width left over in its row. One when it gives none.
    pub fn grow_share(&self) -> f32 {
        pixels(self.grow.as_ref()).unwrap_or(1.0)
    }

    /// The fixed height in pixels, when the block has one.
    pub fn height_px(&self) -> Option<f32> {
        pixels(self.height.as_ref())
    }

    /// The fixed width of each board column in pixels, when the block gives one.
    pub fn column_width_px(&self) -> Option<f32> {
        pixels(self.column_width.as_ref())
    }

    /// The least number of week rows a calendar shows, when the block gives one.
    pub fn weeks(&self) -> Option<usize> {
        self.weeks
            .as_ref()
            .and_then(Number::as_u64)
            .map(|n| n as usize)
    }

    /// The most rows a short list draws, when the block gives one.
    pub fn max_rows(&self) -> Option<usize> {
        self.max_rows
            .as_ref()
            .and_then(Number::as_u64)
            .map(|n| n as usize)
    }
}

/// Reads a JSON number in pixels or shares that is greater than zero.
fn positive_number(value: Option<&Value>) -> Option<Number> {
    let Value::Number(number) = value? else {
        return None;
    };
    let amount = number.as_f64()?;
    (amount.is_finite() && amount > 0.0).then(|| number.clone())
}

/// Reads a JSON whole number from one to `most`.
fn whole_number(value: Option<&Value>, most: u64) -> Option<Number> {
    let Value::Number(number) = value? else {
        return None;
    };
    let amount = number.as_u64()?;
    (amount >= 1 && amount <= most).then(|| number.clone())
}

/// A read number as a pixel size or share.
fn pixels(number: Option<&Number>) -> Option<f32> {
    number.and_then(Number::as_f64).map(|value| value as f32)
}

/// One block of a page, above a list or on a sheet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    /// One figure with its label.
    Number {
        /// What the figure is of.
        label: String,
        /// The figure written ready to read.
        value: String,
        /// One quiet line under it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
        /// Whether the figure is plainly good or bad.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tone: Option<Tone>,
        /// What a click shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opens: Option<Open>,
    },
    /// How far something is: done of a total.
    Progress {
        /// What is being done.
        label: String,
        /// How far along it is.
        done: Number,
        /// The total.
        of: Number,
        /// One quiet line under it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Bars, a line or shares of a whole.
    Chart {
        /// How the chart draws its series.
        shape: ChartShape,
        /// The chart's title.
        title: String,
        /// One text for each group or part.
        #[serde(default)]
        labels: Vec<String>,
        /// The series, each with one value for each label.
        #[serde(default)]
        series: Vec<ChartSeries>,
        /// A `to_char` pattern for the figures, when the chart gives one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<String>,
        /// Whether a bar chart stacks the series of one label on top of each other.
        #[serde(default, skip_serializing_if = "is_false")]
        stacked: bool,
        /// Whether a bar chart runs its bars from left to right.
        #[serde(default, skip_serializing_if = "is_false")]
        sideways: bool,
        /// A line across a bar or line chart at one value, when it has one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<ChartTarget>,
        /// The colour of each part of a share or ring, empty or one for each label.
        #[serde(default, skip_serializing_if = "colors_say_nothing")]
        colors: Vec<Option<ChartColor>>,
        /// What a click on the chart opens.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opens: Option<Open>,
        /// What a click on each label opens, empty or one for each label.
        #[serde(default, skip_serializing_if = "opens_say_nothing")]
        opens_each: Vec<Option<Open>>,
        /// The periods to switch between, empty when the chart has none.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        periods: Vec<ChartPeriod>,
    },
    /// A short list.
    Rows {
        /// The list's title.
        title: String,
        /// The rows.
        #[serde(default)]
        rows: Vec<BlockRow>,
        /// What a click on the block shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opens: Option<Open>,
    },
    /// Things as cards, in a column for each step.
    Board {
        /// The board's title.
        title: String,
        /// The columns, in the order of the steps.
        #[serde(default)]
        columns: Vec<BoardColumn>,
        /// What moving a card does, when a person may move one.
        #[serde(rename = "move", default, skip_serializing_if = "Option::is_none")]
        move_to: Option<BoardMove>,
    },
    /// Things by their day.
    Calendar {
        /// The calendar's title.
        title: String,
        /// The items.
        #[serde(default)]
        items: Vec<CalendarItem>,
    },
    /// Things as bars from their first day to their last.
    Timeline {
        /// The timeline's title.
        title: String,
        /// The bars, in the order given.
        #[serde(default)]
        bars: Vec<TimelineBar>,
    },
    /// A heading, a few words, or both.
    Text {
        /// A heading, when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        heading: Option<String>,
        /// The body, when there is one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body: Option<String>,
    },
    /// A button behind which an action stands, or that writes an email or a WhatsApp message.
    Action {
        /// What the button says.
        label: String,
        /// The action's name without `act_`. Empty when the button writes something instead.
        act: String,
        /// What the email starts with, when the button writes an email instead of acting.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        email: Option<ActionEmail>,
        /// Whom it is for, when the button writes on WhatsApp instead of acting.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        whatsapp: Option<ActionWhatsApp>,
        /// What the button asks for first. Empty when it asks nothing.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ask: Vec<AskField>,
    },
}

impl ActionButton {
    /// Reads one action button from JSON, leniently. `None` when it has no label, or
    /// neither a valid act name nor somebody to write to.
    pub(crate) fn from_value(value: &Value) -> Option<ActionButton> {
        let object = value.as_object()?;
        let label = text(object.get("label"))?;
        let act = match object.get("act") {
            Some(Value::String(act)) if valid_act(act) => Some(act.clone()),
            _ => None,
        };
        if let Some(act) = act {
            return Some(ActionButton {
                label,
                act,
                email: None,
                whatsapp: None,
                ask: ask_fields(object.get("ask")),
            });
        }
        let email = object.get("email").and_then(ActionEmail::from_value);
        let whatsapp = object.get("whatsapp").filter(|_| email.is_none());
        let whatsapp = whatsapp.and_then(ActionWhatsApp::from_value);
        (email.is_some() || whatsapp.is_some()).then(|| ActionButton {
            label,
            act: String::new(),
            email,
            whatsapp,
            ask: Vec::new(),
        })
    }
}

impl Block {
    /// Builds one block from what a workspace's own function returned, read leniently.
    /// `None` when it is not an object, has no known `kind`, or lacks what its kind needs.
    pub fn from_json(built: &str) -> Option<Block> {
        let value: Value = serde_json::from_str(built).ok()?;
        Block::from_value(&value)
    }

    /// Reads the tiles a list shows above its table from what its function returned,
    /// read leniently. Only number and progress blocks count, at most four.
    pub fn tiles_from_json(built: Option<&str>) -> Vec<Block> {
        let Some(built) = built else {
            return Vec::new();
        };
        let Ok(Value::Array(items)) = serde_json::from_str::<Value>(built) else {
            return Vec::new();
        };
        let mut tiles = Vec::new();
        for item in &items {
            let Some(block) = Block::from_value(item) else {
                continue;
            };
            if !matches!(block, Block::Number { .. } | Block::Progress { .. }) {
                continue;
            }
            tiles.push(block);
            if tiles.len() == MOST_TILES {
                break;
            }
        }
        tiles
    }

    /// Drops every link on the block to a list that is not in `lists` or a sheet of a
    /// kind that is not in `sheets`, so that whatever still has a link can be opened.
    pub fn keep_links_to(&mut self, sheets: &[String], lists: &[String]) {
        self.keep_sheet_links_to(sheets);
        let keeps = |open: &Open| match open {
            Open::List { list, .. } => lists.contains(list),
            Open::Sheet { sheet, .. } => sheets.contains(sheet),
        };
        match self {
            Block::Number { opens, .. } | Block::Rows { opens, .. } => {
                if opens.as_ref().is_some_and(|open| !keeps(open)) {
                    *opens = None;
                }
            }
            Block::Chart {
                opens,
                opens_each,
                periods,
                ..
            } => {
                if opens.as_ref().is_some_and(|open| !keeps(open)) {
                    *opens = None;
                }
                let entries = std::iter::once(opens_each)
                    .chain(periods.iter_mut().map(|period| &mut period.opens_each));
                for entry in entries.flatten() {
                    if entry.as_ref().is_some_and(|open| !keeps(open)) {
                        *entry = None;
                    }
                }
            }
            _ => {}
        }
    }

    /// Drops every link on the block to a sheet of a kind that is not in `kinds`.
    pub(crate) fn keep_sheet_links_to(&mut self, kinds: &[String]) {
        let known = |sheet: &str| kinds.iter().any(|kind| kind == sheet);
        match self {
            Block::Number { opens, .. } | Block::Rows { opens, .. } => {
                if matches!(opens, Some(Open::Sheet { sheet, .. }) if !known(sheet)) {
                    *opens = None;
                }
            }
            _ => {}
        }
        match self {
            Block::Rows { rows, .. } => {
                for row in rows {
                    if row.sheet.as_deref().is_some_and(|sheet| !known(sheet)) {
                        row.sheet = None;
                        row.key = None;
                    }
                }
            }
            Block::Board { columns, .. } => {
                for card in columns
                    .iter_mut()
                    .flat_map(|column| column.cards.iter_mut())
                {
                    if card.sheet.as_deref().is_some_and(|sheet| !known(sheet)) {
                        card.sheet = None;
                        card.key = None;
                    }
                }
            }
            Block::Calendar { items, .. } => {
                for item in items {
                    if item.sheet.as_deref().is_some_and(|sheet| !known(sheet)) {
                        item.sheet = None;
                        item.key = None;
                    }
                }
            }
            Block::Timeline { bars, .. } => {
                for bar in bars {
                    if bar.sheet.as_deref().is_some_and(|sheet| !known(sheet)) {
                        bar.sheet = None;
                        bar.key = None;
                    }
                }
            }
            _ => {}
        }
    }

    /// Reads one block from a JSON value, leaving out what its kind needs and keeps none
    /// of.
    pub(crate) fn from_value(value: &Value) -> Option<Block> {
        let object = value.as_object()?;
        let kind = match object.get("kind") {
            Some(Value::String(kind)) => kind.as_str(),
            _ => return None,
        };
        match kind {
            "number" => number_block(object),
            "progress" => progress_block(object),
            "chart" => chart_block(object),
            "rows" => rows_block(object),
            "board" => board_block(object),
            "calendar" => calendar_block(object),
            "timeline" => timeline_block(object),
            "text" => text_block(object),
            "action" => {
                let button = ActionButton::from_value(value)?;
                Some(Block::Action {
                    label: button.label,
                    act: button.act,
                    email: button.email,
                    whatsapp: button.whatsapp,
                    ask: button.ask,
                })
            }
            _ => None,
        }
    }
}

/// Reads a number block.
fn number_block(object: &Map<String, Value>) -> Option<Block> {
    let label = text(object.get("label"))?;
    let value = text(object.get("value"))?;
    let note = text(object.get("note"));
    let tone = match object.get("tone") {
        Some(Value::String(tone)) => match tone.as_str() {
            "good" => Some(Tone::Good),
            "bad" => Some(Tone::Bad),
            _ => None,
        },
        _ => None,
    };
    let opens = open_from(object.get("opens"));
    Some(Block::Number {
        label,
        value,
        note,
        tone,
        opens,
    })
}

/// Reads a progress block.
fn progress_block(object: &Map<String, Value>) -> Option<Block> {
    let label = text(object.get("label"))?;
    let done = number_value(object.get("done"))?;
    let of = number_value(object.get("of"))?;
    let note = text(object.get("note"));
    Some(Block::Progress {
        label,
        done,
        of,
        note,
    })
}

/// Reads a chart colour name. A name this version does not know is left out.
fn chart_color(value: Option<&Value>) -> Option<ChartColor> {
    match value?.as_str()? {
        "blue" => Some(ChartColor::Blue),
        "amber" => Some(ChartColor::Amber),
        "teal" => Some(ChartColor::Teal),
        "red" => Some(ChartColor::Red),
        "violet" => Some(ChartColor::Violet),
        "green" => Some(ChartColor::Green),
        "grey" => Some(ChartColor::Grey),
        _ => None,
    }
}

/// Reads the colours a share or ring gives its parts, one for each label.
fn chart_colors(value: Option<&Value>, labels: usize) -> Vec<Option<ChartColor>> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    if items.len() != labels {
        return Vec::new();
    }
    let colors: Vec<Option<ChartColor>> =
        items.iter().map(|item| chart_color(Some(item))).collect();
    if colors.iter().all(Option::is_none) {
        Vec::new()
    } else {
        colors
    }
}

/// Whether a chart's colours say nothing and are left out of its JSON.
fn colors_say_nothing(colors: &[Option<ChartColor>]) -> bool {
    colors.iter().all(Option::is_none)
}

/// Whether a setting is off and is left out of a block's JSON.
fn is_false(value: &bool) -> bool {
    !*value
}

/// Whether a chart's per-label clicks say nothing and are left out of its JSON.
fn opens_say_nothing(opens: &[Option<Open>]) -> bool {
    opens.iter().all(Option::is_none)
}

/// Reads what a click on each label opens, one for each label. A list of the wrong
/// length is ignored.
fn chart_opens_each(value: Option<&Value>, labels: usize) -> Vec<Option<Open>> {
    let Some(Value::Array(entries)) = value else {
        return Vec::new();
    };
    if entries.len() != labels {
        return Vec::new();
    }
    let opens: Vec<Option<Open>> = entries.iter().map(|entry| open_from(Some(entry))).collect();
    if opens.iter().all(Option::is_none) {
        Vec::new()
    } else {
        opens
    }
}

/// Reads a chart's target line. A target without a number is ignored.
fn chart_target(value: Option<&Value>, format: Option<&str>) -> Option<ChartTarget> {
    let object = value?.as_object()?;
    let value = match object.get("value") {
        Some(Value::Number(number)) if number.as_f64().is_some_and(f64::is_finite) => {
            number.clone()
        }
        _ => return None,
    };
    let label = text(object.get("label"));
    let shown = format_figure(&value, format);
    Some(ChartTarget {
        value,
        label,
        shown,
    })
}

/// Reads a chart's labels and series, leaving out a series with the wrong count of
/// values or a value that is not a number. Returns the kept labels, the count they had
/// before cutting, and the series.
fn read_chart_data(
    object: &Map<String, Value>,
    format: Option<&str>,
) -> Option<(Vec<String>, usize, Vec<ChartSeries>)> {
    let raw_labels = object.get("labels")?.as_array()?;
    let labels: Vec<String> = raw_labels
        .iter()
        .filter_map(|label| text(Some(label)))
        .collect();
    if labels.is_empty() {
        return None;
    }
    let raw_count = labels.len();
    let raw_series = object.get("series")?.as_array()?;
    let keep = raw_count.min(MOST_LABELS);
    let mut series = Vec::new();
    for entry in raw_series {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let Some(name) = text(entry.get("name")) else {
            continue;
        };
        let Some(raw_values) = entry.get("values").and_then(Value::as_array) else {
            continue;
        };
        if raw_values.len() != raw_count {
            continue;
        }
        let mut values = Vec::with_capacity(raw_values.len());
        let mut all_numbers = true;
        for value in raw_values {
            match value {
                Value::Number(number) => values.push(number.clone()),
                _ => {
                    all_numbers = false;
                    break;
                }
            }
        }
        if !all_numbers {
            continue;
        }
        values.truncate(keep);
        let shown = values
            .iter()
            .map(|value| format_figure(value, format))
            .collect();
        series.push(ChartSeries {
            name,
            values,
            shown,
            color: chart_color(entry.get("color")),
        });
        if series.len() == MOST_SERIES {
            break;
        }
    }
    if series.is_empty() {
        return None;
    }
    let mut labels = labels;
    labels.truncate(keep);
    Some((labels, raw_count, series))
}

/// Reads one period of a chart. A period without a name, labels or series is left out.
fn read_period(object: &Map<String, Value>, format: Option<&str>) -> Option<ChartPeriod> {
    let name = text(object.get("name"))?;
    let (labels, raw_count, series) = read_chart_data(object, format)?;
    let target = chart_target(object.get("target"), format);
    let mut opens_each = chart_opens_each(object.get("opens_each"), raw_count);
    opens_each.truncate(labels.len());
    Some(ChartPeriod {
        name,
        labels,
        series,
        target,
        opens_each,
    })
}

/// Reads up to five periods of a chart, leaving out any that cannot be read.
fn read_periods(value: Option<&Value>, format: Option<&str>) -> Vec<ChartPeriod> {
    let Some(Value::Array(entries)) = value else {
        return Vec::new();
    };
    let mut periods = Vec::new();
    for entry in entries {
        let Some(object) = entry.as_object() else {
            continue;
        };
        let Some(period) = read_period(object, format) else {
            continue;
        };
        periods.push(period);
        if periods.len() == MOST_PERIODS {
            break;
        }
    }
    periods
}

/// Reads a chart block, leaving out a series that has the wrong count of values or a
/// value that is not a number.
fn chart_block(object: &Map<String, Value>) -> Option<Block> {
    let shape = match object.get("shape").and_then(Value::as_str) {
        Some("bar") => ChartShape::Bar,
        Some("line") => ChartShape::Line,
        Some("share") => ChartShape::Share,
        Some("ring") => ChartShape::Ring,
        _ => return None,
    };
    let title = text(object.get("title"))?;
    let format = match object.get("format") {
        Some(Value::String(format)) if !format.is_empty() => Some(format.clone()),
        _ => None,
    };
    let periods = read_periods(object.get("periods"), format.as_deref());
    let (labels, series, target, opens_each) = if let Some(first) = periods.first() {
        (
            first.labels.clone(),
            first.series.clone(),
            first.target.clone(),
            first.opens_each.clone(),
        )
    } else {
        let (labels, raw_count, series) = read_chart_data(object, format.as_deref())?;
        let target = chart_target(object.get("target"), format.as_deref());
        let mut opens_each = chart_opens_each(object.get("opens_each"), raw_count);
        opens_each.truncate(labels.len());
        (labels, series, target, opens_each)
    };
    let stacked = matches!(object.get("stacked"), Some(Value::Bool(true)));
    let sideways = matches!(object.get("sideways"), Some(Value::Bool(true)));
    let colors = chart_colors(object.get("colors"), labels.len());
    let opens = open_from(object.get("opens"));
    Some(Block::Chart {
        shape,
        title,
        labels,
        series,
        format,
        stacked,
        sideways,
        target,
        colors,
        opens,
        opens_each,
        periods,
    })
}

/// Reads a rows block. Its rows may be empty.
fn rows_block(object: &Map<String, Value>) -> Option<Block> {
    let title = text(object.get("title"))?;
    let raw_rows = object.get("rows")?.as_array()?;
    let mut rows = Vec::new();
    for entry in raw_rows {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let Some(name) = text(entry.get("name")) else {
            continue;
        };
        let detail = text(entry.get("detail")).unwrap_or_default();
        let amount = text(entry.get("amount")).unwrap_or_default();
        let (sheet, key) = sheet_link(entry);
        rows.push(BlockRow {
            name,
            detail,
            amount,
            sheet,
            key,
        });
        if rows.len() == MOST_ROWS {
            break;
        }
    }
    let opens = open_from(object.get("opens"));
    Some(Block::Rows { title, rows, opens })
}

/// Reads a board block. Its columns may be empty.
fn board_block(object: &Map<String, Value>) -> Option<Block> {
    let title = text(object.get("title"))?;
    let raw_columns = object.get("columns")?.as_array()?;
    let mut columns = Vec::new();
    for entry in raw_columns {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let Some(name) = text(entry.get("name")) else {
            continue;
        };
        let value = text(entry.get("value")).unwrap_or_default();
        let mut cards = Vec::new();
        if let Some(raw_cards) = entry.get("cards").and_then(Value::as_array) {
            for card in raw_cards {
                let Some(card) = card.as_object() else {
                    continue;
                };
                let Some(name) = text(card.get("name")) else {
                    continue;
                };
                let detail = text(card.get("detail")).unwrap_or_default();
                let amount = text(card.get("amount")).unwrap_or_default();
                let (sheet, key) = sheet_link(card);
                let row = match card.get("row") {
                    Some(Value::Object(row)) => Some(Value::Object(row.clone())),
                    _ => None,
                };
                cards.push(BoardCard {
                    name,
                    detail,
                    amount,
                    sheet,
                    key,
                    row,
                });
                if cards.len() == MOST_CARDS {
                    break;
                }
            }
        }
        columns.push(BoardColumn { name, value, cards });
        if columns.len() == MOST_COLUMNS {
            break;
        }
    }
    let move_to = match object.get("move") {
        Some(Value::Object(mv)) => match (text(mv.get("table")), text(mv.get("column"))) {
            (Some(table), Some(column)) => Some(BoardMove { table, column }),
            _ => None,
        },
        _ => None,
    };
    Some(Block::Board {
        title,
        columns,
        move_to,
    })
}

/// Reads a calendar block, leaving out an item whose day is not a real day written
/// `YYYY-MM-DD`. Its items may be empty.
fn calendar_block(object: &Map<String, Value>) -> Option<Block> {
    let title = text(object.get("title"))?;
    let raw_items = object.get("items")?.as_array()?;
    let mut items = Vec::new();
    for entry in raw_items {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let Some(Value::String(day)) = entry.get("day") else {
            continue;
        };
        if !real_day(day) {
            continue;
        }
        let Some(name) = text(entry.get("name")) else {
            continue;
        };
        let end = match entry.get("end") {
            Some(Value::String(end)) if real_day(end) && end.as_str() >= day.as_str() => {
                Some(end.clone())
            }
            _ => None,
        };
        let detail = text(entry.get("detail")).unwrap_or_default();
        let (sheet, key) = sheet_link(entry);
        items.push(CalendarItem {
            day: day.clone(),
            end,
            name,
            detail,
            sheet,
            key,
            row: None,
        });
        if items.len() == MOST_ITEMS {
            break;
        }
    }
    Some(Block::Calendar { title, items })
}

/// Reads a timeline block, leaving out a bar without a name or a start that is not a real
/// day written `YYYY-MM-DD`. Its bars may be empty.
fn timeline_block(object: &Map<String, Value>) -> Option<Block> {
    let title = text(object.get("title"))?;
    let raw_bars = object.get("bars")?.as_array()?;
    let mut bars = Vec::new();
    for entry in raw_bars {
        let Some(entry) = entry.as_object() else {
            continue;
        };
        let Some(name) = text(entry.get("name")) else {
            continue;
        };
        let Some(Value::String(start)) = entry.get("start") else {
            continue;
        };
        if !real_day(start) {
            continue;
        }
        let end = match entry.get("end") {
            Some(Value::String(end)) if real_day(end) && end.as_str() >= start.as_str() => {
                Some(end.clone())
            }
            _ => None,
        };
        let detail = text(entry.get("detail")).unwrap_or_default();
        let id = text(entry.get("id"));
        let after = timeline_after(entry.get("after"));
        let (sheet, key) = sheet_link(entry);
        bars.push(TimelineBar {
            name,
            detail,
            start: start.clone(),
            end,
            id,
            after,
            sheet,
            key,
        });
        if bars.len() == MOST_BARS {
            break;
        }
    }
    Some(Block::Timeline { title, bars })
}

/// Reads a timeline bar's `after`: one id or a list of ids, read as text.
fn timeline_after(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items.iter().filter_map(|item| text(Some(item))).collect(),
        Some(item) => text(Some(item)).into_iter().collect(),
        None => Vec::new(),
    }
}

/// Reads a text block. `None` when it has both no heading and no body.
fn text_block(object: &Map<String, Value>) -> Option<Block> {
    let heading = text(object.get("heading"));
    let body =
        text(object.get("body")).map(|body| body.chars().take(MOST_BODY).collect::<String>());
    if heading.is_none() && body.is_none() {
        return None;
    }
    Some(Block::Text { heading, body })
}

/// Reads what a block opens. `None` when it names neither a list nor a sheet with a key.
fn open_from(value: Option<&Value>) -> Option<Open> {
    let object = value?.as_object()?;
    if let Some(Value::String(list)) = object.get("list")
        && !list.is_empty()
    {
        let scope = match object.get("scope") {
            Some(Value::String(scope)) if !scope.is_empty() => Some(scope.clone()),
            _ => None,
        };
        let filters = open_filters(object.get("filters"));
        return Some(Open::List {
            list: list.clone(),
            scope,
            filters,
        });
    }
    let sheet = match object.get("sheet") {
        Some(Value::String(sheet)) if !sheet.is_empty() => sheet.clone(),
        _ => return None,
    };
    let key = text(object.get("key"))?;
    Some(Open::Sheet { sheet, key })
}

/// Reads the filters an open puts in place, leaving out an entry that is not an object or
/// has no column, and keeping at most six.
fn open_filters(value: Option<&Value>) -> Vec<Filter> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let mut filters = Vec::new();
    for item in items {
        let Some(object) = item.as_object() else {
            continue;
        };
        let Some(Value::String(column)) = object.get("column") else {
            continue;
        };
        if column.is_empty() {
            continue;
        }
        let keep = match object.get("keep") {
            Some(Value::Array(values)) => values
                .iter()
                .filter_map(|value| match value {
                    Value::String(value) => Some(value.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        };
        let from = match object.get("from") {
            Some(Value::String(from)) => Some(from.clone()),
            _ => None,
        };
        let to = match object.get("to") {
            Some(Value::String(to)) => Some(to.clone()),
            _ => None,
        };
        filters.push(Filter {
            column: column.clone(),
            keep,
            from,
            to,
        });
        if filters.len() == MOST_OPEN_FILTERS {
            break;
        }
    }
    filters
}

/// Reads a row's, card's or item's link to a sheet: both the kind and the key, or neither.
fn sheet_link(object: &Map<String, Value>) -> (Option<String>, Option<String>) {
    let sheet = match object.get("sheet") {
        Some(Value::String(sheet)) if !sheet.is_empty() => sheet.clone(),
        _ => return (None, None),
    };
    let Some(key) = text(object.get("key")) else {
        return (None, None);
    };
    (Some(sheet), Some(key))
}

/// Reads a JSON number.
fn number_value(value: Option<&Value>) -> Option<Number> {
    match value {
        Some(Value::Number(number)) => Some(number.clone()),
        _ => None,
    }
}

/// Reads what an action asks for, leaving out an entry without a name, a label or a
/// known kind.
fn ask_fields(value: Option<&Value>) -> Vec<AskField> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let mut ask = Vec::new();
    for item in items {
        let Some(object) = item.as_object() else {
            continue;
        };
        let Some(name) = text(object.get("name")) else {
            continue;
        };
        let Some(label) = text(object.get("label")) else {
            continue;
        };
        let kind = match object.get("kind") {
            Some(Value::String(kind)) => field_kind(kind),
            _ => FieldKind::Text,
        };
        let required = matches!(object.get("required"), Some(Value::Bool(true)));
        let choices = match object.get("choices") {
            Some(Value::Array(choices)) => choices
                .iter()
                .filter_map(|choice| text(Some(choice)))
                .collect(),
            _ => Vec::new(),
        };
        ask.push(AskField {
            name,
            label,
            kind,
            required,
            choices,
        });
        if ask.len() == MOST_ASK {
            break;
        }
    }
    ask
}

/// Reads an ask entry's kind from its name. A name that is not one of the kinds a form
/// asks for, and `link`, is read as text.
fn field_kind(name: &str) -> FieldKind {
    match name {
        "long_text" => FieldKind::LongText,
        "number" => FieldKind::Number,
        "money" => FieldKind::Money,
        "percent" => FieldKind::Percent,
        "date" => FieldKind::Date,
        "moment" => FieldKind::Moment,
        "flag" => FieldKind::Flag,
        "choice" => FieldKind::Choice,
        "email" => FieldKind::Email,
        "phone" => FieldKind::Phone,
        "web" => FieldKind::Web,
        "file" => FieldKind::File,
        _ => FieldKind::Text,
    }
}

/// Whether an act name has the shape a workspace function may have: lowercase letters,
/// digits and underscores, starting with a letter, at most 48 characters.
fn valid_act(act: &str) -> bool {
    let bytes = act.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 48
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
}

/// Writes one figure of a chart ready to read: with the chart's own `to_char` pattern
/// when it has one, or else with digit grouping as a list's numbers are written.
fn format_figure(number: &Number, format: Option<&str>) -> String {
    match format {
        Some(pattern) => format_with_pattern(number, pattern),
        None => {
            if let Some(integer) = number.as_i64() {
                group_integer(&integer.to_string(), 3)
            } else if let Some(integer) = number.as_u64() {
                group_integer(&integer.to_string(), 3)
            } else {
                let value = number.as_f64().unwrap_or(0.0);
                plain_figure(value, 6)
            }
        }
    }
}

/// Formats a number with no pattern, keeping at most `decimals` places after the point
/// and leaving out trailing zeros.
fn plain_figure(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let negative = value < 0.0;
    let scaled = format!("{:.*}", decimals, value.abs());
    let (integer, fraction) = scaled.split_once('.').unwrap_or((&scaled, ""));
    let fraction = fraction.trim_end_matches('0');
    let zero = integer.chars().all(|c| c == '0') && fraction.is_empty();
    let integer = group_integer(integer, 3);
    let sign = if negative && !zero { "-" } else { "" };
    if fraction.is_empty() {
        format!("{sign}{integer}")
    } else {
        format!("{sign}{integer}.{fraction}")
    }
}

/// Groups the digits of an integer string every `size` places from the right.
fn group_integer(integer: &str, size: usize) -> String {
    let (negative, digits) = match integer.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, integer),
    };
    let size = size.max(1);
    let mut grouped = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at) % size == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if negative {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// Formats a number the way a `to_char` pattern writes it. A pattern without any digit
/// placeholder falls back to the plain grouping.
fn format_with_pattern(number: &Number, pattern: &str) -> String {
    let cleaned = pattern.replace("FM", "");
    let chars: Vec<char> = cleaned.chars().collect();
    let Some(first) = chars.iter().position(|c| *c == '9' || *c == '0') else {
        return format_figure(number, None);
    };
    let Some(last) = chars.iter().rposition(|c| *c == '9' || *c == '0') else {
        return format_figure(number, None);
    };
    let prefix: String = chars[..first].iter().collect();
    let suffix: String = chars[last + 1..].iter().collect();
    let middle: String = chars[first..=last].iter().collect();
    let (integer_template, fraction_template) = match middle.split_once(['.', 'D']) {
        Some((integer, fraction)) => (integer, fraction),
        None => (middle.as_str(), ""),
    };
    let has_groups = integer_template.chars().any(|c| c == ',' || c == 'G');
    let digits_after_last = integer_template
        .rsplit_once([',', 'G'])
        .map(|(_, tail)| tail.chars().filter(|c| *c == '9' || *c == '0').count())
        .filter(|count| *count > 0)
        .unwrap_or(3);
    let group_size = if has_groups { digits_after_last } else { 3 };
    let zeros = integer_template
        .chars()
        .filter(|c| *c == '0')
        .count()
        .max(1);
    let fraction_digits = fraction_template
        .chars()
        .filter(|c| *c == '9' || *c == '0')
        .count()
        .min(18);
    let min_fraction = fraction_template
        .chars()
        .enumerate()
        .filter(|(_, c)| *c == '9' || *c == '0')
        .filter(|(_, c)| *c == '0')
        .map(|(at, _)| (at + 1).min(fraction_digits))
        .max()
        .unwrap_or(0);

    let scaled: i128 = if let Some(integer) = number.as_i64() {
        i128::from(integer) * 10i128.pow(fraction_digits as u32)
    } else if let Some(integer) = number.as_u64() {
        i128::from(integer) * 10i128.pow(fraction_digits as u32)
    } else {
        let value = number.as_f64().unwrap_or(0.0);
        (value * 10f64.powi(fraction_digits as i32)).round() as i128
    };
    let negative = scaled < 0;
    let magnitude = scaled.unsigned_abs().to_string();
    let digit_count = magnitude.len();
    let (integer_part, fraction_part) = if fraction_digits == 0 {
        (magnitude.clone(), String::new())
    } else if digit_count <= fraction_digits {
        (
            "0".to_string(),
            format!("{}{}", "0".repeat(fraction_digits - digit_count), magnitude),
        )
    } else {
        let split = digit_count - fraction_digits;
        (
            magnitude[..split].to_string(),
            magnitude[split..].to_string(),
        )
    };
    let integer_part = if integer_part.len() < zeros {
        format!("{}{}", "0".repeat(zeros - integer_part.len()), integer_part)
    } else {
        integer_part
    };
    let mut fraction_part = fraction_part;
    while fraction_part.len() > min_fraction && fraction_part.ends_with('0') {
        fraction_part.pop();
    }
    let integer = if has_groups {
        group_integer(&integer_part, group_size)
    } else {
        integer_part
    };
    let sign = if negative && scaled != 0 { "-" } else { "" };
    if fraction_part.is_empty() {
        format!("{sign}{prefix}{integer}{suffix}")
    } else {
        format!("{sign}{prefix}{integer}.{fraction_part}{suffix}")
    }
}

/// Whether `day` is a real day written `YYYY-MM-DD`.
fn real_day(day: &str) -> bool {
    let bytes = day.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if bytes
        .iter()
        .enumerate()
        .any(|(at, byte)| at != 4 && at != 7 && !byte.is_ascii_digit())
    {
        return false;
    }
    let year = day[0..4].parse::<u32>().ok().unwrap_or(0);
    let month = day[5..7].parse::<u32>().ok().unwrap_or(0);
    let date = day[8..10].parse::<u32>().ok().unwrap_or(0);
    if year == 0 || !(1..=12).contains(&month) || date == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    date <= days
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Reads an array of blocks as a page does.
    fn read_all(value: Value) -> Vec<Block> {
        value
            .as_array()
            .map(|items| items.iter().filter_map(Block::from_value).collect())
            .unwrap_or_default()
    }

    #[test]
    fn a_block_of_each_kind_is_read() {
        assert_eq!(
            Block::from_json(
                r#"{"kind":"number","label":"Open","value":"8","note":"3 late","tone":"bad","opens":{"list":"tasks","scope":"Open"}}"#
            ),
            Some(Block::Number {
                label: "Open".to_string(),
                value: "8".to_string(),
                note: Some("3 late".to_string()),
                tone: Some(Tone::Bad),
                opens: Some(Open::List {
                    list: "tasks".to_string(),
                    scope: Some("Open".to_string()),
                    filters: Vec::new(),
                }),
            })
        );
        assert_eq!(
            Block::from_json(
                r#"{"kind":"progress","label":"Launch","done":3,"of":8,"note":"3 of 8"}"#
            ),
            Some(Block::Progress {
                label: "Launch".to_string(),
                done: Number::from(3),
                of: Number::from(8),
                note: Some("3 of 8".to_string()),
            })
        );
        let chart = Block::from_json(
            r#"{"kind":"chart","shape":"line","title":"Leads","labels":["Dec 1","Dec 8"],"series":[{"name":"New","values":[3,5],"shown":["ignored","ignored"]}],"format":"FM999,990"}"#,
        );
        assert!(matches!(
            chart,
            Some(Block::Chart {
                shape: ChartShape::Line,
                labels,
                series,
                format: Some(format),
                ..
            }) if labels == ["Dec 1", "Dec 8"]
                && series.len() == 1
                && series[0].name == "New"
                && series[0].values == [Number::from(3), Number::from(5)]
                && series[0].shown == ["3", "5"]
                && format == "FM999,990"
        ));
        assert_eq!(
            Block::from_json(
                r#"{"kind":"rows","title":"Due","rows":[{"name":"Roof","detail":"Crestline","amount":"Dec 23","sheet":"job","key":31}],"opens":{"list":"jobs"}}"#
            ),
            Some(Block::Rows {
                title: "Due".to_string(),
                rows: vec![BlockRow {
                    name: "Roof".to_string(),
                    detail: "Crestline".to_string(),
                    amount: "Dec 23".to_string(),
                    sheet: Some("job".to_string()),
                    key: Some("31".to_string()),
                }],
                opens: Some(Open::List {
                    list: "jobs".to_string(),
                    scope: None,
                    filters: Vec::new(),
                }),
            })
        );
        assert_eq!(
            Block::from_json(
                r#"{"kind":"board","title":"Jobs","columns":[{"name":"New","value":"New","cards":[{"name":"Roof","detail":"Crestline","amount":"$6,500","sheet":"job","key":"31","row":{"id":31}}]}],"move":{"table":"jobs","column":"stage"}}"#
            ),
            Some(Block::Board {
                title: "Jobs".to_string(),
                columns: vec![BoardColumn {
                    name: "New".to_string(),
                    value: "New".to_string(),
                    cards: vec![BoardCard {
                        name: "Roof".to_string(),
                        detail: "Crestline".to_string(),
                        amount: "$6,500".to_string(),
                        sheet: Some("job".to_string()),
                        key: Some("31".to_string()),
                        row: Some(json!({"id": 31})),
                    }],
                }],
                move_to: Some(BoardMove {
                    table: "jobs".to_string(),
                    column: "stage".to_string(),
                }),
            })
        );
        assert_eq!(
            Block::from_json(
                r#"{"kind":"calendar","title":"Starts","items":[{"day":"2026-12-23","end":"2026-12-24","name":"Roof","detail":"Crestline","sheet":"job","key":"31"},{"day":"2026-02-30","name":"Never"}]}"#
            ),
            Some(Block::Calendar {
                title: "Starts".to_string(),
                items: vec![CalendarItem {
                    day: "2026-12-23".to_string(),
                    end: Some("2026-12-24".to_string()),
                    name: "Roof".to_string(),
                    detail: "Crestline".to_string(),
                    sheet: Some("job".to_string()),
                    key: Some("31".to_string()),
                    row: None,
                }],
            })
        );
        assert_eq!(
            Block::from_json(r#"{"kind":"text","heading":"This month","body":"Counts jobs."}"#),
            Some(Block::Text {
                heading: Some("This month".to_string()),
                body: Some("Counts jobs.".to_string()),
            })
        );
        assert_eq!(
            Block::from_json(
                r#"{"kind":"action","label":"New lead","act":"new_lead","ask":[{"name":"name","label":"Name","kind":"text","required":true},{"name":"note","label":"Note","kind":"nope"},{"name":"when","label":"When"},{"name":"stage","label":"Stage","kind":"choice","choices":["New","Won"]},{"name":"owner","label":"Owner","kind":"link"}]}"#
            ),
            Some(Block::Action {
                label: "New lead".to_string(),
                act: "new_lead".to_string(),
                email: None,
                whatsapp: None,
                ask: vec![
                    AskField {
                        name: "name".to_string(),
                        label: "Name".to_string(),
                        kind: FieldKind::Text,
                        required: true,
                        choices: Vec::new(),
                    },
                    AskField {
                        name: "note".to_string(),
                        label: "Note".to_string(),
                        kind: FieldKind::Text,
                        required: false,
                        choices: Vec::new(),
                    },
                    AskField {
                        name: "when".to_string(),
                        label: "When".to_string(),
                        kind: FieldKind::Text,
                        required: false,
                        choices: Vec::new(),
                    },
                    AskField {
                        name: "stage".to_string(),
                        label: "Stage".to_string(),
                        kind: FieldKind::Choice,
                        required: false,
                        choices: vec!["New".to_string(), "Won".to_string()],
                    },
                    AskField {
                        name: "owner".to_string(),
                        label: "Owner".to_string(),
                        kind: FieldKind::Text,
                        required: false,
                        choices: Vec::new(),
                    },
                ],
            })
        );
        assert_eq!(
            Block::from_json(r#"{"kind":"number","label":"Open","value":"8","tone":"plain"}"#),
            Some(Block::Number {
                label: "Open".to_string(),
                value: "8".to_string(),
                note: None,
                tone: None,
                opens: None,
            })
        );
    }

    #[test]
    fn a_broken_block_is_left_out_and_its_neighbours_stay() {
        let blocks = read_all(json!([
            {"kind": "number", "label": "Open", "value": "8"},
            {"kind": "number", "label": "No value"},
            "not a block",
            {"kind": "progress", "label": "Launch", "done": "three", "of": 8},
            {"kind": "rows", "title": "Missing its rows"},
            {"kind": "text"},
            {"kind": "progress", "label": "Launch", "done": 3, "of": 8}
        ]));
        assert_eq!(blocks.len(), 2);
        assert!(matches!(blocks[0], Block::Number { .. }));
        assert!(matches!(blocks[1], Block::Progress { .. }));
        assert_eq!(Block::from_json("[]"), None);
        assert_eq!(Block::from_json(r#"{"kind":"pie"}"#), None);
    }

    #[test]
    fn a_chart_leaves_out_a_series_with_a_wrong_count_or_a_non_number() {
        let block = Block::from_json(
            r#"{"kind":"chart","shape":"bar","title":"Leads","labels":["Dec 1","Dec 8"],
                "series":[{"name":"Short","values":[3]},
                          {"name":"Word","values":[3,"five"]},
                          {"name":"Good","values":[3,5]}]}"#,
        );
        match block {
            Some(Block::Chart { series, .. }) => {
                assert_eq!(series.len(), 1);
                assert_eq!(series[0].name, "Good");
            }
            other => panic!("expected a chart, got {other:?}"),
        }
        assert_eq!(
            Block::from_json(
                r#"{"kind":"chart","shape":"bar","title":"Leads","labels":["Dec 1"],"series":[{"name":"Short","values":[3,5]}]}"#
            ),
            None
        );
    }

    #[test]
    fn an_open_reads_filters_leniently() {
        let read = |opens: Value| match Block::from_value(&json!({
            "kind": "number", "label": "Unpaid", "value": "1", "opens": opens,
        })) {
            Some(Block::Number {
                opens: Some(Open::List { filters, .. }),
                ..
            }) => filters,
            other => panic!("expected an open list, got {other:?}"),
        };
        let good = read(json!({
            "list": "invoice_list", "scope": "Open",
            "filters": [
                {"column": "Due", "to": "2026-12-20"},
                {"column": "Customer", "keep": ["Crestline Roof"]},
            ],
        }));
        assert_eq!(good.len(), 2);
        assert_eq!(good[0].column, "Due");
        assert!(good[0].keep.is_empty() && good[0].from.is_none());
        assert_eq!(good[0].to.as_deref(), Some("2026-12-20"));
        assert_eq!(good[1].column, "Customer");
        assert_eq!(good[1].keep, ["Crestline Roof"]);
        assert!(good[1].from.is_none() && good[1].to.is_none());
        let filters = read(json!({
            "list": "invoice_list",
            "filters": [
                "not an object", {"keep": ["No column"]}, {"column": ""},
                {"column": "Status", "keep": ["Sent", 7, "Paid"]},
                {"column": "Amount", "from": "100", "to": "500"},
                {"column": "Due", "from": "2026-12-01"},
                {"column": "Customer", "keep": ["Crestline Roof"]},
                {"column": "Paid", "to": "2026-12-20"},
                {"column": "Invoice", "keep": ["1030"]},
                {"column": "Stage", "keep": ["Sent"]},
            ],
        }));
        assert_eq!(filters.len(), 6);
        assert_eq!(filters[0].column, "Status");
        assert_eq!(filters[0].keep, ["Sent", "Paid"]);
        assert_eq!(filters[2].from.as_deref(), Some("2026-12-01"));
        assert_eq!(filters[5].column, "Invoice");
        assert!(read(json!({"list": "tasks"})).is_empty());
        assert!(read(json!({"list": "tasks", "filters": []})).is_empty());
    }

    #[test]
    fn a_chart_reads_its_new_keys_leniently() {
        let raw = json!({
            "kind": "chart",
            "shape": "bar",
            "title": "Jobs by month",
            "format": "FM999,990",
            "stacked": true,
            "sideways": true,
            "target": {"value": 99, "label": "Ignored"},
            "colors": ["blue", "purple", null, "green"],
            "opens": {"list": "job_list"},
            "opens_each": [{"list": "ignored"}, null, null, null],
            "periods": [
                {
                    "name": "This year",
                    "labels": ["Sep", "Oct", "Nov", "Dec"],
                    "series": [
                        {"name": "Started", "values": [6, 9, 7, 11], "color": "blue"},
                        {"name": "Finished", "values": [5, 8, 8, 6], "color": "purple"}
                    ],
                    "target": {"value": 8, "label": "Goal"},
                    "opens_each": [
                        {"list": "job_list", "filters": [{"column": "Month", "keep": ["Sep"]}]},
                        null,
                        "bad",
                        null
                    ]
                },
                {
                    "name": "Bad",
                    "labels": ["Sep"],
                    "series": [{"name": "Broken", "values": ["five"]}]
                },
                {
                    "name": "Last year",
                    "labels": ["Sep", "Oct"],
                    "series": [{"name": "Started", "values": [4, 5]}]
                }
            ]
        });
        let Some(Block::Chart {
            shape,
            labels,
            series,
            target,
            colors,
            opens,
            opens_each,
            periods,
            stacked,
            sideways,
            ..
        }) = Block::from_value(&raw)
        else {
            panic!("expected a chart");
        };
        assert_eq!(shape, ChartShape::Bar);
        assert!(stacked && sideways);
        assert_eq!(periods.len(), 2);
        assert_eq!(periods[0].name, "This year");
        assert_eq!(periods[1].name, "Last year");
        assert_eq!(labels, ["Sep", "Oct", "Nov", "Dec"]);
        assert_eq!(series.len(), 2);
        assert_eq!(series[0].color, Some(ChartColor::Blue));
        assert_eq!(series[1].color, None);
        let target = target.unwrap();
        assert_eq!(target.value, Number::from(8));
        assert_eq!(target.label.as_deref(), Some("Goal"));
        assert_eq!(target.shown, "8");
        assert_eq!(
            colors,
            [Some(ChartColor::Blue), None, None, Some(ChartColor::Green)]
        );
        assert_eq!(opens, open_from(Some(&raw["opens"])));
        assert_eq!(opens_each.len(), 4);
        assert_eq!(
            opens_each[0],
            open_from(Some(&json!({
                "list": "job_list",
                "filters": [{"column": "Month", "keep": ["Sep"]}]
            })))
        );
        assert!(opens_each[1].is_none());
        assert!(opens_each[2].is_none());
        assert!(opens_each[3].is_none());
        assert_eq!(periods[0].opens_each.len(), 4);
        assert!(periods[0].opens_each[1].is_none());
        assert_eq!(periods[0].series[1].color, None);
        assert_eq!(periods[0].target.as_ref().unwrap().shown, "8");

        let short = json!({
            "kind": "chart",
            "shape": "line",
            "title": "Short",
            "labels": ["A", "B"],
            "series": [{"name": "S", "values": [1, 2]}],
            "opens_each": [{"list": "only_one"}]
        });
        let Some(Block::Chart { opens_each, .. }) = Block::from_value(&short) else {
            panic!("expected a chart");
        };
        assert!(opens_each.is_empty());
    }

    #[test]
    fn what_is_over_a_limit_is_cut() {
        let labels: Vec<String> = (0..65).map(|at| format!("L{at}")).collect();
        let series: Vec<Value> = (0..8)
            .map(|at| json!({"name": format!("S{at}"), "values": vec![at; 65]}))
            .collect();
        let chart = Block::from_value(&json!({
            "kind": "chart",
            "shape": "bar",
            "title": "Big",
            "labels": labels,
            "series": series,
        }))
        .unwrap();
        match chart {
            Block::Chart { labels, series, .. } => {
                assert_eq!(labels.len(), 60);
                assert_eq!(series.len(), 6);
                assert!(series.iter().all(|series| series.values.len() == 60));
            }
            other => panic!("expected a chart, got {other:?}"),
        }

        let rows: Vec<Value> = (0..60)
            .map(|at| json!({"name": format!("R{at}")}))
            .collect();
        match Block::from_value(&json!({"kind": "rows", "title": "Many", "rows": rows})).unwrap() {
            Block::Rows { rows, .. } => assert_eq!(rows.len(), 50),
            other => panic!("expected rows, got {other:?}"),
        }

        let cards: Vec<Value> = (0..205)
            .map(|at| json!({"name": format!("C{at}")}))
            .collect();
        let columns: Vec<Value> = (0..13)
            .map(|at| json!({"name": format!("Col{at}"), "value": "x", "cards": cards}))
            .collect();
        match Block::from_value(&json!({"kind": "board", "title": "Big", "columns": columns}))
            .unwrap()
        {
            Block::Board { columns, .. } => {
                assert_eq!(columns.len(), 12);
                assert!(columns.iter().all(|column| column.cards.len() == 200));
            }
            other => panic!("expected a board, got {other:?}"),
        }

        let items: Vec<Value> = (0..1005)
            .map(|_| json!({"day": "2026-12-23", "name": "Thing"}))
            .collect();
        match Block::from_value(&json!({"kind": "calendar", "title": "Big", "items": items}))
            .unwrap()
        {
            Block::Calendar { items, .. } => assert_eq!(items.len(), 1000),
            other => panic!("expected a calendar, got {other:?}"),
        }

        let body = "x".repeat(2100);
        match Block::from_value(&json!({"kind": "text", "body": body})).unwrap() {
            Block::Text {
                body: Some(body), ..
            } => assert_eq!(body.chars().count(), 2000),
            other => panic!("expected text, got {other:?}"),
        }

        let ask: Vec<Value> = (0..8)
            .map(|at| json!({"name": format!("n{at}"), "label": "Name"}))
            .collect();
        match Block::from_value(&json!({"kind": "action", "label": "Go", "act": "go", "ask": ask}))
            .unwrap()
        {
            Block::Action { ask, .. } => assert_eq!(ask.len(), 6),
            other => panic!("expected an action, got {other:?}"),
        }
    }

    #[test]
    fn a_timeline_block_is_read_leniently() {
        let block = Block::from_json(
            r#"{"kind":"timeline","title":"Jobs under way","bars":[
                {"name":"No start","id":"gone"},
                {"name":"Roof strip","detail":"Crestline Roof","start":"2026-12-21","end":"2026-12-18","id":31,"after":"before","sheet":"job","key":"31"},
                {"name":"Ridge caps","detail":"Crestline Roof","start":"2026-12-28","end":"2026-12-29","id":"32","after":["31","before"]}
            ]}"#,
        );
        assert_eq!(
            block,
            Some(Block::Timeline {
                title: "Jobs under way".to_string(),
                bars: vec![
                    TimelineBar {
                        name: "Roof strip".to_string(),
                        detail: "Crestline Roof".to_string(),
                        start: "2026-12-21".to_string(),
                        end: None,
                        id: Some("31".to_string()),
                        after: vec!["before".to_string()],
                        sheet: Some("job".to_string()),
                        key: Some("31".to_string()),
                    },
                    TimelineBar {
                        name: "Ridge caps".to_string(),
                        detail: "Crestline Roof".to_string(),
                        start: "2026-12-28".to_string(),
                        end: Some("2026-12-29".to_string()),
                        id: Some("32".to_string()),
                        after: vec!["31".to_string(), "before".to_string()],
                        sheet: None,
                        key: None,
                    },
                ],
            })
        );
    }

    #[test]
    fn a_chart_drops_the_links_a_person_may_not_open() {
        let mut block = Block::from_value(&json!({
            "kind": "chart",
            "shape": "bar",
            "title": "Jobs",
            "labels": ["Sep", "Oct"],
            "series": [{"name": "Jobs", "values": [1, 2]}],
            "opens": {"list": "hidden_list"},
            "opens_each": [{"list": "visible_list"}, {"list": "hidden_list"}],
            "periods": [
                {"name": "This year", "labels": ["Sep", "Oct"],
                 "series": [{"name": "Jobs", "values": [1, 2]}],
                 "opens_each": [{"list": "visible_list"}, {"list": "hidden_list"}]},
                {"name": "Last year", "labels": ["Sep"],
                 "series": [{"name": "Jobs", "values": [1]}],
                 "opens_each": [{"list": "visible_list"}]}
            ]
        }))
        .unwrap();
        block.keep_links_to(&[], &["visible_list".to_string()]);
        let Block::Chart {
            opens,
            opens_each,
            periods,
            ..
        } = block
        else {
            panic!("expected a chart");
        };
        assert!(opens.is_none());
        assert_eq!(
            opens_each[0],
            Some(Open::List {
                list: "visible_list".to_string(),
                scope: None,
                filters: Vec::new(),
            })
        );
        assert!(opens_each[1].is_none());
        assert!(periods[0].opens_each[0].is_some());
        assert!(periods[0].opens_each[1].is_none());
        assert!(periods[1].opens_each[0].is_some());
    }
}
