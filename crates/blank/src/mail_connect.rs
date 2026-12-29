//! The connect screen for the person's own mailbox.

use std::{sync::mpsc, time::Duration};

use blank_client::{Catcher, GiveUp, open_in_browser};
use blank_protocol::{
    GmailConnect, MailConnect, MailConnectFailure, MailKind, MailStanding, Mailbox, OutlookBegin,
    OutlookFinish,
};
use blank_theme::{ActiveTheme, ThemeColors};
use blank_ui::motion::Appear;
use blank_ui::sizes::{CONTROL_HEIGHT, CORNER_CONTAINER, CORNER_CONTROL};
use blank_ui::{Button, TextInput, TextInputEvent, TextStyles};
use gpui::{
    BoxShadow, Context, Div, Entity, Focusable, IntoElement, Render, Window, div, prelude::*, px,
};

use crate::{mail_logo::mail_logo, mail_write::valid_address, store::Store};

/// Where Gmail explains how to get an app password.
const HELP_URL: &str = "https://support.google.com/accounts/answer/185833";

/// What the browser shows when the way back was caught.
const BACK_WORDS: &str = "You can go back to Blank.";

/// The width of one connect card.
const CARD_WIDTH: f32 = 392.0;

/// How many letters Google's app passwords have, spaces aside.
const APP_PASSWORD_LETTERS: usize = 16;

/// The size of the service's logo at the top of a card.
const LOGO_SIZE: f32 = 28.0;

/// Which connect is under way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Working {
    None,
    Gmail,
    Outlook,
}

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
    /// Which connect is under way.
    working: Working,
    /// Tells one connect attempt from an earlier one.
    attempt: u64,
    /// Ends the Outlook catcher's wait when the attempt is cancelled.
    outlook_cancel: Option<GiveUp>,
    /// What the Gmail card says under its button when something is wrong.
    gmail_failure: Option<&'static str>,
    /// Why the last Outlook connect did not work.
    outlook_failure: Option<MailConnectFailure>,
    /// Whether the email field has taken the keyboard on this showing.
    focus_placed: bool,
}

impl Drop for MailConnectView {
    fn drop(&mut self) {
        if let Some(give_up) = self.outlook_cancel.take() {
            give_up.give_up();
        }
    }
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
            working: Working::None,
            attempt: 0,
            outlook_cancel: None,
            gmail_failure: None,
            outlook_failure: None,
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
            let password = cx.new(|cx| {
                TextInput::new(window, cx)
                    .with_placeholder("16 letters")
                    .with_hidden()
            });
            for input in [&address, &password] {
                cx.subscribe(input, Self::field_event).detach();
            }
            self.address = Some(address);
            self.password = Some(password);
        }
        (
            self.address.clone().expect("the address field was made"),
            self.password.clone().expect("the password field was made"),
        )
    }

    /// Clears what was wrong once a field changes, and connects when Enter is pressed.
    fn field_event(
        &mut self,
        input: Entity<TextInput>,
        event: &TextInputEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextInputEvent::Changed => {
                // The password empties itself after each try, and that must not hide why.
                if !input.read(cx).text().is_empty() {
                    self.gmail_failure = None;
                }
                cx.notify();
            }
            TextInputEvent::Submitted(_) => self.connect_gmail(cx),
        }
    }

    /// Checks the two fields, sends them to the server and forgets the password.
    fn connect_gmail(&mut self, cx: &mut Context<Self>) {
        if self.working != Working::None {
            return;
        }
        let (Some(address_input), Some(password_input)) = (&self.address, &self.password) else {
            return;
        };
        let address = address_input.read(cx).text().trim().to_string();
        let password = password_input.read(cx).text().to_string();
        if address.is_empty() || password.trim().is_empty() {
            return;
        }
        if let Some(line) = gmail_form_problem(&address, &password) {
            self.gmail_failure = Some(line);
            cx.notify();
            return;
        }
        self.gmail_failure = None;
        let Some(store) = self.store.clone() else {
            self.gmail_failure = Some(gmail_failure_line(MailConnectFailure::Other));
            cx.notify();
            return;
        };
        let asked = store
            .read(cx)
            .mail_connect_gmail(GmailConnect { address, password }, cx);
        password_input.update(cx, |input, cx| input.clear(cx));
        let Some(asked) = asked else {
            self.gmail_failure = Some(gmail_failure_line(MailConnectFailure::Other));
            cx.notify();
            return;
        };
        self.working = Working::Gmail;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |view, cx| {
                view.working = Working::None;
                match result {
                    Ok(MailConnect::Connected { mailbox }) => {
                        if let Some(store) = &view.store {
                            store.update(cx, |store, cx| store.mail_changed(mailbox, cx));
                        }
                    }
                    Ok(MailConnect::Failed { why }) => {
                        view.gmail_failure = Some(gmail_failure_line(why))
                    }
                    Err(_) => {
                        view.gmail_failure = Some(gmail_failure_line(MailConnectFailure::Other))
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Begins Outlook sign-in, opens Microsoft's page in the browser and waits for the way
    /// back on localhost.
    fn connect_outlook(&mut self, cx: &mut Context<Self>) {
        if self.working != Working::None {
            return;
        }
        self.outlook_failure = None;
        let Some(store) = self.store.clone() else {
            self.outlook_failure = Some(MailConnectFailure::Other);
            cx.notify();
            return;
        };
        self.working = Working::Outlook;
        self.attempt = self.attempt.wrapping_add(1);
        let attempt = self.attempt;
        self.outlook_cancel = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let catcher = cx
                .background_spawn(async move { Catcher::start_localhost(BACK_WORDS) })
                .await;
            let Ok(catcher) = catcher else {
                this.update(cx, |view, cx| {
                    view.outlook_failed(attempt, MailConnectFailure::Other, cx)
                })
                .ok();
                return;
            };
            let give_up = catcher.give_up();
            let redirect = catcher.address().to_string();
            let asked = this
                .update(cx, |view, cx| {
                    if view.attempt != attempt {
                        return None;
                    }
                    view.outlook_cancel = Some(give_up.clone());
                    Some(
                        store
                            .read(cx)
                            .mail_outlook_begin(OutlookBegin { redirect }, cx),
                    )
                })
                .ok()
                .flatten()
                .flatten();
            let Some(asked) = asked else {
                give_up.give_up();
                this.update(cx, |view, cx| {
                    view.outlook_failed(attempt, MailConnectFailure::Other, cx)
                })
                .ok();
                return;
            };
            let url = match asked.await {
                Ok(url) => url.url,
                Err(_) => {
                    this.update(cx, |view, cx| {
                        view.outlook_failed(attempt, MailConnectFailure::Other, cx)
                    })
                    .ok();
                    return;
                }
            };
            let still = this
                .update(cx, |view, _| view.attempt == attempt)
                .unwrap_or(false);
            if !still {
                return;
            }
            if cx
                .background_spawn(async move { open_in_browser(&url) })
                .await
                .is_err()
            {
                this.update(cx, |view, cx| {
                    view.outlook_failed(attempt, MailConnectFailure::Other, cx)
                })
                .ok();
                return;
            }
            let (said, heard) = mpsc::channel();
            if std::thread::Builder::new()
                .name("blank-mail-outlook".to_string())
                .spawn(move || {
                    said.send(catcher.wait()).ok();
                })
                .is_err()
            {
                this.update(cx, |view, cx| {
                    view.outlook_failed(attempt, MailConnectFailure::Other, cx)
                })
                .ok();
                return;
            }
            let callback = loop {
                match heard.try_recv() {
                    Ok(callback) => break callback,
                    Err(mpsc::TryRecvError::Empty) => {
                        cx.background_executor()
                            .timer(Duration::from_millis(20))
                            .await;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => break None,
                }
            };
            let Some(callback) = callback else {
                this.update(cx, |view, cx| {
                    view.outlook_failed(attempt, MailConnectFailure::Other, cx)
                })
                .ok();
                return;
            };
            let asked = this
                .update(cx, |view, cx| {
                    if view.attempt != attempt {
                        return None;
                    }
                    Some(store.read(cx).mail_outlook_finish(
                        OutlookFinish {
                            state: callback.state,
                            code: callback.code,
                        },
                        cx,
                    ))
                })
                .ok()
                .flatten()
                .flatten();
            let result = match asked {
                Some(asked) => asked.await,
                None => Err(anyhow::anyhow!("the mail sign-in could not be finished")),
            };
            this.update(cx, |view, cx| view.outlook_finished(attempt, result, cx))
                .ok();
        })
        .detach();
    }

    /// Takes why an Outlook attempt did not work, unless a later attempt replaced it.
    fn outlook_failed(&mut self, attempt: u64, why: MailConnectFailure, cx: &mut Context<Self>) {
        if self.attempt != attempt {
            return;
        }
        self.working = Working::None;
        self.outlook_cancel = None;
        self.outlook_failure = Some(why);
        cx.notify();
    }

    /// Takes how an Outlook connect finished, unless a later attempt replaced it.
    fn outlook_finished(
        &mut self,
        attempt: u64,
        result: anyhow::Result<MailConnect>,
        cx: &mut Context<Self>,
    ) {
        if self.attempt != attempt {
            return;
        }
        self.working = Working::None;
        self.outlook_cancel = None;
        match result {
            Ok(MailConnect::Connected { mailbox }) => {
                if let Some(store) = &self.store {
                    store.update(cx, |store, cx| store.mail_changed(mailbox, cx));
                }
            }
            Ok(MailConnect::Failed { why }) => self.outlook_failure = Some(why),
            Err(_) => self.outlook_failure = Some(MailConnectFailure::Other),
        }
        cx.notify();
    }

    /// Stops waiting for the browser and shows the screen as it was.
    fn cancel_outlook(&mut self, cx: &mut Context<Self>) {
        if self.working != Working::Outlook {
            return;
        }
        if let Some(give_up) = self.outlook_cancel.take() {
            give_up.give_up();
        }
        self.attempt = self.attempt.wrapping_add(1);
        self.working = Working::None;
        self.outlook_failure = None;
        cx.notify();
    }

    /// The Gmail card, with its fields, the app-password note and its button.
    fn gmail_card(
        &self,
        address: &Entity<TextInput>,
        address_focused: bool,
        password: &Entity<TextInput>,
        password_focused: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = cx.theme().colors;
        let working = self.working == Working::Gmail;
        let filled = [address, password]
            .iter()
            .all(|input| !input.read(cx).text().trim().is_empty());
        let blocked = self.working != Working::None || !filled;
        let button = Button::new(
            "mail-connect-gmail",
            if working {
                "Connecting"
            } else {
                "Connect Gmail"
            },
        )
        .working(working)
        .disabled(blocked && !working)
        .on_click(cx.listener(|this, _, _, cx| this.connect_gmail(cx)));
        let mut help = div()
            .flex()
            .flex_wrap()
            .gap_x(px(4.0))
            .text_meta()
            .text_color(colors.soft_on);
        for word in [
            "Use", "an", "app", "password", "here.", "Your", "normal", "Gmail", "password",
            "won't", "work.",
        ] {
            help = help.child(div().flex_none().child(word));
        }
        help = help.child(
            div()
                .id("mail-connect-help")
                .flex_none()
                .cursor_pointer()
                .text_color(colors.main)
                .hover(|style| style.underline())
                .on_click(cx.listener(|_, _, _, cx| cx.open_url(HELP_URL)))
                .child("See how to get one"),
        );
        let mut card = div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(CARD_WIDTH))
            .pt(px(16.0))
            .px(px(18.0))
            .pb(px(18.0))
            .rounded(px(CORNER_CONTAINER))
            .border_1()
            .border_color(colors.line)
            .child(card_title(MailKind::Gmail, "Gmail", colors))
            .child(
                div()
                    .mt(px(12.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child("Email address"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .child(field_box(address, address_focused, colors)),
            )
            .child(
                div()
                    .mt(px(11.0))
                    .text_meta()
                    .text_color(colors.soft)
                    .child("App password"),
            )
            .child(
                div()
                    .mt(px(4.0))
                    .child(field_box(password, password_focused, colors)),
            )
            .child(
                div()
                    .mt(px(11.0))
                    .px(px(12.0))
                    .py(px(9.0))
                    .rounded(px(CORNER_CONTROL))
                    .bg(colors.fill)
                    .child(help),
            )
            .child(div().mt(px(14.0)).flex().child(button));
        if let Some(line) = self.gmail_failure {
            card = card.child(Appear::new(
                gpui::SharedString::from(format!("mail-connect-failure-{line}")),
                div()
                    .mt(px(8.0))
                    .text_body()
                    .text_color(colors.bad)
                    .child(line),
            ));
        }
        card
    }

    /// The Outlook card, with its button and, while it works, the way to cancel.
    fn outlook_card(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let working = self.working == Working::Outlook;
        let blocked = self.working != Working::None;
        let button = Button::new(
            "mail-connect-outlook",
            if working {
                "Connecting"
            } else {
                "Sign in with Microsoft"
            },
        )
        .working(working)
        .disabled(blocked && !working)
        .on_click(cx.listener(|this, _, _, cx| this.connect_outlook(cx)));
        let mut card = div()
            .flex()
            .flex_none()
            .flex_col()
            .w(px(CARD_WIDTH))
            .pt(px(16.0))
            .px(px(18.0))
            .pb(px(18.0))
            .rounded(px(CORNER_CONTAINER))
            .border_1()
            .border_color(colors.line)
            .child(card_title(MailKind::Outlook, "Outlook", colors))
            .child(div().mt(px(14.0)).flex().child(button));
        if working {
            card = card.child(
                div()
                    .mt(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .text_meta()
                            .text_color(colors.soft)
                            .child("Finish in your browser"),
                    )
                    .child(
                        Button::new("mail-connect-outlook-cancel", "Cancel")
                            .quiet()
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_outlook(cx))),
                    ),
            );
        }
        if let Some(why) = self.outlook_failure {
            card = card.child(
                div()
                    .mt(px(8.0))
                    .text_body()
                    .text_color(colors.bad)
                    .child(outlook_failure_line(why)),
            );
        }
        card
    }
}

/// The top of a card: the service's logo with its name beside it.
fn card_title(kind: MailKind, name: &'static str, colors: ThemeColors) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .child(mail_logo(kind, px(LOGO_SIZE)))
        .child(div().text_strong().text_color(colors.ink).child(name))
}

/// The small box a field sits in, with a focus line and halo while it holds the keyboard.
fn field_box(input: &Entity<TextInput>, focused: bool, colors: ThemeColors) -> Div {
    let mut field = div()
        .flex()
        .items_center()
        .w_full()
        .h(px(CONTROL_HEIGHT))
        .px(px(9.0))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(if focused { colors.focus } else { colors.edge })
        .bg(colors.field)
        .overflow_hidden()
        .child(input.clone());
    if focused {
        field = field.shadow(vec![
            BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
        ]);
    }
    field
}

/// What is wrong with the two Gmail fields as filled in, if anything is.
fn gmail_form_problem(address: &str, password: &str) -> Option<&'static str> {
    if !valid_address(address) {
        return Some("Enter your full email address.");
    }
    let letters = password.chars().filter(|ch| !ch.is_whitespace()).count();
    if letters != APP_PASSWORD_LETTERS {
        return Some("An app password has 16 letters.");
    }
    None
}

/// What the Gmail card says under its button when connecting did not work.
fn gmail_failure_line(why: MailConnectFailure) -> &'static str {
    match why {
        MailConnectFailure::WrongPassword => {
            "Gmail didn't accept that. Check the address and the app password."
        }
        MailConnectFailure::NotReached => "Couldn't reach Gmail. Check your internet connection.",
        MailConnectFailure::Refused | MailConnectFailure::Other => "That didn't work. Try again.",
    }
}

/// What the Outlook card says under its button when connecting did not work.
fn outlook_failure_line(why: MailConnectFailure) -> &'static str {
    match why {
        MailConnectFailure::NotReached => {
            "Couldn't reach Microsoft. Check your internet connection."
        }
        MailConnectFailure::Refused => "Microsoft didn't allow the sign-in.",
        MailConnectFailure::WrongPassword | MailConnectFailure::Other => {
            "That didn't work. Try again."
        }
    }
}

impl Render for MailConnectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let (address, password) = self.ensure_inputs(window, cx);
        if !self.focus_placed {
            self.focus_placed = true;
            let handle = address.focus_handle(cx);
            window.focus(&handle, cx);
        }
        let address_focused = address.focus_handle(cx).is_focused(window);
        let password_focused = password.focus_handle(cx).is_focused(window);
        let gmail = self.gmail_card(&address, address_focused, &password, password_focused, cx);
        let outlook = self.outlook_card(cx);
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
            .child(
                div()
                    .mt(px(20.0))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_stretch()
                    .gap(px(16.0))
                    .child(gmail)
                    .child(outlook),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{gmail_failure_line, gmail_form_problem, outlook_failure_line};
    use blank_protocol::MailConnectFailure;

    /// Half an address or a wrong password length is caught before Gmail is asked, and an
    /// app password passes with or without the spaces Google shows it with.
    #[test]
    fn the_gmail_form_is_checked_before_it_is_sent() {
        let spaced = "abcd efgh ijkl mnop";
        assert!(gmail_form_problem("maria", spaced).is_some());
        assert!(gmail_form_problem("maria@example.com", "abcd efgh").is_some());
        assert_eq!(gmail_form_problem("maria@example.com", spaced), None);
        assert_eq!(
            gmail_form_problem("maria@example.com", "abcdefghijklmnop"),
            None
        );
    }

    /// Every failure kind says the words the connect screen gives for it.
    #[test]
    fn failure_lines_use_the_connect_words() {
        assert_eq!(
            gmail_failure_line(MailConnectFailure::WrongPassword),
            "Gmail didn't accept that. Check the address and the app password."
        );
        assert_eq!(
            gmail_failure_line(MailConnectFailure::NotReached),
            "Couldn't reach Gmail. Check your internet connection."
        );
        assert_eq!(
            gmail_failure_line(MailConnectFailure::Other),
            "That didn't work. Try again."
        );
        assert_eq!(
            outlook_failure_line(MailConnectFailure::NotReached),
            "Couldn't reach Microsoft. Check your internet connection."
        );
        assert_eq!(
            outlook_failure_line(MailConnectFailure::Refused),
            "Microsoft didn't allow the sign-in."
        );
        assert_eq!(
            outlook_failure_line(MailConnectFailure::Other),
            "That didn't work. Try again."
        );
    }
}
