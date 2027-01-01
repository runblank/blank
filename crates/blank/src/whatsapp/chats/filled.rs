//! What somebody filled in: an address, or the questions of a flow.

use blank_theme::ActiveTheme;
use blank_whatsapp::{Answered, FlowAnswers};
use gpui::{AnyElement, App, FontWeight, SharedString, Window, div, prelude::*, px};

use super::{
    Around,
    pieces::{answers, picture},
    said::{Pressed, heading},
};
use crate::{cloud_time::LocalDay, whatsapp::parts::when::date_span};

/// An address, line by line: what it is and what somebody wrote.
pub fn address(lines: &[(String, String)], window: &Window, cx: &App) -> AnyElement {
    let lines = lines
        .iter()
        .map(|(asked, answer)| {
            let answer = div().child(SharedString::from(answer.clone()));
            (asked.clone().into(), answer.into_any_element())
        })
        .collect();
    answers(lines, window, cx).into_any_element()
}

/// A day written like 2027-01-31 in the words of the screens. Anything else stays as it is.
fn written_day(day: &str) -> String {
    let mut parts = day.split('-');
    let mut next = || parts.next().and_then(|part| part.parse::<u16>().ok());
    match (next(), next(), next()) {
        (Some(year), Some(month @ 1..=12), Some(number @ 1..=31)) => {
            let day = LocalDay {
                year: i32::from(year),
                month: month as u8,
                day: number as u8,
            };
            date_span(day, day)
        }
        _ => day.to_string(),
    }
}

/// What somebody filled in in a flow: its name and every question with its answer.
pub fn filled_in(
    filled: &FlowAnswers,
    around: &Around,
    window: &Window,
    cx: &App,
) -> Vec<AnyElement> {
    let lines = filled
        .answers
        .iter()
        .map(|line| {
            let answer = match &line.answer {
                Answered::Files(files) => {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(5.0))
                        .children(files.iter().map(|file| {
                            picture((around.picture)(file), 52.0, 40.0, cx)
                                .my_0()
                                .rounded(px(4.0))
                        }))
                }
                Answered::Text(text) => div().child(SharedString::from(text.clone())),
                Answered::Day(day) => div().child(written_day(day)),
                Answered::Choices(chosen) => div().child(chosen.join(", ")),
                Answered::Yes(yes) => div().child(if *yes { "Yes" } else { "No" }),
            };
            (line.ask.clone().into(), answer.into_any_element())
        })
        .collect();
    let mut pieces: Vec<AnyElement> = heading(&filled.flow).into_iter().collect();
    pieces.push(answers(lines, window, cx).into_any_element());
    pieces
}

/// What stands beside the time of such a message: the list it was added to, which a press
/// opens at its row.
pub fn added_to(filled: &FlowAnswers, around: &Around, cx: &App) -> AnyElement {
    let Some(list) = &filled.saved_in else {
        return div().into_any_element();
    };
    let (pressed, added) = (around.pressed.clone(), filled.clone());
    div()
        .id("added-to")
        .min_w_0()
        .truncate()
        .text_size(px(12.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().colors.wait)
        .hover(|link| link.underline())
        .cursor_pointer()
        .on_click(move |_, window, cx| {
            pressed(Pressed::OpenRow(added.clone()), window, cx);
        })
        .child(format!("Added to {list}"))
        .into_any_element()
}
