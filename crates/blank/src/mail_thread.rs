//! One thread with all its emails.

use std::{
    collections::{HashMap, HashSet},
    time::{SystemTime, UNIX_EPOCH},
};

use blank_protocol::{
    MailAttachmentOf, MailBeside, MailDeleteOf, MailKind, MailMarkReadOf, MailMessage,
    MailThreadFound, MailThreadOf, Mailbox,
};
use blank_theme::ActiveTheme;
use blank_ui::motion::{Appear, GlideSpace, OPEN, QUICK, Side};
use blank_ui::{Button, Scrollbar, TextStyles, Toast, ToastHolder, ToastTone, TooltipExt, icons};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, IntoElement, Render, ScrollHandle,
    Subscription, Window, div, prelude::*, px,
};

use crate::mail_beside::{self, MailBesideView};
use crate::mail_thread_format::{
    attachment_size, decode_base64, has_more_than_one_other, quoted_start, recipient_rows,
    recipient_summary, safe_file_name, sender_name, time_text,
};
use crate::mail_thread_text::MailText;
use crate::room::Room;
use crate::store::Store;

/// The room left and right of an open email.
const SIDE_ROOM: f32 = 26.0;

/// How wide an email's text runs at most, so its lines stay easy to read in a wide window.
const READING_WIDTH: f32 = 720.0;

/// The least room a letter keeps with the AI's column beside it. Where there is less, the
/// column stands under the letter.
const LETTER_LEAST: f32 = 380.0;

/// What the thread view tells whoever shows it.
#[derive(Clone, PartialEq, Eq)]
pub enum MailThreadEvent {
    /// Reply was chosen. Carries the email it is about.
    Reply(Box<MailMessage>),
    /// Reply to all was chosen. Carries the email it is about.
    ReplyAll(Box<MailMessage>),
    /// Forward was chosen. Carries the email it is about.
    Forward(Box<MailMessage>),
    /// The thread was deleted.
    Deleted,
}

impl EventEmitter<MailThreadEvent> for MailThreadView {}

/// One loaded thread as the view keeps it.
struct ShownThread {
    subject: String,
    messages: Vec<ShownMessage>,
}

/// One email of a loaded thread with what the thread shows beside its text.
struct ShownMessage {
    message: MailMessage,
    text: String,
    text_view: Entity<MailText>,
    sender: String,
    recipients: String,
    time: String,
    recipients_expanded: bool,
    fold_start: Option<usize>,
    expanded: bool,
}

/// One thread with all its emails.
pub struct MailThreadView {
    /// The workspace's store, once the window has handed it over.
    store: Option<Entity<Store>>,
    /// The mailbox a preview shows, when the view was filled without a store.
    preview_mailbox: Option<Mailbox>,
    /// The thread asked to be shown, until its last email has been read.
    thread_id: Option<i64>,
    /// The thread as it was last read from the server.
    thread: Option<ShownThread>,
    /// What the mailbox was when it was last checked.
    seen_mailbox: Option<Mailbox>,
    /// The store's count of mailbox news as last seen.
    seen_heard: u64,
    /// The number of the read that is under way, so an older answer is dropped.
    load_seq: u64,
    /// The thread whose read is under way, when there is one.
    asking: Option<i64>,
    /// The newest email that was on screen when the server was told the thread is read.
    read_marked: Option<i64>,
    /// Tells when the workspace's mailbox changed.
    observation: Option<Subscription>,
    /// Where the thread's emails are scrolled.
    scroll: ScrollHandle,
    /// The short messages shown above the thread's content.
    toasts: Entity<ToastHolder>,
    /// The next number for a toast.
    next_toast: u64,
    /// Whether the shown thread is being moved to the trash.
    deleting: bool,
    /// The attachments whose bytes are being fetched for saving.
    saving: HashSet<i64>,
    /// What stands beside the thread for the AI.
    beside: Entity<MailBesideView>,
    /// Tells the thread when the column beside it changes what it shows.
    _beside_observation: Subscription,
    /// The space the thread's pieces glide in.
    space: GlideSpace,
    /// Which drawing of the open conversation is shown, so it slides in once.
    conv_gen: u64,
    /// The side the conversation slides in from.
    conv_from: Side,
    /// Whether the newest conversation should slide in.
    conv_animate: bool,
    /// Messages that just arrived, so they fade in once.
    fresh: HashSet<i64>,
    /// The room the letter and the AI's column share.
    room: Room,
}

impl MailThreadView {
    /// A thread view that shows nothing yet.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let beside = cx.new(MailBesideView::new);
        let beside_observation = cx.observe(&beside, |_, _, cx| cx.notify());
        Self {
            store: None,
            preview_mailbox: None,
            thread_id: None,
            thread: None,
            seen_mailbox: None,
            seen_heard: 0,
            load_seq: 0,
            asking: None,
            read_marked: None,
            observation: None,
            scroll: ScrollHandle::new(),
            toasts: cx.new(ToastHolder::new),
            next_toast: 0,
            deleting: false,
            saving: HashSet::new(),
            beside,
            _beside_observation: beside_observation,
            space: GlideSpace::new(),
            conv_gen: 0,
            conv_from: Side::Right,
            conv_animate: false,
            fresh: HashSet::new(),
            room: Room::new(),
        }
    }

    /// Hands the view the workspace's store, so it can read the thread and its emails.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store.clone());
            self.beside
                .update(cx, |beside, cx| beside.set_store(store.clone(), cx));
            self.seen_mailbox = store.read(cx).mailbox().cloned();
            self.seen_heard = store.read(cx).mail_heard();
            self.observation = Some(cx.observe(&store, |this, store, cx| {
                let heard = store.read(cx).mail_heard();
                let mailbox = store.read(cx).mailbox().cloned();
                if heard != this.seen_heard || mailbox != this.seen_mailbox {
                    this.seen_heard = heard;
                    this.seen_mailbox = mailbox;
                    this.mailbox_changed(cx);
                }
            }));
            if let Some(id) = self.thread_id
                && self.thread.is_none()
                && self.asking.is_none()
            {
                self.fetch(id, cx);
            }
            cx.notify();
        }
    }

    /// Shows the thread with `thread` as its id.
    pub fn show(&mut self, thread: i64, cx: &mut Context<Self>) {
        self.show_from(thread, Side::Right, false, cx);
    }

    /// Shows the thread with `thread` as its id, sliding in from `from` when `animate`.
    pub fn show_from(&mut self, thread: i64, from: Side, animate: bool, cx: &mut Context<Self>) {
        if self.thread_id == Some(thread) && (self.thread.is_some() || self.asking == Some(thread))
        {
            return;
        }
        self.thread_id = Some(thread);
        self.thread = None;
        self.asking = None;
        self.read_marked = None;
        self.conv_gen = self.conv_gen.wrapping_add(1);
        self.conv_from = from;
        self.conv_animate = animate;
        self.fresh.clear();
        self.beside.update(cx, |beside, cx| beside.show(thread, cx));
        if self.store.is_some() {
            self.fetch(thread, cx);
        }
        cx.notify();
    }

    /// The mailbox the view shows: a preview's, or the store's.
    fn mailbox(&self, cx: &App) -> Option<Mailbox> {
        self.preview_mailbox.clone().or_else(|| {
            self.store
                .as_ref()
                .and_then(|store| store.read(cx).mailbox().cloned())
        })
    }

    /// The person's own address in the mailbox shown, when known.
    fn own_address(&self, cx: &App) -> String {
        match self.mailbox(cx) {
            Some(Mailbox::Connected { address, .. }) => address,
            _ => String::new(),
        }
    }

    /// Shows or hides everybody on the email at `index`.
    fn toggle_recipients(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(message) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.messages.get_mut(index))
        {
            message.recipients_expanded = !message.recipients_expanded;
            cx.notify();
        }
    }

    /// Shows `found` with `mailbox` without asking a server, for pictures of the screen.
    pub fn preview(&mut self, found: MailThreadFound, mailbox: Mailbox, cx: &mut Context<Self>) {
        self.store = None;
        self.thread_id = Some(found.id);
        let own = match &mailbox {
            Mailbox::Connected { address, .. } => address.clone(),
            Mailbox::None => String::new(),
        };
        self.preview_mailbox = Some(mailbox);
        self.thread = Some(build_thread(found, &own, cx, HashMap::new()));
        self.conv_gen = self.conv_gen.wrapping_add(1);
        self.conv_animate = false;
        self.beside.update(cx, |beside, cx| beside.clear(cx));
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    /// Shows what stands beside a previewed thread, for pictures of the screen.
    pub fn preview_beside(&mut self, beside: MailBeside, ai_ready: bool, cx: &mut Context<Self>) {
        let thread = self.thread_id.unwrap_or(0);
        self.beside
            .update(cx, |view, cx| view.preview(thread, beside, ai_ready, cx));
    }

    /// Shows the quoted earlier emails of the email at `index`.
    fn expand_quote(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(message) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.messages.get_mut(index))
            && message.fold_start.is_some()
        {
            message.expanded = true;
            let text = message.text.clone();
            message
                .text_view
                .update(cx, |view, cx| view.set_text(text, cx));
            cx.notify();
        }
    }

    /// Shows one short line above the thread's content.
    fn say(&mut self, words: &str, tone: ToastTone, cx: &mut Context<Self>) {
        let id = self.next_toast;
        self.next_toast = self.next_toast.wrapping_add(1);
        self.toasts.update(cx, |holder, cx| {
            holder.push(Toast::new(id, words).tone(tone), cx)
        });
    }

    /// Moves the shown thread to the provider's trash.
    fn delete(&mut self, cx: &mut Context<Self>) {
        if self.deleting {
            return;
        }
        let Some(id) = self.thread_id else {
            return;
        };
        let kind = match self.mailbox(cx) {
            Some(Mailbox::Connected { kind, .. }) => kind,
            _ => {
                self.say("Couldn't delete this. Try again.", ToastTone::Bad, cx);
                return;
            }
        };
        let Some(store) = self.store.clone() else {
            self.say("Couldn't delete this. Try again.", ToastTone::Bad, cx);
            return;
        };
        let Some(asked) = store
            .read(cx)
            .mail_delete(MailDeleteOf { threads: vec![id] }, cx)
        else {
            self.say("Couldn't delete this. Try again.", ToastTone::Bad, cx);
            return;
        };
        self.deleting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| {
                this.deleting = false;
                match result {
                    Ok(_) => {
                        let words = match kind {
                            MailKind::Gmail => "Moved to Gmail's trash.",
                            MailKind::Outlook => "Moved to Outlook's trash.",
                        };
                        if this.thread_id == Some(id) {
                            this.thread_id = None;
                            this.thread = None;
                            this.asking = None;
                            this.load_seq += 1;
                            this.beside.update(cx, |beside, cx| beside.clear(cx));
                        }
                        this.say(words, ToastTone::Good, cx);
                        cx.emit(MailThreadEvent::Deleted);
                    }
                    Err(_) => {
                        this.say("Couldn't delete this. Try again.", ToastTone::Bad, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks where to save an attachment, fetches its bytes and writes the file there.
    fn save_attachment(&mut self, attachment: i64, name: String, cx: &mut Context<Self>) {
        if !self.saving.insert(attachment) {
            return;
        }
        if self.store.is_none() {
            self.saving.remove(&attachment);
            self.say("Couldn't get this file. Try again.", ToastTone::Bad, cx);
            return;
        }
        let folder = crate::new_file::dialog_folder();
        let suggested = safe_file_name(&name);
        let asked = cx.prompt_for_new_path(&folder, suggested.as_deref());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome: Result<bool, ()> = async {
                let path = match asked.await {
                    Ok(Ok(Some(path))) => path,
                    Ok(Ok(None)) => return Ok(false),
                    _ => return Err(()),
                };
                let asked = this
                    .update(cx, |this, cx| {
                        this.store.as_ref().and_then(|store| {
                            store
                                .read(cx)
                                .mail_attachment(MailAttachmentOf { attachment }, cx)
                        })
                    })
                    .map_err(|_| ())?;
                let Some(asked) = asked else {
                    return Err(());
                };
                let file = asked.await.map_err(|_| ())?;
                let bytes = decode_base64(&file.bytes).ok_or(())?;
                let write = cx
                    .background_spawn(async move { std::fs::write(&path, bytes).map_err(|_| ()) });
                write.await.map_err(|_| ())?;
                Ok(true)
            }
            .await;
            this.update(cx, |this, cx| {
                this.saving.remove(&attachment);
                match outcome {
                    Ok(true) => this.say("Saved.", ToastTone::Good, cx),
                    Ok(false) => {}
                    Err(()) => this.say("Couldn't get this file. Try again.", ToastTone::Bad, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Reads the thread with `id` from the server.
    fn fetch(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(store) = self.store.clone() else {
            return;
        };
        let Some(asked) = store.read(cx).mail_thread(MailThreadOf { thread: id }, cx) else {
            return;
        };
        self.load_seq += 1;
        let seq = self.load_seq;
        self.asking = Some(id);
        cx.spawn(async move |this, cx| {
            let result = asked.await;
            this.update(cx, |this, cx| this.thread_loaded(seq, id, result, cx))
                .ok();
        })
        .detach();
    }

    /// Tells the server that the thread is read, once for each newest email that is really
    /// on screen.
    fn mark_seen(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !window.is_window_active() || self.store.is_none() {
            return;
        }
        let (Some(id), Some(thread)) = (self.thread_id, &self.thread) else {
            return;
        };
        let newest = thread.messages.last().map(|shown| shown.message.id);
        if self.read_marked == newest || thread.messages.iter().all(|shown| shown.message.read) {
            return;
        }
        let asked = self.store.as_ref().and_then(|store| {
            store.read(cx).mail_mark_read(
                MailMarkReadOf {
                    threads: vec![id],
                    read: true,
                },
                cx,
            )
        });
        if let Some(task) = asked {
            self.read_marked = newest;
            cx.spawn(async move |_this, _cx| {
                let _ = task.await;
            })
            .detach();
        }
    }

    /// Takes the answer for the thread with `id`.
    fn thread_loaded(
        &mut self,
        seq: u64,
        id: i64,
        result: anyhow::Result<MailThreadFound>,
        cx: &mut Context<Self>,
    ) {
        if seq != self.load_seq || self.thread_id != Some(id) {
            return;
        }
        self.asking = None;
        let Ok(found) = result else {
            return;
        };
        let first_load = self.thread.is_none();
        let old = self
            .thread
            .take()
            .map(|thread| {
                thread
                    .messages
                    .into_iter()
                    .map(|message| (message.message.id, message))
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();
        let old_ids: HashSet<i64> = old.keys().copied().collect();
        let own = self.own_address(cx);
        self.thread = Some(build_thread(found, &own, cx, old));
        if !first_load {
            self.fresh.clear();
            if let Some(thread) = &self.thread {
                for message in &thread.messages {
                    if !old_ids.contains(&message.message.id) {
                        self.fresh.insert(message.message.id);
                    }
                }
            }
        }
        if first_load {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    /// Reads the thread again when the mailbox changed, and empties the view when the
    /// mailbox was taken away.
    fn mailbox_changed(&mut self, cx: &mut Context<Self>) {
        match &self.seen_mailbox {
            Some(Mailbox::Connected { .. }) => {
                if let Some(id) = self.thread_id {
                    self.fetch(id, cx);
                }
            }
            Some(Mailbox::None) => {
                self.thread = None;
                self.asking = None;
                self.read_marked = None;
                self.load_seq += 1;
                self.beside.update(cx, |beside, cx| beside.clear(cx));
                cx.notify();
            }
            None => {}
        }
    }
}

impl Render for MailThreadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.mark_seen(window, cx);
        let under = self.room.width(window) < LETTER_LEAST + mail_beside::WIDTH;
        self.beside.update(cx, |beside, _| beside.set_under(under));
        let colors = cx.theme().colors;
        let entity = cx.entity_id();
        let own = self.own_address(cx);
        let subject = self
            .thread
            .as_ref()
            .map(|thread| thread.subject.clone())
            .unwrap_or_default();
        let mut pieces: Vec<AnyElement> = Vec::new();
        if let Some(thread) = &self.thread {
            for (index, message) in thread.messages.iter().enumerate() {
                let mid = message.message.id;
                let fresh = self.fresh.contains(&mid);
                let space = self.space.clone();
                let piece =
                    |tag: &'static str, key: (&'static str, u64), child: AnyElement, fade: bool| {
                        let content: AnyElement = if fade {
                            Appear::new(
                                gpui::SharedString::from(format!("mail-piece-{tag}-{mid}")),
                                div().child(child),
                            )
                            .into_any_element()
                        } else {
                            child.into_any_element()
                        };
                        space
                            .glide(key, content)
                            .ground(colors.bg)
                            .into_any_element()
                    };
                if index > 0 {
                    pieces.push(piece(
                        "sep",
                        ("mail-sep", mid as u64),
                        div()
                            .w_full()
                            .h(px(1.0))
                            .bg(colors.line)
                            .my(px(16.0))
                            .into_any_element(),
                        fresh,
                    ));
                }
                let summary = div()
                    .id(("mail-recipients", mid as usize))
                    .min_w(px(44.0))
                    .truncate()
                    .text_body()
                    .text_color(colors.soft)
                    .when(!message.recipients.is_empty(), |this| {
                        this.cursor_pointer()
                            .hover(move |style| style.text_color(colors.ink))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_recipients(index, cx);
                            }))
                    })
                    .child(message.recipients.clone());
                let meta = div()
                    .flex()
                    .flex_row()
                    .items_baseline()
                    .gap(px(8.0))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_name()
                            .text_color(colors.ink)
                            .child(message.sender.clone()),
                    )
                    .child(summary)
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex_none()
                            .text_body()
                            .text_color(colors.soft)
                            .child(message.time.clone()),
                    );
                pieces.push(piece(
                    "meta",
                    ("mail-meta", mid as u64),
                    meta.into_any_element(),
                    fresh,
                ));
                if message.recipients_expanded {
                    let mut people = div().flex().flex_col().gap(px(3.0)).pt(px(6.0));
                    for (label, words) in recipient_rows(&message.message) {
                        people = people.child(
                            div()
                                .flex()
                                .flex_row()
                                .items_baseline()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_none()
                                        .w(px(26.0))
                                        .text_meta()
                                        .text_color(colors.soft)
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .text_body()
                                        .text_color(colors.ink)
                                        .child(words),
                                ),
                        );
                    }
                    let faded: AnyElement =
                        Appear::new(("mail-people", mid as u64), div().child(people))
                            .duration(QUICK)
                            .into_any_element();
                    pieces.push(
                        self.space
                            .glide(("mail-people", mid as u64), faded)
                            .ground(colors.bg)
                            .into_any_element(),
                    );
                }
                let text_wrap = div().mt(px(8.0)).child(message.text_view.clone());
                pieces.push(piece(
                    "text",
                    ("mail-text", mid as u64),
                    text_wrap.into_any_element(),
                    fresh,
                ));
                if message.fold_start.is_some() && !message.expanded {
                    let quote = div()
                        .id(("mail-quote-more", mid as usize))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(px(30.0))
                        .h(px(20.0))
                        .mt(px(2.0))
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .text_color(colors.soft)
                        .hover(move |style| style.bg(colors.fill).text_color(colors.ink))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.expand_quote(index, cx);
                        }))
                        .child(
                            gpui::svg()
                                .data(icons::ELLIPSIS)
                                .flex_none()
                                .size(px(14.0))
                                .text_color(colors.soft),
                        );
                    pieces.push(piece(
                        "quote",
                        ("mail-quote", mid as u64),
                        quote.into_any_element(),
                        fresh,
                    ));
                }
                if !message.message.attachments.is_empty() {
                    let mut pills = div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .gap(px(8.0))
                        .mt(px(10.0));
                    for attachment in &message.message.attachments {
                        let id = attachment.id;
                        let name = attachment.name.clone();
                        let busy = self.saving.contains(&id);
                        pills = pills.child(
                            div()
                                .id(("mail-attachment", id as usize))
                                .flex()
                                .flex_none()
                                .max_w_full()
                                .items_center()
                                .gap(px(7.0))
                                .h(px(32.0))
                                .px(px(10.0))
                                .rounded(px(6.0))
                                .border_1()
                                .border_color(colors.edge)
                                .bg(colors.btn)
                                .when(busy, |this| this.opacity(0.6))
                                .when(!busy, |this| {
                                    this.cursor_pointer()
                                        .hover(move |style| style.bg(colors.btn_over))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.save_attachment(id, name.clone(), cx);
                                        }))
                                })
                                .child(
                                    gpui::svg()
                                        .data(icons::PAPERCLIP)
                                        .flex_none()
                                        .size(px(13.0))
                                        .text_color(colors.soft),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_strong()
                                        .text_color(colors.ink)
                                        .child(attachment.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_meta()
                                        .text_color(colors.soft)
                                        .child(attachment_size(attachment.size)),
                                ),
                        );
                    }
                    pieces.push(piece(
                        "attachments",
                        ("mail-attach", mid as u64),
                        pills.into_any_element(),
                        fresh,
                    ));
                }
            }
            if let Some(latest) = thread.messages.last() {
                let reply_message = latest.message.clone();
                let reply = Button::new("mail-reply", "Reply")
                    .plain()
                    .icon(icons::REPLY)
                    .on_click(cx.listener(move |_this, _, _, cx| {
                        cx.emit(MailThreadEvent::Reply(Box::new(reply_message.clone())));
                    }));
                let forward_message = latest.message.clone();
                let forward = Button::new("mail-forward", "Forward")
                    .plain()
                    .icon(icons::FORWARD)
                    .on_click(cx.listener(move |_this, _, _, cx| {
                        cx.emit(MailThreadEvent::Forward(Box::new(forward_message.clone())));
                    }));
                let mut actions = div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.0))
                    .mt(px(16.0))
                    .child(reply);
                if has_more_than_one_other(&latest.message, &own) {
                    let all_message = latest.message.clone();
                    actions = actions.child(
                        Button::new("mail-reply-all", "Reply all")
                            .plain()
                            .icon(icons::REPLY_ALL)
                            .on_click(cx.listener(move |_this, _, _, cx| {
                                cx.emit(MailThreadEvent::ReplyAll(Box::new(all_message.clone())));
                            })),
                    );
                }
                actions = actions.child(forward);
                pieces.push(
                    self.space
                        .glide(("mail-actions", 0u64), actions)
                        .ground(colors.bg)
                        .into_any_element(),
                );
            }
        }
        let content = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(READING_WIDTH + 2.0 * SIDE_ROOM))
            .px(px(SIDE_ROOM))
            .pt(px(18.0))
            .pb(px(32.0))
            .children(pieces);
        let scrolling = div()
            .id(("mail-thread-scroll", entity))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(content);
        let framed = self.space.frame(self.scroll.offset(), scrolling);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(colors.bg)
            .text_color(colors.ink)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(16.0))
                    .h(px(54.0))
                    .px(px(SIDE_ROOM))
                    .border_b_1()
                    .border_color(colors.line)
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_title()
                            .text_color(colors.ink)
                            .child(subject),
                    )
                    .when(self.thread.is_some(), |this| {
                        let delete = Button::new("mail-thread-delete", "")
                            .quiet()
                            .icon_only(icons::TRASH_2)
                            .disabled(self.deleting)
                            .on_click(cx.listener(|this, _, _, cx| this.delete(cx)));
                        this.child(
                            div()
                                .id("mail-thread-delete-tip")
                                .flex_none()
                                .with_tooltip("Delete")
                                .child(delete),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .when(under, |this| this.flex_col())
                    .flex_1()
                    .min_h_0()
                    .child(self.room.probe(cx.weak_entity()))
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(framed)
                            .child(
                                div()
                                    .absolute()
                                    .bottom(px(16.0))
                                    .left(px(16.0))
                                    .right(px(16.0))
                                    .child(self.toasts.clone()),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .top_0()
                                    .bottom_0()
                                    .w(px(10.0))
                                    .child(Scrollbar::vertical(
                                        "mail-thread-scrollbar",
                                        &self.scroll,
                                    )),
                            ),
                    )
                    .when(self.beside.read(cx).visible(cx), |this| {
                        this.child(self.beside.clone())
                    }),
            );
        Appear::new(("mail-conv", self.conv_gen), root)
            .from(self.conv_from)
            .distance(12.0)
            .duration(OPEN)
            .skip(!self.conv_animate)
    }
}

/// Turns the thread the server sent into what the view shows, keeping the views and
/// opened parts of emails that did not change.
fn build_thread(
    found: MailThreadFound,
    own: &str,
    cx: &mut Context<MailThreadView>,
    mut old: HashMap<i64, ShownMessage>,
) -> ShownThread {
    let now = now_unix();
    let messages = found
        .messages
        .into_iter()
        .map(|message| {
            if let Some(previous) = old.remove(&message.id)
                && same_display(&previous.message, &message)
            {
                return ShownMessage {
                    sender: sender_name(&message.from, own),
                    recipients: recipient_summary(&message, own),
                    time: time_text(message.time, now),
                    text_view: previous.text_view,
                    message,
                    text: previous.text,
                    recipients_expanded: previous.recipients_expanded,
                    fold_start: previous.fold_start,
                    expanded: previous.expanded,
                };
            }
            let text = normalize_newlines(&message.text);
            let fold_start = quoted_start(&text);
            let shown = match fold_start {
                Some(offset) => text[..offset].trim_end(),
                None => text.as_str(),
            };
            let text_view = cx.new(|cx| MailText::new(shown, cx));
            ShownMessage {
                sender: sender_name(&message.from, own),
                recipients: recipient_summary(&message, own),
                time: time_text(message.time, now),
                text_view,
                message,
                text,
                recipients_expanded: false,
                fold_start,
                expanded: false,
            }
        })
        .collect();
    ShownThread {
        subject: found.subject,
        messages,
    }
}

/// Whether two versions of one email would look the same in the thread.
fn same_display(left: &MailMessage, right: &MailMessage) -> bool {
    left.from == right.from
        && left.to == right.to
        && left.cc == right.cc
        && left.bcc == right.bcc
        && left.subject == right.subject
        && left.text == right.text
        && left.time == right.time
        && left.attachments == right.attachments
}

/// Makes line breaks the same everywhere: `\r\n` and `\r` become `\n`.
fn normalize_newlines(text: &str) -> String {
    if text.contains('\r') {
        text.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        text.to_string()
    }
}

/// The current time in seconds since 1970.
fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}
