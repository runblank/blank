//! A call as it stands between the messages of a chat.

use blank_protocol::whatsapp::{Call, CallKind, Said};
use blank_theme::ActiveTheme;
use blank_ui::icons;
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, HighlightStyle, StyledText, Window, div, prelude::*,
    px, svg,
};

use super::{
    Bubble, OnPressed, Pressed,
    voice::{Voice, what_was_said},
};
use crate::whatsapp::parts::{When, when::length};

/// Whether the business made the call, so that it stands at the right.
pub fn is_ours(kind: CallKind) -> bool {
    matches!(kind, CallKind::Outgoing | CallKind::NoAnswer)
}

/// The bubble of a call: what it was, its recording or voicemail, and what was said. `played`
/// is the share of the sound that was heard, while it plays. Somebody can only be called back
/// where Blank can call.
pub fn call_bubble(
    call: &Call,
    can_call: bool,
    played: Option<f32>,
    shows_words: bool,
    pressed: &OnPressed,
    cx: &App,
) -> Bubble {
    let time = When::at(call.at).time();
    let time = match &call.taken_by {
        Some(by) => format!("{by}, {time}"),
        None => time,
    };
    let sound = call.sound.clone().map(|file| {
        let play = press(pressed, Pressed::Play(file));
        Voice::new(u64::from(call.seconds), play).played(played)
    });
    let words = call.said.iter().any(|said| !said.text.is_empty());
    let words = words.then(|| {
        let lines = call.said.iter().filter(|_| shows_words).map(line_said);
        what_was_said(lines.collect(), press(pressed, Pressed::Tell), cx)
    });
    Bubble::new(call.id.clone(), is_ours(call.kind), time)
        .child(what_it_was(call, can_call, pressed, cx))
        .children(sound)
        .children(words.map(|words| words.mt(px(4.0)).mb(px(1.0))))
}

fn press(
    pressed: &OnPressed,
    what: Pressed,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + use<> {
    let pressed = pressed.clone();
    move |_, window, cx| pressed(what.clone(), window, cx)
}

/// The first line: what the call was and how long, or the way to call back.
fn what_it_was(call: &Call, can_call: bool, pressed: &OnPressed, cx: &App) -> AnyElement {
    let colors = cx.theme().colors;
    let (icon, color, name) = match call.kind {
        CallKind::Missed | CallKind::Voicemail => (icons::PHONE_MISSED, colors.bad, "Missed call"),
        CallKind::NoAnswer => (icons::PHONE_OUTGOING, colors.soft, "No answer"),
        CallKind::Outgoing => (icons::PHONE_OUTGOING, colors.soft, "Call"),
        CallKind::Incoming => (icons::PHONE_INCOMING, colors.soft, "Call"),
    };
    let lasted = matches!(call.kind, CallKind::Incoming | CallKind::Outgoing);
    let lasted = (lasted && call.seconds > 0).then(|| length(u64::from(call.seconds)));
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(
            svg()
                .data(icon)
                .flex_none()
                .size(px(15.0))
                .text_color(color),
        )
        .child(div().font_weight(FontWeight::MEDIUM).child(name))
        .children(lasted.map(|lasted| div().text_color(colors.soft).child(lasted)))
        .when(call.call_back && can_call, |this| {
            this.child(
                div()
                    .id("call-back")
                    .ml(px(14.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.wait)
                    .cursor_pointer()
                    .hover(|style| style.underline())
                    .on_click(press(pressed, Pressed::CallBack))
                    .child("Call back"),
            )
        })
        .into_any_element()
}

/// What one person said, after their name when that is known.
fn line_said(said: &Said) -> AnyElement {
    let gap = if said.by.is_empty() { "" } else { "  " };
    let strong = HighlightStyle {
        font_weight: Some(FontWeight::SEMIBOLD),
        ..HighlightStyle::default()
    };
    let words = StyledText::new(format!("{}{gap}{}", said.by, said.text));
    div()
        .mt(px(5.0))
        .max_w_full()
        .child(words.with_highlights([(0..said.by.len(), strong)]))
        .into_any_element()
}
