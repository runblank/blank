//! The moving screen shown while a business moves to Cloud.

use blank_theme::ActiveTheme;
use blank_ui::{Button, Mark, MarkKind, TextStyles, WorkingRing, WorkingRingSize, sizes};
use gpui::{
    Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, ScrollHandle, Window, div,
    prelude::*, px, relative,
};

use crate::actions::FormActivate;

/// The six steps of a move, in the order they happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovingStep {
    /// Checking that the payment arrived.
    CheckingPayment,
    /// Starting the server the business will run on.
    StartingServer,
    /// Copying the lists, pages and rules.
    CopyingData,
    /// Copying the files.
    CopyingFiles,
    /// Checking that nothing is missing.
    Checking,
    /// Opening Blank on Cloud.
    Opening,
}

impl MovingStep {
    /// Every step, in order.
    pub const ALL: [MovingStep; 6] = [
        MovingStep::CheckingPayment,
        MovingStep::StartingServer,
        MovingStep::CopyingData,
        MovingStep::CopyingFiles,
        MovingStep::Checking,
        MovingStep::Opening,
    ];

    /// Where this step sits among the six, from 0 to 5.
    pub fn index(self) -> usize {
        match self {
            MovingStep::CheckingPayment => 0,
            MovingStep::StartingServer => 1,
            MovingStep::CopyingData => 2,
            MovingStep::CopyingFiles => 3,
            MovingStep::Checking => 4,
            MovingStep::Opening => 5,
        }
    }
}

/// Why a step of the move failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovingFailure {
    /// The internet could not be reached.
    Internet,
    /// The new server was not ready in time.
    Slow,
    /// There was not enough room on the new server.
    Full,
    /// Something else went wrong.
    Other,
}

/// What the moving screen shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MovingState {
    /// The step under way now.
    pub step: MovingStep,
    /// How many files have been copied.
    pub files: u64,
    /// How many files there are in all, or 0 while that is not known yet.
    pub total_files: u64,
    /// Why the step under way stopped, when it did.
    pub failure: Option<MovingFailure>,
    /// How far the bar is filled, from 0 to 1, which never goes back.
    pub bar: f32,
}

impl Default for MovingState {
    fn default() -> Self {
        Self::new()
    }
}

impl MovingState {
    /// The screen at its first step, with the bar empty.
    pub fn new() -> Self {
        Self {
            step: MovingStep::CheckingPayment,
            files: 0,
            total_files: 0,
            failure: None,
            bar: 0.0,
        }
    }

    /// Moves to `step` with nothing failed and raises the bar if needed.
    pub fn set_step(&mut self, step: MovingStep) {
        self.step = step;
        self.failure = None;
        self.raise_bar();
    }

    /// Shows `copied` of `total` files copied and raises the bar if needed.
    pub fn set_files(&mut self, copied: u64, total: u64) {
        self.files = copied;
        self.total_files = total;
        self.raise_bar();
    }

    /// Stops the current step with `reason`.
    pub fn fail(&mut self, reason: MovingFailure) {
        self.failure = Some(reason);
    }

    /// Lets the current step go on again.
    pub fn retry(&mut self) {
        self.failure = None;
    }

    /// Raises the bar to where the state now is, never lowering it.
    fn raise_bar(&mut self) {
        let bar = moving_fraction(self.step.index(), self.files, self.total_files);
        self.bar = self.bar.max(bar);
    }
}

/// How far the bar is filled when `step` is under way and `files` of `total` are copied.
pub(crate) fn moving_fraction(step: usize, files: u64, total: u64) -> f32 {
    let step = step.min(6);
    let within = if step == MovingStep::CopyingFiles.index() {
        if total == 0 {
            0.0
        } else {
            (files as f32 / total as f32).clamp(0.0, 1.0)
        }
    } else {
        0.0
    };
    ((step as f32 + within) / 6.0).clamp(0.0, 1.0)
}

/// The words a step shows once it is done.
fn done_words(step: MovingStep) -> &'static str {
    match step {
        MovingStep::CheckingPayment => "Payment received",
        MovingStep::StartingServer => "Server ready",
        MovingStep::CopyingData => "Lists, pages and rules copied",
        MovingStep::CopyingFiles => "Files copied",
        MovingStep::Checking => "Nothing is missing",
        MovingStep::Opening => "",
    }
}

/// The words a step shows while it is under way.
fn now_words(step: MovingStep) -> &'static str {
    match step {
        MovingStep::CheckingPayment => "Checking your payment",
        MovingStep::StartingServer => "Starting the server",
        MovingStep::CopyingData => "Copying lists, pages and rules",
        MovingStep::CopyingFiles => "Copying files",
        MovingStep::Checking => "Checking that nothing is missing",
        MovingStep::Opening => "Opening Blank on Cloud",
    }
}

/// The words a step shows while it is still to come.
fn later_words(step: MovingStep) -> &'static str {
    match step {
        MovingStep::CheckingPayment => "",
        MovingStep::StartingServer => "Start the server",
        MovingStep::CopyingData => "Copy lists, pages and rules",
        MovingStep::CopyingFiles => "Copy files",
        MovingStep::Checking => "Check that nothing is missing",
        MovingStep::Opening => "Open Blank on Cloud",
    }
}

/// What the moving screen tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovingEvent {
    /// `Try again` was clicked.
    TryAgain,
    /// `Go back` was clicked.
    GoBack,
}

/// The moving screen shown while a business moves to Cloud.
pub struct MovingView {
    state: MovingState,
    scroll: ScrollHandle,
    focus_handle: FocusHandle,
    focus_placed: bool,
    try_again: FocusHandle,
    go_back: FocusHandle,
}

impl EventEmitter<MovingEvent> for MovingView {}

impl Focusable for MovingView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl MovingView {
    /// The screen at its first step.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            state: MovingState::new(),
            scroll: ScrollHandle::new(),
            focus_handle: cx.focus_handle(),
            focus_placed: false,
            try_again: cx.focus_handle().tab_stop(true),
            go_back: cx.focus_handle().tab_stop(true),
        }
    }

    /// Shows `state`.
    pub fn show(&mut self, state: MovingState, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    /// Lets the failed step go on again.
    fn retry(&mut self, cx: &mut Context<Self>) {
        self.state.retry();
        cx.emit(MovingEvent::TryAgain);
        cx.notify();
    }
}

impl Render for MovingView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.focus_placed {
            self.focus_placed = true;
            window.focus(&self.focus_handle, cx);
        }
        if self.state.failure.is_none()
            && (self.try_again.is_focused(window) || self.go_back.is_focused(window))
        {
            window.focus(&self.focus_handle, cx);
        }
        let colors = cx.theme().colors;
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(36.0))
            .px(px(26.0))
            .pb(px(12.0))
            .child(
                div()
                    .text_title()
                    .text_color(colors.ink)
                    .child("Moving to Cloud"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .max_w(px(520.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child(
                        "Keep Blank open until this is done. The copy on this computer stays as it is.",
                    ),
            );
        let bar = div().flex_none().px(px(26.0)).pb(px(10.0)).child(
            div()
                .w_full()
                .max_w(px(480.0))
                .h(px(4.0))
                .rounded(px(2.0))
                .bg(colors.fill)
                .overflow_hidden()
                .child(
                    div()
                        .h_full()
                        .w(relative(self.state.bar))
                        .rounded(px(2.0))
                        .bg(colors.main),
                ),
        );
        let done = self.state.step.index();
        let mut steps = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .max_w(px(480.0))
            .px(px(26.0))
            .py(px(6.0));
        for step in MovingStep::ALL {
            let index = step.index();
            let row = if index < done {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(34.0))
                    .child(Mark::new(MarkKind::Check).size(14.0))
                    .child(
                        div()
                            .text_body()
                            .text_color(colors.ink)
                            .child(done_words(step)),
                    )
            } else if index == done {
                let mark = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(14.0))
                    .when(self.state.failure.is_some(), |this| {
                        this.child(Mark::new(MarkKind::Fail).size(14.0))
                    })
                    .when(self.state.failure.is_none(), |this| {
                        this.text_color(colors.main)
                            .child(WorkingRing::new(WorkingRingSize::Small))
                    });
                let mut row = div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(34.0))
                    .child(mark)
                    .child(
                        div()
                            .text_strong()
                            .text_color(colors.ink)
                            .child(now_words(step)),
                    );
                if step == MovingStep::CopyingFiles && self.state.total_files > 0 {
                    row = row.child(div().text_body().text_color(colors.soft).child(format!(
                        "{} of {}",
                        self.state.files, self.state.total_files
                    )));
                }
                row
            } else {
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(10.0))
                    .h(px(34.0))
                    .child(
                        div()
                            .flex_none()
                            .size(px(14.0))
                            .rounded(px(7.0))
                            .border(px(1.5))
                            .border_color(colors.mark),
                    )
                    .child(
                        div()
                            .text_body()
                            .text_color(colors.soft)
                            .child(later_words(step)),
                    )
            };
            steps = steps.child(row);
        }
        let failure = self.state.failure.map(|reason| {
            let line = match reason {
                MovingFailure::Internet => {
                    "Check your internet connection, then try again."
                }
                MovingFailure::Slow => {
                    "Your server is taking longer than usual to start. Try again in a few minutes."
                }
                MovingFailure::Full => {
                    "Your files need more room than your server has. Write to support@runblank.com and we'll help."
                }
                MovingFailure::Other => {
                    "Try again. If it keeps happening, write to support@runblank.com."
                }
            };
            let try_focused = self.try_again.is_focused(window);
            let back_focused = self.go_back.is_focused(window);
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w_full()
                .max_w(px(480.0))
                .px(px(26.0))
                .pb(px(20.0))
                .child(
                    div()
                        .text_body()
                        .text_color(colors.ink)
                        .child(
                            "The move stopped. Your business is safe on this computer, and nothing was lost.",
                        ),
                )
                .child(
                    div()
                        .mt(px(4.0))
                        .text_body()
                        .text_color(colors.soft)
                        .child(line),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .mt(px(12.0))
                        .child(
                            div()
                                .id("moving-try-again-focus")
                                .track_focus(&self.try_again)
                                .m(px(-1.0))
                                .rounded(px(sizes::CORNER_CONTROL))
                                .border_1()
                                .border_color(if try_focused {
                                    colors.focus
                                } else {
                                    gpui::transparent_black()
                                })
                                .key_context("CloudControl")
                                .on_action(cx.listener(|this, _: &FormActivate, _, cx| {
                                    cx.stop_propagation();
                                    this.retry(cx);
                                }))
                                .on_click(cx.listener(|this, _, _, cx| this.retry(cx)))
                                .child(Button::new("moving-try-again", "Try again")),
                        )
                        .child(
                            div()
                                .id("moving-go-back-focus")
                                .track_focus(&self.go_back)
                                .m(px(-1.0))
                                .rounded(px(sizes::CORNER_CONTROL))
                                .border_1()
                                .border_color(if back_focused {
                                    colors.focus
                                } else {
                                    gpui::transparent_black()
                                })
                                .key_context("CloudControl")
                                .on_action(cx.listener(|_, _: &FormActivate, _, cx| {
                                    cx.stop_propagation();
                                    cx.emit(MovingEvent::GoBack);
                                }))
                                .on_click(
                                    cx.listener(|_, _, _, cx| cx.emit(MovingEvent::GoBack)),
                                )
                                .child(Button::new("moving-go-back", "Go back").plain()),
                        ),
                )
        });
        let mut view = div()
            .id("moving-body")
            .track_focus(&self.focus_handle)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(head)
            .child(bar)
            .child(steps);
        if let Some(failure) = failure {
            view = view.child(failure);
        }
        view
    }
}

#[cfg(test)]
mod tests {
    use super::moving_fraction;

    fn close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() < 0.000_01,
            "{actual} != {expected}"
        );
    }

    #[test]
    fn the_bar_follows_done_steps_and_files() {
        close(moving_fraction(0, 0, 0), 0.0);
        close(moving_fraction(1, 0, 0), 1.0 / 6.0);
        close(moving_fraction(3, 0, 380), 3.0 / 6.0);
        close(moving_fraction(3, 214, 380), (3.0 + 214.0 / 380.0) / 6.0);
        close(moving_fraction(3, 500, 380), 4.0 / 6.0);
        close(moving_fraction(4, 214, 380), 4.0 / 6.0);
        close(moving_fraction(6, 0, 0), 1.0);
        close(moving_fraction(9, 0, 0), 1.0);
    }
}
