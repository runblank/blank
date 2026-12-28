//! The connect screen for the person's own mailbox.

use blank_protocol::{MailStanding, Mailbox};
use blank_theme::ActiveTheme;
use blank_ui::{TextInput, TextStyles};
use gpui::{Context, Entity, Focusable, IntoElement, Render, Window, div, prelude::*, px};

use crate::store::Store;

/// The screen that connects a Gmail or Outlook mailbox.
pub struct MailConnectView {
    /// The workspace's store, when the window has one.
    store: Option<Entity<Store>>,
    /// The email address field, made when the window first draws the screen.
    address: Option<Entity<TextInput>>,
    /// The app password field, made with the address field.
    password: Option<Entity<TextInput>>,
    /// An address to put in the field once it is made.
    prefill_address: Option<String>,
    /// The mailbox as last shown, so an edit is not overwritten by a second showing.
    shown_mailbox: Option<Mailbox>,
    /// Whether the email field has taken the keyboard on this showing.
    focus_placed: bool,
}

impl MailConnectView {
    /// A connect screen that shows nothing yet.
    pub fn new(_cx: &mut Context<Self>) -> Self {
        Self {
            store: None,
            address: None,
            password: None,
            prefill_address: None,
            shown_mailbox: None,
            focus_placed: false,
        }
    }

    /// Hands the view the workspace's store, so it can connect the mailbox.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store);
            cx.notify();
        }
    }

    /// Shows how the mailbox stands. A refused mailbox puts its address in the field.
    pub fn show(&mut self, mailbox: Mailbox, cx: &mut Context<Self>) {
        if self.shown_mailbox.as_ref() == Some(&mailbox) {
            return;
        }
        self.shown_mailbox = Some(mailbox.clone());
        if let Mailbox::Connected {
            address,
            standing: MailStanding::Refused,
            ..
        } = &mailbox
        {
            if let Some(input) = &self.address {
                input.update(cx, |input, cx| input.set_text(address.clone(), cx));
            } else {
                self.prefill_address = Some(address.clone());
            }
        }
        cx.notify();
    }

    /// Makes the two fields the first time the screen is drawn.
    fn ensure_inputs(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextInput>, Entity<TextInput>) {
        if self.address.is_none() {
            let address =
                cx.new(|cx| TextInput::new(window, cx).with_placeholder("you@example.com"));
            if let Some(prefill) = self.prefill_address.take() {
                address.update(cx, |input, cx| input.set_text(prefill, cx));
            }
            let password = cx.new(|cx| TextInput::new(window, cx).with_hidden());
            self.address = Some(address);
            self.password = Some(password);
        }
        (
            self.address.clone().expect("the address field was made"),
            self.password.clone().expect("the password field was made"),
        )
    }
}

impl Render for MailConnectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let (address, _password) = self.ensure_inputs(window, cx);
        if !self.focus_placed {
            self.focus_placed = true;
            let handle = address.focus_handle(cx);
            window.focus(&handle, cx);
        }
        div()
            .id("mail-connect")
            .size_full()
            .flex()
            .flex_col()
            .pt(px(16.0))
            .px(px(26.0))
            .pb(px(24.0))
            .overflow_y_scroll()
            .child(
                div()
                    .flex_none()
                    .text_title()
                    .text_color(colors.ink)
                    .child("Connect your email"),
            )
            .child(
                div()
                    .flex_none()
                    .mt(px(4.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child("Only you can see your email."),
            )
    }
}
