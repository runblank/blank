//! The columns of the list of calls, and what stands in them.

use blank_protocol::whatsapp::CallKind;
use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons};
use gpui::{AnyElement, App, Div, div, prelude::*, px, svg};

use super::list::CallList;
use crate::whatsapp::parts::{ColumnWidth, TableColumn, When, when::running, written_phone};

/// The column with the time, by which the list is ordered at first.
pub(super) const TIME: &str = "started_at";

pub(super) fn columns() -> Vec<TableColumn> {
    use ColumnWidth::{Fixed, Share};
    vec![
        TableColumn::new("person", "Name", Share(1.0)),
        TableColumn::new("phone", "Phone", Fixed(140.0)),
        TableColumn::new("kind", "Call", Fixed(112.0)),
        TableColumn::new("number", "Number", Fixed(76.0)),
        TableColumn::new("taken_by", "Taken by", Fixed(80.0)),
        TableColumn::new("seconds", "Length", Fixed(58.0)).number(),
        TableColumn::new(TIME, "Time", Fixed(166.0)).number(),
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
    pub(super) fn cells(&self, row: usize, cx: &App) -> Vec<AnyElement> {
        let Some(call) = self.rows.get(row) else {
            return Vec::new();
        };
        let soft = cx.theme().colors.soft;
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
            div().truncate().text_strong().child(name),
            quiet(phone),
            kind_mark(call.kind, cx),
            div().truncate().child(call.number.clone()),
            div()
                .truncate()
                .child(call.taken_by.clone().unwrap_or_default()),
            quiet(length),
            quiet(When::at(call.at).in_calls(When::now())),
        ];
        cells.into_iter().map(Div::into_any_element).collect()
    }
}
