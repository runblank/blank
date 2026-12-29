//! The emails a record shows, and how its actions write new ones.

use std::time::{SystemTime, UNIX_EPOCH};

use blank_core::ActionEmail;
use blank_protocol::{
    MailAddressPermission, MailAiAddressOf, MailFolder, MailKind, MailOfAddresses,
    MailOfAddressesOf, MailParty, MailStanding, MailThreadFound, MailThreadLine, MailThreadOf,
    Mailbox, Nothing,
};
use blank_theme::ThemeColors;
use blank_ui::{Button, TextStyles};
use gpui::{
    AnyElement, BoxShadow, Context, Div, Entity, FocusHandle, FontWeight, IntoElement, KeyBinding,
    Subscription, Window, actions, div, prelude::*, px, transparent_black,
};

use crate::mail_list_text::thread_time;
use crate::mail_write::MailDraft;
use crate::sheet::{SheetEvent, SheetView};
use crate::store::Store;

/// How many threads show first.
const FIRST_PAGE: u32 = 5;
/// How many more threads each press of `Show more` adds.
const MORE_PAGE: u32 = 20;

actions!(sheet_emails, [ToggleEmailRead, EmailsShowMore]);

/// The draft an action with `email` opens. Empty addresses are left out.
pub(crate) fn draft_of_email(email: &ActionEmail) -> MailDraft {
    let to = email.to.iter().filter_map(|raw| party_of(raw)).collect();
    MailDraft {
        to,
        subject: email.subject.clone(),
        text: email.text.clone(),
        ..MailDraft::default()
    }
}

/// One address as a draft holds it: `name <address>` or a plain address.
fn party_of(raw: &str) -> Option<MailParty> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((name, rest)) = raw.split_once('<') {
        let address = rest.trim().trim_end_matches('>').trim();
        if address.is_empty() {
            return None;
        }
        let name = name.trim().trim_matches('"').trim();
        return Some(MailParty {
            name: (!name.is_empty()).then(|| name.to_string()),
            address: address.to_string(),
        });
    }
    Some(MailParty {
        name: None,
        address: raw.to_string(),
    })
}

/// The record's email section as it stands now.
pub(crate) struct SheetEmails {
    /// The addresses of the record shown.
    addresses: Vec<String>,
    /// The mailbox as last seen, to tell when it changed.
    mailbox: Option<Mailbox>,
    /// The store's count of mailbox news as last seen.
    heard: u64,
    /// Listens to the store, so that new emails show on an open record.
    observation: Option<Subscription>,
    /// The person's own address, for `You`.
    own_address: String,
    /// Whether an answer for the record's addresses has arrived.
    loaded: bool,
    /// Whether a read is under way.
    loading: bool,
    /// The threads read so far.
    threads: Vec<MailThreadLine>,
    /// How many threads the person has with these addresses.
    total: u64,
    /// Whether the AI may read each address by itself.
    permissions: Vec<MailAddressPermission>,
    /// Counts reads so an older answer is left out.
    generation: u64,
    /// Counts switches of the AI line so an older answer is left out.
    ai_seq: u64,
    /// Whether the switch is being saved.
    switching: bool,
    /// The switch's place in the tab order.
    toggle_focus: FocusHandle,
    /// The `Show more` button's place in the tab order.
    more_focus: FocusHandle,
}

impl SheetEmails {
    /// A record with no emails read yet.
    pub(crate) fn new(cx: &mut Context<SheetView>) -> Self {
        Self {
            addresses: Vec::new(),
            mailbox: None,
            heard: 0,
            observation: None,
            own_address: String::new(),
            loaded: false,
            loading: false,
            threads: Vec::new(),
            total: 0,
            permissions: Vec::new(),
            generation: 0,
            ai_seq: 0,
            switching: false,
            toggle_focus: cx.focus_handle().tab_stop(true),
            more_focus: cx.focus_handle().tab_stop(true),
        }
    }

    /// Takes the record's addresses and the mailbox as they are now, reading again when
    /// the mailbox changed.
    pub(crate) fn sync(
        &mut self,
        addresses: Vec<String>,
        store: Option<Entity<Store>>,
        cx: &mut Context<SheetView>,
    ) {
        let addresses_changed = self.addresses != addresses;
        if addresses_changed {
            self.addresses = addresses;
            self.clear_data();
        }
        let Some(store) = store else {
            return;
        };
        if self.observation.is_none() {
            self.observation = Some(cx.observe(&store, |view, store, cx| {
                if store.read(cx).mail_heard() != view.emails.heard {
                    let addresses = view.emails.addresses.clone();
                    view.emails.sync(addresses, Some(store), cx);
                    cx.notify();
                }
            }));
        }
        let heard = store.read(cx).mail_heard();
        let mailbox = store.read(cx).mailbox().cloned();
        let mailbox_changed = self.heard != heard || self.mailbox != mailbox;
        self.heard = heard;
        if mailbox_changed {
            self.mailbox = mailbox;
            if !matches!(self.mailbox, Some(Mailbox::Connected { .. })) {
                self.clear_data();
                return;
            }
            self.own_address = match &self.mailbox {
                Some(Mailbox::Connected { address, .. }) => address.clone(),
                _ => String::new(),
            };
        }
        let connected = matches!(self.mailbox, Some(Mailbox::Connected { .. }));
        if !connected || self.addresses.is_empty() {
            return;
        }
        if addresses_changed || mailbox_changed || (!self.loaded && !self.loading) {
            let limit = if addresses_changed {
                FIRST_PAGE
            } else {
                self.threads.len().max(FIRST_PAGE as usize) as u32
            };
            self.start_read(&store, 0, limit, false, cx);
        }
    }

    /// Forgets what was shown and stops applying answers on the way.
    fn clear_data(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.ai_seq = self.ai_seq.wrapping_add(1);
        self.loaded = false;
        self.loading = false;
        self.threads.clear();
        self.total = 0;
        self.permissions.clear();
        self.switching = false;
    }

    /// Asks for one page of the record's threads.
    fn start_read(
        &mut self,
        store: &Entity<Store>,
        offset: u32,
        limit: u32,
        append: bool,
        cx: &mut Context<SheetView>,
    ) {
        if limit == 0 || self.addresses.is_empty() {
            return;
        }
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        let asked = MailOfAddressesOf {
            addresses: self.addresses.clone(),
            offset,
            limit,
        };
        let Some(task) = store.read(cx).mail_of_addresses(asked, cx) else {
            return;
        };
        self.loading = true;
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |view, cx| {
                view.emails.finish_read(generation, append, result, cx)
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes one page of threads from the server.
    fn finish_read(
        &mut self,
        generation: u64,
        append: bool,
        result: anyhow::Result<MailOfAddresses>,
        cx: &mut Context<SheetView>,
    ) {
        if generation != self.generation {
            return;
        }
        self.loading = false;
        let Ok(page) = result else {
            cx.notify();
            return;
        };
        self.loaded = true;
        if append {
            let returned_none = page.threads.is_empty();
            for line in page.threads {
                if !self.threads.iter().any(|known| known.id == line.id) {
                    self.threads.push(line);
                }
            }
            let total = self.total.max(page.total).max(self.threads.len() as u64);
            self.total = if returned_none {
                self.threads.len() as u64
            } else {
                total
            };
        } else {
            self.total = page.total.max(page.threads.len() as u64);
            self.threads = page.threads;
        }
        if !page.addresses.is_empty() || self.permissions.is_empty() {
            self.permissions = page.addresses;
        }
        cx.notify();
    }

    /// Whether the AI may read every address of the record by itself.
    fn ai_on(&self) -> bool {
        !self.addresses.is_empty()
            && self.addresses.iter().all(|address| {
                self.permissions.iter().any(|permission| {
                    permission.address.eq_ignore_ascii_case(address) && permission.may_read
                })
            })
    }

    /// The addresses the switch covers.
    fn switch_addresses(&self) -> Vec<String> {
        self.addresses.clone()
    }

    /// The time words on the thread lines now, when the section shows them.
    pub(crate) fn time_key(&self, now: i64) -> Option<String> {
        let Some(Mailbox::Connected { .. }) = &self.mailbox else {
            return None;
        };
        if !self.loaded || self.total == 0 || self.threads.is_empty() {
            return None;
        }
        let mut key = String::new();
        for line in &self.threads {
            key.push_str(&thread_time(line.time, now));
            key.push('\n');
        }
        Some(key)
    }

    /// Shows the record's emails, heading, AI line and thread lines.
    pub(crate) fn render(
        &self,
        window: &Window,
        colors: ThemeColors,
        top_padding: bool,
        cx: &mut Context<SheetView>,
    ) -> Option<Div> {
        let Some(Mailbox::Connected { .. }) = &self.mailbox else {
            return None;
        };
        if !self.loaded || self.total == 0 || self.threads.is_empty() {
            return None;
        }
        let on = self.ai_on();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);

        let heading = div()
            .flex()
            .items_baseline()
            .gap(px(6.0))
            .child(
                div()
                    .text_meta()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.soft)
                    .child("Your emails"),
            )
            .child(
                div()
                    .text_meta()
                    .text_color(colors.soft)
                    .child(self.total.to_string()),
            );

        let mut toggle = div()
            .id("sheet-emails-ai-switch")
            .key_context("SheetEmailSwitch")
            .track_focus(&self.toggle_focus)
            .flex()
            .items_center()
            .h(px(18.0))
            .w(px(32.0))
            .px(px(2.0))
            .rounded_full()
            .bg(if on { colors.main } else { colors.slot })
            .when(on, |this| this.justify_end())
            .when(!on, |this| this.justify_start())
            .when(self.toggle_focus.is_focused(window), move |this| {
                this.shadow(vec![
                    BoxShadow::new(px(0.0), px(0.0), colors.halo).spread_radius(px(3.0)),
                ])
            });
        if !self.switching {
            toggle = toggle
                .cursor_pointer()
                .on_click(cx.listener(|view, _, window, cx| {
                    let focus = view.emails.toggle_focus.clone();
                    focus.focus(window, cx);
                    view.emails_toggle_ai(cx);
                }))
                .on_action(
                    cx.listener(|view, _: &ToggleEmailRead, _, cx| view.emails_toggle_ai(cx)),
                );
        }
        let toggle = toggle.child(
            div()
                .flex_none()
                .size(px(14.0))
                .rounded_full()
                .bg(colors.knob),
        );

        let ai_line = div()
            .flex()
            .items_center()
            .justify_between()
            .w_full()
            .pt(px(10.0))
            .pb(px(8.0))
            .child(
                div()
                    .text_body()
                    .text_color(colors.ink)
                    .child("AI can read these emails"),
            )
            .child(toggle);

        let mut list = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .border_t_1()
            .border_color(colors.line);
        for line in &self.threads {
            list = list.child(thread_row(line, &self.own_address, now, colors, cx));
        }

        let mut column = div().flex().flex_col().w_full().min_w_0();
        if top_padding {
            column = column.pt(px(18.0));
        }
        column = column.child(heading).child(ai_line).child(list);
        if (self.threads.len() as u64) < self.total {
            column = column.child(self.show_more_button(window, colors, cx));
        }
        Some(column)
    }

    /// The `Show more` line under the threads.
    fn show_more_button(
        &self,
        window: &Window,
        colors: ThemeColors,
        cx: &mut Context<SheetView>,
    ) -> Div {
        let focused = self.more_focus.is_focused(window);
        let mut control = div()
            .id("sheet-emails-more")
            .key_context("SheetEmailsMore")
            .track_focus(&self.more_focus)
            .flex()
            .items_center()
            .rounded(px(4.0))
            .border_1()
            .border_color(if focused {
                colors.focus
            } else {
                transparent_black()
            })
            .ml(px(-13.0))
            .my(px(-1.0))
            .on_action(cx.listener(|view, _: &EmailsShowMore, _, cx| view.emails_show_more(cx)))
            .child(
                Button::new("sheet-emails-more-button", "Show more")
                    .quiet()
                    .disabled(self.loading)
                    .on_click(cx.listener(|view, _, _, cx| view.emails_show_more(cx))),
            );
        if !self.loading {
            control = control.cursor_pointer();
        }
        div()
            .flex()
            .items_center()
            .w_full()
            .pt(px(9.0))
            .child(control)
    }
}

/// One thread line that opens the thread in Email when clicked.
fn thread_row(
    line: &MailThreadLine,
    own_address: &str,
    now: i64,
    colors: ThemeColors,
    cx: &mut Context<SheetView>,
) -> AnyElement {
    let id = line.id;
    let who = thread_who(line, own_address);
    let preview = line.preview.clone();
    let time = thread_time(line.time, now);
    div()
        .id(("sheet-email-row", id as u64))
        .flex()
        .items_center()
        .gap(px(14.0))
        .w_full()
        .min_w_0()
        .h(px(36.0))
        .border_b_1()
        .border_color(colors.line)
        .cursor_pointer()
        .hover(move |style| style.bg(colors.hover))
        .on_click(cx.listener(move |view, _, _, cx| view.emails_open_thread(id, cx)))
        .child(
            div()
                .flex_none()
                .w(px(124.0))
                .truncate()
                .text_name()
                .text_color(colors.ink)
                .child(who),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_body()
                .text_color(colors.soft)
                .child(preview),
        )
        .child(
            div()
                .flex_none()
                .whitespace_nowrap()
                .text_body()
                .text_color(colors.soft)
                .child(time),
        )
        .into_any_element()
}

/// Who a thread line is with, or `You` when the person started it or is alone on it.
fn thread_who(line: &MailThreadLine, own_address: &str) -> String {
    let own = own_address.trim();
    if !own.is_empty()
        && line
            .people
            .first()
            .is_some_and(|party| party.address.eq_ignore_ascii_case(own))
    {
        return "You".to_string();
    }
    let others: Vec<&MailParty> = line
        .people
        .iter()
        .filter(|party| own.is_empty() || !party.address.eq_ignore_ascii_case(own))
        .collect();
    if others.is_empty() {
        return "You".to_string();
    }
    others
        .iter()
        .map(|party| match party.name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => name.to_string(),
            _ => party.address.trim().to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The folder a thread opens in: Inbox when it holds one, otherwise Sent.
fn folder_of_thread(found: &MailThreadFound) -> MailFolder {
    if found
        .messages
        .iter()
        .any(|message| message.folder == MailFolder::Inbox)
    {
        return MailFolder::Inbox;
    }
    if found
        .messages
        .iter()
        .any(|message| message.folder == MailFolder::Sent)
    {
        return MailFolder::Sent;
    }
    match found.messages.last().map(|message| message.folder) {
        Some(MailFolder::Sent) => MailFolder::Sent,
        _ => MailFolder::Inbox,
    }
}

impl SheetView {
    /// Opens a thread from the record in Email, in Inbox or Sent.
    pub(crate) fn emails_open_thread(&mut self, thread: i64, cx: &mut Context<Self>) {
        let Some(store) = self.store_handle() else {
            cx.emit(SheetEvent::OpenThread {
                thread,
                folder: MailFolder::Inbox,
            });
            return;
        };
        let Some(task) = store.read(cx).mail_thread(MailThreadOf { thread }, cx) else {
            cx.emit(SheetEvent::OpenThread {
                thread,
                folder: MailFolder::Inbox,
            });
            return;
        };
        cx.spawn(async move |this, cx| {
            let folder = match task.await {
                Ok(found) => folder_of_thread(&found),
                Err(_) => MailFolder::Inbox,
            };
            this.update(cx, |_view, cx| {
                cx.emit(SheetEvent::OpenThread { thread, folder });
            })
            .ok();
        })
        .detach();
    }

    /// Asks for the next 20 threads of the record.
    pub(crate) fn emails_show_more(&mut self, cx: &mut Context<Self>) {
        if self.emails.loading || (self.emails.threads.len() as u64) >= self.emails.total {
            return;
        }
        let Some(store) = self.store_handle() else {
            return;
        };
        let Ok(offset) = u32::try_from(self.emails.threads.len()) else {
            return;
        };
        self.emails.start_read(&store, offset, MORE_PAGE, true, cx);
    }

    /// Turns the AI's reading of every address of the record on or off.
    pub(crate) fn emails_toggle_ai(&mut self, cx: &mut Context<Self>) {
        if self.emails.switching {
            return;
        }
        let Some(store) = self.store_handle() else {
            return;
        };
        let addresses = self.emails.switch_addresses();
        if addresses.is_empty() {
            return;
        }
        let desired = !self.emails.ai_on();
        self.emails.ai_seq = self.emails.ai_seq.wrapping_add(1);
        let seq = self.emails.ai_seq;
        self.emails.switching = true;
        let mut tasks = Vec::new();
        for address in &addresses {
            let asked = MailAiAddressOf {
                address: address.clone(),
                may_read: desired,
            };
            let Some(task) = store.read(cx).mail_ai_address(asked, cx) else {
                self.emails.switching = false;
                return;
            };
            tasks.push(task);
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut done = true;
            for task in tasks {
                if !matches!(task.await, Ok(Nothing {})) {
                    done = false;
                }
            }
            this.update(cx, |view, cx| {
                if view.emails.ai_seq != seq {
                    return;
                }
                view.emails.switching = false;
                if done && view.emails.addresses == addresses {
                    view.emails.permissions = addresses
                        .iter()
                        .map(|address| MailAddressPermission {
                            address: address.clone(),
                            may_read: desired,
                        })
                        .collect();
                    cx.notify();
                } else if let Some(store) = view.store_handle() {
                    let limit = view.emails.threads.len().max(FIRST_PAGE as usize) as u32;
                    view.emails.start_read(&store, 0, limit, false, cx);
                } else {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Draws the record's emails, when it has any to show.
    pub(crate) fn emails_render(
        &self,
        window: &Window,
        colors: ThemeColors,
        top_padding: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        self.emails.render(window, colors, top_padding, cx)
    }

    /// Shows a record's emails without a server, for pictures.
    pub fn preview_emails(
        &mut self,
        threads: Vec<MailThreadLine>,
        total: u64,
        may_read: bool,
        cx: &mut Context<Self>,
    ) {
        self.emails.mailbox = Some(Mailbox::Connected {
            kind: MailKind::Gmail,
            address: "owner@example.com".to_string(),
            unread: 0,
            standing: MailStanding::Connected,
        });
        self.emails.own_address = "owner@example.com".to_string();
        self.emails.threads = threads;
        self.emails.total = total;
        self.emails.loaded = true;
        self.emails.loading = false;
        self.emails.switching = false;
        self.emails.permissions = self
            .emails
            .addresses
            .iter()
            .map(|address| MailAddressPermission {
                address: address.clone(),
                may_read,
            })
            .collect();
        cx.notify();
    }
}

/// Binds the keys of the record's email switch and `Show more`.
pub fn bind_sheet_email_keys(cx: &mut gpui::App) {
    cx.bind_keys([
        KeyBinding::new("space", ToggleEmailRead, Some("SheetEmailSwitch")),
        KeyBinding::new("enter", ToggleEmailRead, Some("SheetEmailSwitch")),
        KeyBinding::new("space", EmailsShowMore, Some("SheetEmailsMore")),
        KeyBinding::new("enter", EmailsShowMore, Some("SheetEmailsMore")),
    ]);
}
