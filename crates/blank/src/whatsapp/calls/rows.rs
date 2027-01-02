//! The columns of the list of calls, and what stands in them.

use blank_protocol::whatsapp::{Call, CallKind};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use gpui::{AnyElement, App, Div, SharedString, WeakEntity, div, prelude::*, px, svg};

use super::list::CallList;
use crate::whatsapp::parts::{
    ColumnWidth, FilterValue, TableColumn, When, found, popup_under, popup_words, when::running,
    written_phone,
};

/// The column with the time, by which the list is ordered at first.
pub(super) const TIME: &str = "started_at";

/// How high the button "Call back" is.
const CALL_BACK: f32 = 24.0;

/// More lines than the longest reason why somebody can't be called back has.
const WHY_LINES: usize = 12;

/// The kinds of calls as the filter knows them, in the order they are offered.
const KINDS: [(&str, CallKind); 5] = [
    ("incoming", CallKind::Incoming),
    ("outgoing", CallKind::Outgoing),
    ("missed", CallKind::Missed),
    ("voicemail", CallKind::Voicemail),
    ("no_answer", CallKind::NoAnswer),
];

/// The kinds that nobody took, as the filter knows them.
pub(super) const NOT_TAKEN: [&str; 2] = ["missed", "voicemail"];

/// The columns. In a narrow room the business number goes first: most have only one.
pub(super) fn columns() -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    vec![
        TableColumn::new("person", "Name", Share(1.0)).at_least(130.0),
        TableColumn::new("phone", "Phone", Fixed(140.0)).goes(4),
        TableColumn::new("kind", "Call", Fixed(112.0)),
        TableColumn::new("number", "Number", Fixed(76.0)).goes(1),
        TableColumn::new("taken_by", "Taken by", Fixed(80.0)).goes(2),
        TableColumn::new("seconds", "Length", Fixed(58.0))
            .number()
            .goes(3),
        TableColumn::new(TIME, "Time", Fixed(166.0)).number(),
        TableColumn::new("call_back", "", Fixed(92.0))
            .at_right()
            .without_order(),
    ]
}

/// The name of a kind of call and its sign.
fn kind_shown(kind: CallKind) -> (&'static str, &'static [u8]) {
    match kind {
        CallKind::Incoming => ("Incoming", icons::PHONE_INCOMING),
        CallKind::Outgoing => ("Outgoing", icons::PHONE_OUTGOING),
        CallKind::Missed => ("Missed", icons::PHONE_MISSED),
        CallKind::Voicemail => ("Voicemail", icons::VOICEMAIL),
        CallKind::NoAnswer => ("No answer", icons::PHONE_OUTGOING),
    }
}

/// Whether nobody took the call.
fn not_taken(kind: CallKind) -> bool {
    matches!(kind, CallKind::Missed | CallKind::Voicemail)
}

/// The words for a value of the filter `key`.
pub(super) fn value_name(key: &str, value: &str) -> SharedString {
    let mut kinds = KINDS.iter().filter(|(known, _)| *known == value);
    match (key, kinds.next()) {
        ("kind", Some((_, kind))) => kind_shown(*kind).0.into(),
        _ => value.to_string().into(),
    }
}

/// Puts the values of the filter `key` in the order they are offered in, without the calls
/// that have none.
pub(super) fn put_in_order(key: &str, values: &mut Vec<FilterValue>) {
    values.retain(|value| !value.key.is_empty());
    if key == "kind" {
        let place = |value: &FilterValue| KINDS.iter().position(|(known, _)| value.key == *known);
        values.sort_by_key(place);
    }
}

/// The kind of a call with its sign, red when nobody took it.
fn kind_mark(kind: CallKind, cx: &App) -> Div {
    let colors = cx.theme().colors;
    let (name, icon) = kind_shown(kind);
    let (ink, sign) = match not_taken(kind) {
        true => (colors.bad, colors.bad),
        false => (colors.ink, colors.soft),
    };
    let sign = svg().data(icon).flex_none().size(px(14.0)).text_color(sign);
    let mark = div().flex().items_center().gap(px(8.0));
    mark.text_color(ink).child(sign).child(name)
}

impl CallList {
    /// The cells of a row, one for each of the [`columns`].
    pub(super) fn cells(&self, row: usize, list: &WeakEntity<Self>, cx: &App) -> Vec<AnyElement> {
        let Some(call) = self.rows.get(row) else {
            return Vec::new();
        };
        let soft = cx.theme().colors.soft;
        let search = self.find.read(cx).words(cx);
        let phone = call.phone.as_deref().map(written_phone).unwrap_or_default();
        // Somebody without a name is called by their phone number.
        let (name, phone) = match call.person.is_empty() {
            true => (phone, String::new()),
            false => (call.person.clone(), phone),
        };
        let length = match call.seconds {
            0 => String::new(),
            seconds => running(seconds.into()),
        };
        let quiet = |words: String| div().text_color(soft).child(words);
        let cells = [
            div()
                .truncate()
                .text_strong()
                .child(found(name, search, cx)),
            div().text_color(soft).child(found(phone, search, cx)),
            kind_mark(call.kind, cx),
            div().truncate().child(call.number.clone()),
            div()
                .truncate()
                .child(call.taken_by.clone().unwrap_or_default()),
            quiet(length),
            quiet(When::at(call.at).in_calls(When::now())),
            div()
                .flex()
                .justify_end()
                .children(self.call_back_button(row, call, list, cx)),
        ];
        cells.into_iter().map(Div::into_any_element).collect()
    }

    /// The button of a call that nobody took and nobody has called back yet.
    fn call_back_button(
        &self,
        row: usize,
        call: &Call,
        list: &WeakEntity<Self>,
        cx: &App,
    ) -> Option<Div> {
        let pressed = list.clone();
        let button = Button::new(("call-back", row), "Call back")
            .plain()
            .low(CALL_BACK)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                pressed.update(cx, |list, cx| list.call_back(row, cx)).ok();
            });
        let kept = self.kept.as_ref().filter(|(about, _)| *about == call.id);
        let why = kept.map(|(_, why)| {
            let list = list.clone();
            // A cell keeps its words in one line.
            let words = popup_words(cx).whitespace_normal().line_clamp(WHY_LINES);
            let why = words.child(why.clone());
            let why = why.on_mouse_down_out(move |_, _, cx| {
                list.update(cx, |list, cx| list.dismiss(cx)).ok();
            });
            popup_under(CALL_BACK, why)
        });
        call.call_back
            .then(|| div().relative().child(button).children(why))
    }
}
