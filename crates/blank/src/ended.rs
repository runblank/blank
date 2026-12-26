//! The page shown in place of the whole window when a business on Cloud has ended.

use gpui::{Context, EventEmitter, FocusHandle, Focusable};

use crate::cloud::EndedReason;
use crate::update::UpdateStatus;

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
            focus_handle: cx.focus_handle(),
        }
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
}
