//! The columns of the list of templates, and what stands in them.

use blank_protocol::whatsapp::{Quality, TemplateLine, TemplateState};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{AnyElement, App, Div, FontWeight, SharedString, div, prelude::*, px};

use super::list::TemplateList;
use crate::whatsapp::{
    parts::{
        ColumnWidth, StateMark, StateTone, TableColumn, Tick, When, amount::count, found, tick_box,
    },
    template_form::draft::behind_no_name,
};

/// The columns. With a side panel beside the list there is only room for some, and in a narrow
/// room the message goes first.
pub(super) fn columns(beside: bool) -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    let edited = TableColumn::new("edited_at", "Last edited", Fixed(88.0)).number();
    let edited = edited.goes(5);
    let category = TableColumn::new("category", "Category", Fixed(88.0)).goes(4);
    let language = TableColumn::new("language", "Language", Fixed(58.0)).goes(6);
    if beside {
        return vec![
            TableColumn::new("name", "Template name", Share(1.0)).at_least(150.0),
            category,
            language,
            TableColumn::new("state", "Status", Fixed(86.0)).goes(7),
            edited,
        ];
    }
    vec![
        TableColumn::new("name", "Template name", Fixed(250.0)),
        TableColumn::new("text", "Message", Share(1.0))
            .at_least(120.0)
            .goes(1),
        category,
        language,
        TableColumn::new("state", "Status", Fixed(164.0)),
        TableColumn::new("delivered", "Delivered", Fixed(62.0))
            .number()
            .goes(3),
        TableColumn::new("read", "Read", Fixed(42.0))
            .number()
            .goes(2),
        edited,
    ]
}

/// How a template stands, as a mark.
pub(super) fn state_mark(state: TemplateState) -> StateMark {
    let tone = match state {
        TemplateState::Active => StateTone::Good,
        TemplateState::InReview => StateTone::Waits,
        TemplateState::Paused => StateTone::Attention,
        TemplateState::Rejected | TemplateState::Disabled => StateTone::Bad,
        TemplateState::Draft | TemplateState::Archived => StateTone::Still,
    };
    StateMark::new(tone, state_name(state))
}

/// What a template is called on screen. A draft that nobody gave a name has one by the rules
/// for names, and here it stands like other drafts without one.
pub(super) fn shown_name(name: &str, state: TemplateState) -> String {
    match behind_no_name(name).filter(|_| state == TemplateState::Draft) {
        Some("") => "No name".to_string(),
        Some(number) => format!("No name {number}"),
        None => name.to_string(),
    }
}

/// The word for how a template stands.
pub(super) fn state_name(state: TemplateState) -> &'static str {
    match state {
        TemplateState::Draft => "Draft",
        TemplateState::InReview => "In review",
        TemplateState::Active => "Active",
        TemplateState::Paused => "Paused",
        TemplateState::Disabled => "Disabled",
        TemplateState::Rejected => "Rejected",
        TemplateState::Archived => "Archived",
    }
}

/// How good Meta finds an active template. Meta says nothing about the others.
pub(super) fn quality_name(state: TemplateState, quality: Option<Quality>) -> Option<&'static str> {
    let active = state == TemplateState::Active;
    active.then_some(match quality {
        Some(Quality::High) => "High quality",
        Some(Quality::Medium) => "Medium quality",
        Some(Quality::Low) => "Low quality",
        None => "Quality pending",
    })
}

/// A part of a whole in percent, such as `45%`.
pub fn percent(part: u64, whole: u64) -> String {
    let whole = whole.max(1);
    format!("{}%", (part * 100 + whole / 2) / whole)
}

impl TemplateList {
    /// The cells of a row, one for each of the [`columns`].
    pub(super) fn cells(&self, row: usize, cx: &App) -> Vec<AnyElement> {
        let Some(line) = self.rows.get(row) else {
            return Vec::new();
        };
        let search = self.find.read(cx).words(cx);
        let soft = cx.theme().colors.soft;
        let quiet = move |words: String| div().text_color(soft).child(words);
        let tick = self.picking.as_ref().map(|_| match self.tick(row) {
            // A template that can't be picked looks like the others.
            Tick::Off => tick_box(Tick::Empty, cx),
            tick => tick_box(tick, cx),
        });
        let name = div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .font_weight(FontWeight(550.0))
            .children(tick.map(|tick| tick.mt(px(3.0))))
            .child(div().min_w_0().truncate().child(found(
                shown_name(&line.name, line.state),
                search,
                cx,
            )));
        let edited = quiet(When::at(line.edited_at).date());
        let category = div().child(line.category.name());
        let language = div().child(SharedString::from(line.language.clone()));
        let cells = if self.beside.is_some() {
            vec![name, category, language, state(line, false, cx), edited]
        } else {
            let text = div().truncate().text_color(soft);
            let text = text.child(found(in_one_line(&line.text), search, cx));
            let went_out = line.delivered > 0;
            let number = |words: String| if went_out { words } else { String::new() };
            vec![
                name,
                text,
                category,
                language,
                state(line, true, cx),
                div().child(number(count(line.delivered))),
                quiet(number(percent(line.read, line.delivered))),
                edited,
            ]
        };
        cells.into_iter().map(Div::into_any_element).collect()
    }
}

fn state(line: &TemplateLine, with_quality: bool, cx: &App) -> Div {
    let quality = quality_name(line.state, line.quality).filter(|_| with_quality);
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(state_mark(line.state))
        .children(quality.map(|words| {
            div()
                .text_meta()
                .text_color(cx.theme().colors.soft)
                .child(words)
        }))
}

/// A message without its line breaks and the signs for bold words.
fn in_one_line(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ").replace('*', "")
}
