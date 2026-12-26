//! The page shown in place of the whole window when a business on Cloud has ended.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, WorkingRing, WorkingRingSize};
use gpui::{
    Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, div, prelude::*, px,
};

use crate::cloud::EndedReason;
use crate::restore::{CopyDisplay, CopyProblem, downloading_words};
use crate::update::{UpdatePhase, UpdateStatus};

/// What the ended page tells the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndedEvent {
    /// `Use Blank on this computer` was clicked.
    UseOnThisComputer,
    /// `Sign in with another account` was clicked.
    SignInAnother,
    /// `Check for updates` was clicked.
    CheckForUpdates,
    /// `Restart` was clicked.
    Restart,
    /// The extra button left for the owner's page was clicked.
    Extra,
    /// `Open it on this computer` was clicked.
    OpenOnComputer,
    /// `Download a copy` was clicked.
    DownloadCopy,
    /// `Cancel` under a download was clicked.
    CancelCopy,
}

/// A line of words and a button another part of the app may put on the ended page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedExtra {
    /// The line shown above the button.
    pub line: String,
    /// The button's label.
    pub button: String,
}

/// The page in place of the whole window when a Cloud workspace cannot be opened again.
pub struct EndedView {
    reason: EndedReason,
    update: UpdateStatus,
    extra: Option<EndedExtra>,
    copy: CopyDisplay,
    focus_handle: FocusHandle,
}

impl EventEmitter<EndedEvent> for EndedView {}

impl Focusable for EndedView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EndedView {
    /// The page for `reason`, with nothing under way about an update.
    pub fn new(reason: EndedReason, cx: &mut Context<Self>) -> Self {
        Self {
            reason,
            update: UpdateStatus::default(),
            extra: None,
            copy: CopyDisplay::Idle,
            focus_handle: cx.focus_handle(),
        }
    }

    /// Shows how fetching or opening a copy on this computer stands.
    pub fn set_copy(&mut self, copy: CopyDisplay, cx: &mut Context<Self>) {
        if self.copy != copy {
            self.copy = copy;
            cx.notify();
        }
    }

    /// How fetching or opening a copy on this computer stands.
    pub fn copy_state(&self) -> &CopyDisplay {
        &self.copy
    }

    /// Shows `reason` on the page.
    pub fn show(&mut self, reason: EndedReason, cx: &mut Context<Self>) {
        self.reason = reason;
        cx.notify();
    }

    /// Why the page is shown.
    pub fn reason(&self) -> EndedReason {
        self.reason
    }

    /// Shows how updating stands on the page.
    pub fn set_update(&mut self, update: UpdateStatus, cx: &mut Context<Self>) {
        if self.update != update {
            self.update = update;
            cx.notify();
        }
    }

    /// Puts `extra` line and button on the page, or removes them with `None`.
    pub fn set_extra(&mut self, extra: Option<EndedExtra>, cx: &mut Context<Self>) {
        self.extra = extra;
        cx.notify();
    }

    /// One button that tells the window what was clicked.
    pub fn button(
        id: &'static str,
        label: &'static str,
        plain: bool,
        event: EndedEvent,
        cx: &mut Context<Self>,
    ) -> Button {
        let button = Button::new(id, label);
        let button = if plain { button.plain() } else { button };
        button.on_click(cx.listener(move |_, _, _, cx| cx.emit(event)))
    }

    /// The words for how updating stands, and the button that goes with them.
    pub fn update_words(&self) -> (Option<String>, Option<(&'static str, &'static str)>) {
        match &self.update.phase {
            UpdatePhase::NotInstalled => (None, None),
            UpdatePhase::NotWritable => (
                Some(if cfg!(target_os = "macos") {
                    "Move Blank to the Applications folder to get updates.".to_string()
                } else {
                    "Move Blank to a folder you can write to, to get updates.".to_string()
                }),
                None,
            ),
            UpdatePhase::Idle => (None, Some(("ended-check-updates", "Check for updates"))),
            UpdatePhase::Checking => (Some("Checking for updates…".to_string()), None),
            UpdatePhase::UpToDate => (
                Some("Blank is up to date.".to_string()),
                Some(("ended-check-updates", "Check for updates")),
            ),
            UpdatePhase::Downloading { version } => {
                (Some(format!("Downloading Blank {version}…")), None)
            }
            UpdatePhase::Ready { version } => (
                Some(format!("Blank {version} is ready.")),
                Some(("ended-restart", "Restart")),
            ),
            UpdatePhase::CheckUnreachable => (
                Some(
                    "Blank could not check for updates. Check your internet connection and try again."
                        .to_string(),
                ),
                Some(("ended-check-updates", "Check for updates")),
            ),
            UpdatePhase::CheckFailed => (
                Some("Blank could not check for updates. Try again later.".to_string()),
                Some(("ended-check-updates", "Check for updates")),
            ),
        }
    }
}

impl Render for EndedView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let (title, text) = match self.reason {
            EndedReason::NoSeat => (
                "You no longer have a seat here.",
                "The owner of this workspace can invite you again in Settings.",
            ),
            EndedReason::ClosedTeammate => (
                "This workspace is closed.",
                "Its Cloud plan has ended. Ask the owner if you still need something from it.",
            ),
            EndedReason::ClosedOwner => (
                "Your Cloud plan has ended.",
                "Your data is kept for 90 days after the last day. You can go on with it on this computer for free.",
            ),
            EndedReason::OtherVersion => (
                "Update Blank to go on.",
                "This workspace runs on a newer version of Blank.",
            ),
        };
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .pt(px(36.0))
            .px(px(26.0))
            .pb(px(12.0))
            .child(div().text_title().text_color(colors.ink).child(title))
            .child(
                div()
                    .mt(px(4.0))
                    .max_w(px(520.0))
                    .text_body()
                    .text_color(colors.soft)
                    .child(text),
            );
        let use_computer = |cx: &mut Context<Self>| {
            Self::button(
                "ended-use-computer",
                "Use Blank on this computer",
                false,
                EndedEvent::UseOnThisComputer,
                cx,
            )
        };
        let mut body = div()
            .flex()
            .flex_col()
            .items_start()
            .px(px(26.0))
            .pb(px(20.0));
        match self.reason {
            EndedReason::NoSeat | EndedReason::ClosedTeammate => {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(use_computer(cx))
                        .child(Self::button(
                            "ended-sign-in-another",
                            "Sign in with another account",
                            true,
                            EndedEvent::SignInAnother,
                            cx,
                        )),
                );
            }
            EndedReason::ClosedOwner => {
                let both = |cx: &mut Context<Self>| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(Self::button(
                            "ended-open-computer",
                            "Open it on this computer",
                            false,
                            EndedEvent::OpenOnComputer,
                            cx,
                        ))
                        .child(Self::button(
                            "ended-download-copy",
                            "Download a copy",
                            true,
                            EndedEvent::DownloadCopy,
                            cx,
                        ))
                };
                match &self.copy {
                    CopyDisplay::Idle => body = body.child(both(cx)),
                    CopyDisplay::Loading { done, total } => {
                        body = body.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(WorkingRing::new(WorkingRingSize::Small))
                                .child(
                                    div()
                                        .text_body()
                                        .text_color(colors.ink)
                                        .child(downloading_words(*done, *total)),
                                )
                                .child(Self::button(
                                    "ended-cancel-copy",
                                    "Cancel",
                                    true,
                                    EndedEvent::CancelCopy,
                                    cx,
                                )),
                        );
                    }
                    CopyDisplay::Opening => {
                        body = body.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.0))
                                .child(WorkingRing::new(WorkingRingSize::Small))
                                .child(
                                    div()
                                        .text_body()
                                        .text_color(colors.ink)
                                        .child("Opening it on this computer."),
                                ),
                        );
                    }
                    CopyDisplay::Saved => {
                        body = body
                            .child(
                                div()
                                    .text_body()
                                    .text_color(colors.ink)
                                    .child("Saved in Downloads."),
                            )
                            .child(div().mt(px(12.0)).child(both(cx)));
                    }
                    CopyDisplay::Problem(problem) => {
                        body = body.child(
                            div()
                                .max_w(px(520.0))
                                .text_body()
                                .text_color(colors.ink)
                                .child(problem.words()),
                        );
                        match problem {
                            CopyProblem::Newer => {
                                let (words, action) = self.update_words();
                                if let Some(words) = words {
                                    body = body.child(
                                        div()
                                            .mt(px(8.0))
                                            .max_w(px(520.0))
                                            .text_body()
                                            .text_color(colors.soft)
                                            .child(words),
                                    );
                                }
                                if let Some((id, label)) = action {
                                    let event = if id == "ended-restart" {
                                        EndedEvent::Restart
                                    } else {
                                        EndedEvent::CheckForUpdates
                                    };
                                    let button = Self::button(id, label, false, event, cx)
                                        .disabled(
                                            event == EndedEvent::Restart && self.update.restarting,
                                        );
                                    body = body.child(div().mt(px(16.0)).child(button));
                                }
                            }
                            CopyProblem::NoCopy => {
                                body = body.child(div().mt(px(16.0)).child(Self::button(
                                    "ended-use-computer",
                                    "Use Blank on this computer",
                                    true,
                                    EndedEvent::UseOnThisComputer,
                                    cx,
                                )));
                            }
                            _ => {
                                body = body.child(div().mt(px(16.0)).child(both(cx)));
                            }
                        }
                    }
                }
                let mut extra = div()
                    .id("ended-extra")
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .mt(px(16.0));
                if let Some(room) = &self.extra {
                    extra = extra.child(
                        div()
                            .max_w(px(520.0))
                            .text_body()
                            .text_color(colors.soft)
                            .child(room.line.clone()),
                    );
                    let label = room.button.clone();
                    extra = extra.child(
                        Button::new("ended-extra-button", label)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(EndedEvent::Extra))),
                    );
                }
                body = body.child(extra);
            }
            EndedReason::OtherVersion => {
                let (words, action) = self.update_words();
                if let Some(words) = words {
                    body = body.child(
                        div()
                            .max_w(px(520.0))
                            .text_body()
                            .text_color(colors.soft)
                            .child(words),
                    );
                }
                if let Some((id, label)) = action {
                    let event = if id == "ended-restart" {
                        EndedEvent::Restart
                    } else {
                        EndedEvent::CheckForUpdates
                    };
                    let button = Self::button(id, label, false, event, cx)
                        .disabled(event == EndedEvent::Restart && self.update.restarting);
                    body = body.child(div().mt(px(16.0)).child(button));
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(head)
            .child(body)
    }
}
