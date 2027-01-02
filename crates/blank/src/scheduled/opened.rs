//! What is drawn of the action that is opened, without its buttons.

use blank_protocol::{AskedWords, Progress, ScheduledAction, ScheduledRow, ScheduledState};
use blank_theme::ActiveTheme;
use blank_ui::{ProgressLine, RunningRing, TextStyles, sizes::CORNER_CONTROL};
use gpui::{App, Div, SharedString, div, prelude::*, px};

use crate::{
    action_time::{ActionClock, late},
    list_choices::grouped,
    proof_view::{proof_body, quote_block},
};

/// How wide a bar, and a reason or a table, gets at most.
const BAR_WIDTH: f32 = 420.0;
const WIDTH: f32 = 620.0;

/// How far an action is, while it runs.
fn progress(row: &ScheduledRow) -> Option<&Progress> {
    let runs = row.state == ScheduledState::Running;
    row.progress.as_ref().filter(|_| runs)
}

/// How far a running action is: `212 of 340 jobs`.
pub fn progress_words(row: &ScheduledRow) -> Option<String> {
    let progress = progress(row)?;
    let (done, of) = (grouped(progress.done.into()), grouped(progress.of.into()));
    Some(format!("{done} of {of} {}", progress.what))
}

/// The bar under those words.
pub fn progress_line(row: &ScheduledRow, id: &'static str) -> Option<ProgressLine> {
    let progress = progress(row)?;
    let share = f64::from(progress.done) / f64::from(progress.of.max(1));
    let id = (id, row.id.unsigned_abs());
    Some(ProgressLine::new(share as f32).id(id).on_line())
}

/// Since when an action runs: `Running since 11:30 am`.
pub fn running_since(row: &ScheduledRow, clock: &ActionClock) -> String {
    match clock.day(row.at) == clock.today() {
        true => format!("Running since {}", clock.time(row.at)),
        false => format!("Running since {}", clock.in_sentence(row.at)),
    }
}

/// The line that says when something happens, with quiet words behind it.
pub fn time_line(words: impl Into<SharedString>, quiet: Option<String>, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(10.0))
        .gap_y(px(2.0))
        .text_color(colors.ink)
        .child(words.into())
        .children(quiet.map(|words| div().text_color(colors.soft).child(words)))
}

/// Why an action couldn't be done, in a red box.
pub fn why_box(why: &str, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .mt(px(10.0))
        .max_w(px(WIDTH))
        .px(px(11.0))
        .py(px(8.0))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(colors.bad_line)
        .bg(colors.bad_fill)
        .text_body()
        .text_color(colors.ink)
        .child(why.to_string())
}

/// What stands between the name and the buttons: when, how far, and why not.
pub fn how_it_stands(row: &ScheduledRow, why: Option<&str>, clock: &ActionClock, cx: &App) -> Div {
    let (words, quiet) = match row.state {
        ScheduledState::Scheduled => (clock.in_full(row.at), clock.until(row.at)),
        ScheduledState::Running => (running_since(row, clock), None),
        ScheduledState::Completed => (
            format!("Completed {}", clock.in_sentence(row.at)),
            row.late.map(late),
        ),
        ScheduledState::Failed => (format!("Failed {}", clock.in_sentence(row.at)), None),
    };
    let line = time_line(words, quiet, cx);
    let line = line.mt(px(3.0)).text_size(px(15.0)).line_height(px(21.0));
    let far = progress_words(row).map(|words| {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .mt(px(10.0))
            .text_body()
            .text_color(cx.theme().colors.soft)
            .child(RunningRing::new(13.0))
            .child(words)
    });
    let bar = progress_line(row, "opened-bar")
        .map(|bar| div().mt(px(8.0)).max_w(px(BAR_WIDTH)).child(bar));
    div()
        .child(line)
        .children(far)
        .children(bar)
        .children(why.map(|why| why_box(why, cx)))
}

/// What stands under the buttons: what was asked for, and what it changes.
pub fn what_it_does(action: &ScheduledAction, clock: &ActionClock, cx: &App) -> Div {
    let proof = action.proof.as_ref();
    let quote = match (&action.asked, proof) {
        (Some(asked), _) => {
            let words = format!("\u{201c}{}\u{201d}", asked.words.trim());
            let under = asked_line(asked, action.approved_at, clock);
            Some(quote_block(Some(div().child(words)), Some(under), cx))
        }
        (None, Some(proof)) => crate::proof_view::proof_quote(proof, cx),
        (None, None) => None,
    };
    let line = quote
        .is_none()
        .then(|| div().border_t_1().border_color(cx.theme().colors.line));
    let body = proof.and_then(|proof| proof_body(proof, true, cx));
    let plan = (body.is_none() && !action.plan.trim().is_empty()).then(|| {
        div()
            .mt(px(16.0))
            .text_body()
            .text_color(cx.theme().colors.ink)
            .child(action.plan.clone())
    });
    div()
        .children(quote)
        .children(line)
        .children(body)
        .children(plan)
}

/// Who asked for it and when, and when it was approved.
fn asked_line(asked: &AskedWords, approved: Option<i64>, clock: &ActionClock) -> String {
    let at = clock.in_sentence(asked.at);
    let approved = approved.map(|approved| clock.in_sentence_after(asked.at, approved));
    match (&asked.by, approved) {
        (None, Some(approved)) => format!("You asked {at} and approved it {approved}."),
        (None, None) => format!("You asked {at}."),
        (Some(by), Some(approved)) => format!("{by} asked {at}. You approved it {approved}."),
        (Some(by), None) => format!("{by} asked {at}."),
    }
}
