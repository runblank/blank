//! The writing window that floats at the bottom right over the app.

use std::path::PathBuf;

use blank_protocol::{
    Failure, MOST_ATTACHMENT_BYTES, MailAttachment, MailMessage, MailOutAttachment, MailParty,
    MailSendOf, MailSent, code,
};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, LongTextInput, LongTextInputEvent, TextInput, TextInputEvent, TextStyles, TooltipExt,
    icons,
    motion::{Leave, OPEN, Side},
    sizes,
};
use gpui::{
    AnyElement, App, BoxShadow, ClickEvent, Context, Div, Entity, EventEmitter, ExternalPaths,
    FocusHandle, Focusable, IntoElement, KeyBinding, PathPromptOptions, Render, Stateful,
    Subscription, Window, div, prelude::*, px, svg,
};

use crate::actions::{Dismiss, FormActivate, FormNext, FormPrev};
use crate::cloud_time::{clock_text, full_date_text, local_time};
use crate::store::Store;

/// The width of the writing window.
const WIDTH: f32 = 520.0;
/// The width of the column the labels of the fields sit in.
const LABEL_WIDTH: f32 = 60.0;
/// The shortest height of the body of a letter.
const BODY_MIN_HEIGHT: f32 = 120.0;
/// The most lines the body shows before it scrolls.
const BODY_MAX_LINES: usize = 12;

/// What is already filled in when the writing window opens. Every part may be empty.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct MailDraft {
    /// Who it goes to.
    pub to: Vec<MailParty>,
    /// Who is copied.
    pub cc: Vec<MailParty>,
    /// Who is copied without the others seeing.
    pub bcc: Vec<MailParty>,
    /// The subject line.
    pub subject: String,
    /// The words of the email.
    pub text: String,
    /// The email in Blank this one replies to.
    pub reply_to: Option<i64>,
    /// The email in Blank this one forwards.
    pub forward: Option<i64>,
    /// The attachments of a forwarded email: shown by name, not removable.
    pub files: Vec<MailAttachment>,
}

/// What the writing window tells the window that holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MailWriteEvent {
    /// The writing window was closed.
    Closed,
    /// The email was sent, in the thread with this id.
    Sent(i64),
}

impl EventEmitter<MailWriteEvent> for MailWriteView {}

/// Which address field an address is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AddressField {
    To,
    Cc,
    Bcc,
}

/// One address in a field, and whether it looks right.
struct AddressEntry {
    party: MailParty,
    valid: bool,
    /// The words the small label shows.
    label: String,
}

/// One file the person added to the email.
struct AttachedFile {
    name: String,
    bytes: Vec<u8>,
}

/// The controls of an open writing window.
struct WriteControls {
    to: Entity<TextInput>,
    cc: Entity<TextInput>,
    bcc: Entity<TextInput>,
    subject: Entity<TextInput>,
    body: Entity<LongTextInput>,
    _events: Vec<Subscription>,
}

/// What the confirmation asks about.
enum Confirm {
    /// Close the window and throw the email away.
    Close,
    /// Open the email in this draft and throw the current one away.
    Switch(MailDraft),
}

/// The draft open in the writing window.
struct WriteState {
    draft: MailDraft,
    to: Vec<AddressEntry>,
    cc: Vec<AddressEntry>,
    bcc: Vec<AddressEntry>,
    show_cc: bool,
    show_bcc: bool,
    files: Vec<AttachedFile>,
    controls: Option<WriteControls>,
    notice: Option<&'static str>,
    sending: bool,
    confirm: Option<Confirm>,
    /// Whether the next render gives the keyboard to the first empty field.
    focus_first: bool,
}

impl WriteState {
    /// The entries of `field`.
    fn entries(&self, field: AddressField) -> &[AddressEntry] {
        match field {
            AddressField::To => &self.to,
            AddressField::Cc => &self.cc,
            AddressField::Bcc => &self.bcc,
        }
    }

    /// The entries of `field`, to change.
    fn entries_mut(&mut self, field: AddressField) -> &mut Vec<AddressEntry> {
        match field {
            AddressField::To => &mut self.to,
            AddressField::Cc => &mut self.cc,
            AddressField::Bcc => &mut self.bcc,
        }
    }

    /// The input of `field`.
    fn input(&self, field: AddressField) -> Option<Entity<TextInput>> {
        let controls = self.controls.as_ref()?;
        Some(match field {
            AddressField::To => controls.to.clone(),
            AddressField::Cc => controls.cc.clone(),
            AddressField::Bcc => controls.bcc.clone(),
        })
    }

    /// All the bytes of every attachment the email will carry.
    fn attachment_bytes(&self) -> u64 {
        let forwarded = self
            .draft
            .files
            .iter()
            .fold(0u64, |all, file| all.saturating_add(file.size));
        self.files.iter().fold(forwarded, |all, file| {
            all.saturating_add(file.bytes.len() as u64)
        })
    }
}

/// The writing window that floats at the bottom right over the app.
pub struct MailWriteView {
    /// The workspace's store, once the window has handed it over.
    store: Option<Entity<Store>>,
    /// The draft being written, while the window is open or fading away.
    state: Leave<WriteState>,
    /// Counts the drafts opened, so an answer for an older one is left out.
    generation: u64,
}

impl MailWriteView {
    /// A writing window that is closed.
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.bind_keys([
            KeyBinding::new("tab", FormNext, Some("MailWrite")),
            KeyBinding::new("shift-tab", FormPrev, Some("MailWrite")),
            KeyBinding::new("cmd-enter", FormActivate, Some("MailWrite")),
            KeyBinding::new("ctrl-enter", FormActivate, Some("MailWrite")),
            KeyBinding::new("escape", Dismiss, Some("MailWrite")),
        ]);
        Self {
            store: None,
            state: Leave::new().distance(12.0).appear(16.0, OPEN),
            generation: 0,
        }
    }

    /// Hands the view the workspace's store, so it can send the email.
    pub fn set_store(&mut self, store: Entity<Store>, cx: &mut Context<Self>) {
        if self.store.as_ref() != Some(&store) {
            self.store = Some(store);
            cx.notify();
        }
    }

    /// Opens the writing window with `draft` filled in.
    pub fn open(&mut self, draft: MailDraft, cx: &mut Context<Self>) {
        if self.state.is_open() && self.has_written(cx) {
            if let Some(state) = self.state.get_mut() {
                state.confirm = Some(Confirm::Switch(draft));
            }
            cx.notify();
            return;
        }
        self.load(draft, cx);
    }

    /// Puts `draft` in the window, replacing whatever was there.
    fn load(&mut self, draft: MailDraft, cx: &mut Context<Self>) {
        self.generation = self.generation.wrapping_add(1);
        let to = draft.to.iter().map(entry_from_party).collect();
        let cc = draft.cc.iter().map(entry_from_party).collect();
        let bcc = draft.bcc.iter().map(entry_from_party).collect();
        self.state.show(WriteState {
            show_cc: !draft.cc.is_empty(),
            show_bcc: !draft.bcc.is_empty(),
            draft,
            to,
            cc,
            bcc,
            files: Vec::new(),
            controls: None,
            notice: None,
            sending: false,
            confirm: None,
            focus_first: true,
        });
        cx.notify();
    }

    /// Whether anything in the open draft is not the way it was opened.
    fn has_written(&self, cx: &App) -> bool {
        let Some(state) = self.state.get() else {
            return false;
        };
        if !state.files.is_empty() {
            return true;
        }
        if !same_parties(&entry_parties(&state.to), &state.draft.to)
            || !same_parties(&entry_parties(&state.cc), &state.draft.cc)
            || !same_parties(&entry_parties(&state.bcc), &state.draft.bcc)
        {
            return true;
        }
        if let Some(controls) = &state.controls {
            if !controls.to.read(cx).text().trim().is_empty()
                || !controls.cc.read(cx).text().trim().is_empty()
                || !controls.bcc.read(cx).text().trim().is_empty()
            {
                return true;
            }
            if controls.subject.read(cx).text() != state.draft.subject
                || controls.body.read(cx).text() != state.draft.text
            {
                return true;
            }
        }
        false
    }

    /// Closes the window, forgets the draft and tells the window.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.state.is_open() {
            self.generation = self.generation.wrapping_add(1);
            self.state.close(cx);
            window.blur(cx);
            cx.emit(MailWriteEvent::Closed);
            cx.notify();
        }
    }

    /// Asks before closing when something was written, or closes at once.
    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.state.is_open() {
            return;
        }
        if self.has_written(cx) {
            if let Some(state) = self.state.get_mut() {
                state.confirm = Some(Confirm::Close);
            }
            cx.notify();
        } else {
            self.close(window, cx);
        }
    }

    /// Creates the text controls of the open draft once, when it is first drawn.
    fn ensure_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.state.get_mut() else {
            return;
        };
        if state.controls.is_some() {
            return;
        }
        let to = cx.new(|cx| TextInput::new(window, cx));
        let cc = cx.new(|cx| TextInput::new(window, cx));
        let bcc = cx.new(|cx| TextInput::new(window, cx));
        let subject = cx.new(|cx| TextInput::new(window, cx));
        let text = state.draft.text.clone();
        let subject_text = state.draft.subject.clone();
        let body = cx.new(|cx| {
            LongTextInput::new(window, cx)
                .with_text(text)
                .with_max_lines(BODY_MAX_LINES)
                .unboxed(px(BODY_MIN_HEIGHT))
        });
        subject.update(cx, |input, cx| input.set_text(subject_text, cx));
        let mut events = Vec::new();
        events.push(cx.subscribe(&to, |this, _, event: &TextInputEvent, cx| {
            this.address_event(AddressField::To, event, cx)
        }));
        events.push(cx.subscribe(&cc, |this, _, event: &TextInputEvent, cx| {
            this.address_event(AddressField::Cc, event, cx)
        }));
        events.push(cx.subscribe(&bcc, |this, _, event: &TextInputEvent, cx| {
            this.address_event(AddressField::Bcc, event, cx)
        }));
        events.push(cx.subscribe_in(
            &body,
            window,
            |this, _, event: &LongTextInputEvent, window, cx| match event {
                LongTextInputEvent::Submitted(_) => this.send(cx),
                LongTextInputEvent::Cancelled => this.request_close(window, cx),
                LongTextInputEvent::Changed => {}
            },
        ));
        state.controls = Some(WriteControls {
            to,
            cc,
            bcc,
            subject,
            body,
            _events: events,
        });
    }

    /// Takes a change to one of the address fields.
    fn address_event(
        &mut self,
        field: AddressField,
        event: &TextInputEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextInputEvent::Changed => self.take_finished_addresses(field, cx),
            TextInputEvent::Submitted(_) => {
                self.commit_addresses(field, cx);
            }
        }
    }

    /// Moves the addresses a person finished with a comma, semicolon or line break out of
    /// the field and into small labels, leaving what is still being typed.
    fn take_finished_addresses(&mut self, field: AddressField, cx: &mut Context<Self>) {
        let Some(state) = self.state.get() else {
            return;
        };
        let Some(input) = state.input(field) else {
            return;
        };
        let text = input.read(cx).text().to_string();
        let (tokens, rest) = split_address_tokens(&text);
        if tokens.is_empty() {
            return;
        }
        if let Some(state) = self.state.get_mut() {
            for token in tokens {
                state.entries_mut(field).push(entry_from_token(&token));
            }
            state.notice = None;
        }
        input.update(cx, |input, cx| input.set_text(rest, cx));
        cx.notify();
    }

    /// Turns everything typed in one address field into labels and clears the field.
    fn commit_addresses(&mut self, field: AddressField, cx: &mut Context<Self>) {
        let Some(state) = self.state.get() else {
            return;
        };
        let Some(input) = state.input(field) else {
            return;
        };
        let text = input.read(cx).text().to_string();
        let (mut tokens, rest) = split_address_tokens(&text);
        if !rest.is_empty() {
            tokens.push(rest);
        }
        if tokens.is_empty() {
            return;
        }
        if let Some(state) = self.state.get_mut() {
            for token in tokens {
                state.entries_mut(field).push(entry_from_token(&token));
            }
            state.notice = None;
        }
        input.update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }

    /// Turns what is typed in every address field into labels.
    fn commit_all_addresses(&mut self, cx: &mut Context<Self>) {
        for field in [AddressField::To, AddressField::Cc, AddressField::Bcc] {
            self.commit_addresses(field, cx);
        }
    }

    /// Takes one address label away.
    fn remove_address(&mut self, field: AddressField, index: usize, cx: &mut Context<Self>) {
        if let Some(state) = self.state.get_mut() {
            let entries = state.entries_mut(field);
            if index < entries.len() {
                entries.remove(index);
                state.notice = None;
                cx.notify();
            }
        }
    }

    /// Shows the Cc field and gives it the keyboard.
    fn show_cc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.reveal_field(AddressField::Cc, cx);
        if let Some(handle) = handle {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// Shows the Bcc field and gives it the keyboard.
    fn show_bcc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.reveal_field(AddressField::Bcc, cx);
        if let Some(handle) = handle {
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// Shows one of the two quiet address fields.
    fn reveal_field(&mut self, field: AddressField, cx: &App) -> Option<FocusHandle> {
        let state = self.state.get_mut()?;
        match field {
            AddressField::Cc => state.show_cc = true,
            AddressField::Bcc => state.show_bcc = true,
            AddressField::To => {}
        }
        state.input(field).map(|input| input.focus_handle(cx))
    }

    /// Asks the system for files to attach.
    fn choose_files(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = asked.await {
                this.update(cx, |this, cx| {
                    if this.generation == generation {
                        this.add_paths(paths, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Takes files dropped on the window.
    fn files_dropped(
        &mut self,
        paths: &ExternalPaths,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if !self.state.is_open() {
            return;
        }
        self.add_paths(paths.paths().to_vec(), cx);
    }

    /// Reads files from disk and adds them when they fit.
    fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let generation = self.generation;
        let read = cx.background_spawn(async move {
            paths
                .into_iter()
                .filter_map(|path| {
                    let name = path.file_name()?.to_string_lossy().into_owned();
                    let bytes = std::fs::read(&path).ok()?;
                    Some((name, bytes))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let loaded = read.await;
            this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.add_loaded_files(loaded, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Adds the files read from disk while they fit under the limit.
    fn add_loaded_files(&mut self, loaded: Vec<(String, Vec<u8>)>, cx: &mut Context<Self>) {
        let Some(state) = self.state.get_mut() else {
            return;
        };
        let mut too_big = false;
        let mut added = false;
        for (name, bytes) in loaded {
            let total = state.attachment_bytes().saturating_add(bytes.len() as u64);
            if total > MOST_ATTACHMENT_BYTES {
                too_big = true;
                continue;
            }
            state.files.push(AttachedFile { name, bytes });
            added = true;
        }
        if too_big {
            state.notice = Some(TOO_BIG);
        } else if added {
            state.notice = None;
        }
        cx.notify();
    }

    /// Takes one file the person added away.
    fn remove_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(state) = self.state.get_mut()
            && index < state.files.len()
        {
            state.files.remove(index);
            state.notice = None;
            cx.notify();
        }
    }

    /// The fields the keyboard moves through with Tab, in order.
    fn tab_order(&self, cx: &App) -> Vec<FocusHandle> {
        let Some(state) = self.state.get() else {
            return Vec::new();
        };
        let Some(controls) = &state.controls else {
            return Vec::new();
        };
        let mut handles = vec![controls.to.focus_handle(cx)];
        if state.show_cc {
            handles.push(controls.cc.focus_handle(cx));
        }
        if state.show_bcc {
            handles.push(controls.bcc.focus_handle(cx));
        }
        handles.push(controls.subject.focus_handle(cx));
        handles.push(controls.body.focus_handle(cx));
        handles
    }

    /// Moves the keyboard to the next or the previous field, wrapping round.
    fn move_focus(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.commit_all_addresses(cx);
        let handles = self.tab_order(cx);
        if handles.is_empty() {
            return;
        }
        let current = handles.iter().position(|handle| handle.is_focused(window));
        let next = match (current, backwards) {
            (Some(index), false) => (index + 1) % handles.len(),
            (Some(index), true) => (index + handles.len() - 1) % handles.len(),
            (None, false) => 0,
            (None, true) => handles.len() - 1,
        };
        window.focus(&handles[next], cx);
    }

    /// Tab moves to the next field.
    fn on_next_focus(&mut self, _: &FormNext, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .state
            .get()
            .is_some_and(|state| state.confirm.is_none())
        {
            self.move_focus(false, window, cx);
        }
        cx.stop_propagation();
    }

    /// Shift+Tab moves to the field before.
    fn on_prev_focus(&mut self, _: &FormPrev, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .state
            .get()
            .is_some_and(|state| state.confirm.is_none())
        {
            self.move_focus(true, window, cx);
        }
        cx.stop_propagation();
    }

    /// Cmd+Enter or Ctrl+Enter sends the email.
    fn on_activate(&mut self, _: &FormActivate, _window: &mut Window, cx: &mut Context<Self>) {
        if self
            .state
            .get()
            .is_some_and(|state| state.confirm.is_none())
        {
            self.send(cx);
        }
        cx.stop_propagation();
    }

    /// Esc keeps writing when asked, or asks before closing.
    fn on_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(state) = self.state.get_mut()
            && state.confirm.take().is_some()
        {
            cx.notify();
        } else {
            self.request_close(window, cx);
        }
        cx.stop_propagation();
    }

    /// Sends the email if its addresses and attachments are in order.
    fn send(&mut self, cx: &mut Context<Self>) {
        if self
            .state
            .get()
            .is_none_or(|state| state.sending || state.confirm.is_some())
        {
            return;
        }
        self.commit_all_addresses(cx);
        let ask = {
            let Some(state) = self.state.get_mut() else {
                return;
            };
            state.notice = None;
            let bad_address = state.to.is_empty()
                || state.to.iter().any(|entry| !entry.valid)
                || state.cc.iter().any(|entry| !entry.valid)
                || state.bcc.iter().any(|entry| !entry.valid);
            if bad_address {
                state.notice = Some(CHECK_ADDRESSES);
                cx.notify();
                return;
            }
            if state.attachment_bytes() > MOST_ATTACHMENT_BYTES {
                state.notice = Some(TOO_BIG);
                cx.notify();
                return;
            }
            let (subject, text) = match &state.controls {
                Some(controls) => (
                    controls.subject.read(cx).text().trim().to_string(),
                    controls.body.read(cx).text().to_string(),
                ),
                None => (state.draft.subject.clone(), state.draft.text.clone()),
            };
            let attachments = state
                .files
                .iter()
                .map(|file| MailOutAttachment {
                    name: file.name.clone(),
                    bytes: base64_encode(&file.bytes),
                })
                .collect();
            let ask = MailSendOf {
                to: entry_parties(&state.to),
                cc: entry_parties(&state.cc),
                bcc: entry_parties(&state.bcc),
                subject,
                text,
                attachments,
                reply_to: state.draft.reply_to,
                forward: state.draft.forward,
            };
            state.sending = true;
            ask
        };
        cx.notify();
        let generation = self.generation;
        let asked = self
            .store
            .clone()
            .and_then(|store| store.read(cx).mail_send(ask, cx));
        match asked {
            Some(asked) => {
                cx.spawn(async move |this, cx| {
                    let result = asked.await;
                    this.update(cx, |this, cx| {
                        if this.generation == generation {
                            this.send_finished(result, cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
            None => {
                if self.generation == generation {
                    self.send_finished(Err(anyhow::anyhow!("the workspace is not open")), cx);
                }
            }
        }
    }

    /// Takes the answer to sending the email.
    fn send_finished(&mut self, result: anyhow::Result<MailSent>, cx: &mut Context<Self>) {
        match result {
            Ok(MailSent { thread }) => {
                self.state.close(cx);
                self.generation = self.generation.wrapping_add(1);
                cx.emit(MailWriteEvent::Sent(thread));
                cx.notify();
            }
            Err(error) => {
                let maybe_sent = error
                    .downcast_ref::<Failure>()
                    .is_some_and(|failure| failure.code == code::MAYBE_SENT);
                if let Some(state) = self.state.get_mut() {
                    state.sending = false;
                    state.notice = Some(if maybe_sent {
                        MAYBE_SENT_WORDS
                    } else {
                        NOT_SENT
                    });
                    cx.notify();
                }
            }
        }
    }

    /// Takes the choice made in the confirmation.
    fn confirm_discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.state.get_mut().and_then(|state| state.confirm.take()) else {
            return;
        };
        match confirm {
            Confirm::Close => self.close(window, cx),
            Confirm::Switch(draft) => self.load(draft, cx),
        }
    }

    /// Keeps the draft open after the confirmation was shown.
    fn confirm_keep(&mut self, cx: &mut Context<Self>) {
        if let Some(state) = self.state.get_mut() {
            state.confirm = None;
            cx.notify();
        }
    }

    /// Gives the keyboard to the first empty field of a newly opened draft.
    fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.state.get_mut() else {
            return;
        };
        if !state.focus_first {
            return;
        }
        state.focus_first = false;
        let Some(controls) = &state.controls else {
            return;
        };
        let empty_to = state.to.is_empty() && controls.to.read(cx).text().trim().is_empty();
        let empty_cc =
            state.show_cc && state.cc.is_empty() && controls.cc.read(cx).text().trim().is_empty();
        let empty_bcc = state.show_bcc
            && state.bcc.is_empty()
            && controls.bcc.read(cx).text().trim().is_empty();
        let empty_subject = controls.subject.read(cx).text().trim().is_empty();
        let empty_body = controls.body.read(cx).text().trim().is_empty();
        let handle = if empty_to {
            controls.to.focus_handle(cx)
        } else if empty_cc {
            controls.cc.focus_handle(cx)
        } else if empty_bcc {
            controls.bcc.focus_handle(cx)
        } else if empty_subject {
            controls.subject.focus_handle(cx)
        } else if empty_body {
            controls.body.focus_handle(cx)
        } else {
            controls.to.focus_handle(cx)
        };
        window.focus(&handle, cx);
    }

    /// Draws one address field with its labels and its input.
    fn address_field(
        field: AddressField,
        state: &WriteState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors;
        let controls = state.controls.as_ref();
        let input = match (field, controls) {
            (AddressField::To, Some(controls)) => controls.to.clone(),
            (AddressField::Cc, Some(controls)) => controls.cc.clone(),
            (AddressField::Bcc, Some(controls)) => controls.bcc.clone(),
            _ => return div().into_any_element(),
        };
        let mut labels = Vec::new();
        for (index, entry) in state.entries(field).iter().enumerate() {
            let (border, text_color, background) = if entry.valid {
                (colors.edge, colors.ink, colors.fill)
            } else {
                (colors.bad, colors.bad, colors.bad_fill)
            };
            let id = match field {
                AddressField::To => ("mail-write-to-remove", index),
                AddressField::Cc => ("mail-write-cc-remove", index),
                AddressField::Bcc => ("mail-write-bcc-remove", index),
            };
            let remove = div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(14.0))
                .rounded(px(2.0))
                .cursor_pointer()
                .hover(move |style| style.bg(colors.hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.remove_address(field, index, cx)
                }))
                .child(svg().data(icons::X).size(px(10.0)).text_color(text_color));
            labels.push(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(4.0))
                    .h(px(22.0))
                    .pl(px(7.0))
                    .pr(px(4.0))
                    .rounded(px(sizes::CORNER_SMALL))
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .text_meta()
                    .text_color(text_color)
                    .child(entry.label.clone())
                    .child(remove),
            );
        }
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .flex_wrap()
            .items_center()
            .gap(px(4.0))
            .children(labels)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(120.0))
                    .h(px(22.0))
                    .child(input),
            )
            .into_any_element()
    }

    /// Draws the files the email will carry.
    fn files(state: &WriteState, cx: &mut Context<Self>) -> Option<AnyElement> {
        if state.draft.files.is_empty() && state.files.is_empty() {
            return None;
        }
        let colors = cx.theme().colors;
        let mut rows = Vec::new();
        for file in &state.draft.files {
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_meta()
                            .text_color(colors.ink)
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(size_text(file.size)),
                    ),
            );
        }
        for (index, file) in state.files.iter().enumerate() {
            let remove =
                div()
                    .id(("mail-write-file-remove", index))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(16.0))
                    .rounded(px(2.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(colors.hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.remove_file(index, cx)
                    }))
                    .child(svg().data(icons::X).size(px(11.0)).text_color(colors.soft));
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_meta()
                            .text_color(colors.ink)
                            .child(file.name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_meta()
                            .text_color(colors.soft)
                            .child(size_text(file.bytes.len() as u64)),
                    )
                    .child(remove),
            );
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .px(px(16.0))
                .pb(px(8.0))
                .children(rows)
                .into_any_element(),
        )
    }

    /// Draws the card while a confirmation asks whether to throw the draft away.
    fn confirm_body(cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(16.0))
            .child(
                div()
                    .text_body()
                    .text_color(cx.theme().colors.ink)
                    .child("Discard this email?"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Button::new("mail-write-discard", "Discard")
                            .danger()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.confirm_discard(window, cx)
                            })),
                    )
                    .child(
                        Button::new("mail-write-keep", "Keep writing")
                            .plain()
                            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                                this.confirm_keep(cx)
                            })),
                    ),
            )
            .into_any_element()
    }

    /// Draws the card while the email is being written.
    fn write_body(state: &WriteState, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let label_style = |text: &'static str| {
            div()
                .flex_none()
                .w(px(LABEL_WIDTH))
                .text_body()
                .text_color(colors.soft)
                .child(text)
        };
        let Some(controls) = state.controls.as_ref() else {
            return div().into_any_element();
        };
        let subject_input = controls.subject.clone();
        let body_input = controls.body.clone();
        let show_cc = state.show_cc;
        let show_bcc = state.show_bcc;
        let to_field = Self::address_field(AddressField::To, state, cx);
        let cc_field = Self::address_field(AddressField::Cc, state, cx);
        let bcc_field = Self::address_field(AddressField::Bcc, state, cx);

        let mut body = div().flex().flex_col().w_full();

        let mut to_row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(16.0))
            .py(px(7.0))
            .border_b_1()
            .border_color(colors.line)
            .child(label_style("To"))
            .child(to_field);
        if !show_cc {
            to_row = to_row.child(small_button("mail-write-cc", "Cc", cx));
        }
        if !show_bcc {
            to_row = to_row.child(small_button("mail-write-bcc", "Bcc", cx));
        }
        body = body.child(to_row);

        if show_cc {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(16.0))
                    .py(px(7.0))
                    .border_b_1()
                    .border_color(colors.line)
                    .child(label_style("Cc"))
                    .child(cc_field),
            );
        }
        if show_bcc {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .px(px(16.0))
                    .py(px(7.0))
                    .border_b_1()
                    .border_color(colors.line)
                    .child(label_style("Bcc"))
                    .child(bcc_field),
            );
        }
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(16.0))
                .py(px(7.0))
                .border_b_1()
                .border_color(colors.line)
                .child(label_style("Subject"))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .h(px(22.0))
                        .child(subject_input),
                ),
        );
        body = body.child(
            div()
                .flex()
                .flex_col()
                .px(px(16.0))
                .py(px(12.0))
                .child(body_input),
        );
        if let Some(files) = Self::files(state, cx) {
            body = body.child(files);
        }
        if let Some(notice) = state.notice {
            body = body.child(
                div()
                    .px(px(16.0))
                    .pb(px(6.0))
                    .text_meta()
                    .text_color(colors.bad)
                    .child(notice),
            );
        }
        let sending = state.sending;
        let attach = div()
            .id("mail-write-attach-tip")
            .with_tooltip("Attach a file")
            .child(
                Button::new("mail-write-attach", "")
                    .quiet()
                    .icon_only(icons::PAPERCLIP)
                    .on_click(
                        cx.listener(|this, _: &ClickEvent, _window, cx| this.choose_files(cx)),
                    ),
            );
        let footer = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .px(px(16.0))
            .pt(px(4.0))
            .pb(px(14.0))
            .child(
                Button::new("mail-write-send", if sending { "Sending" } else { "Send" })
                    .working(sending)
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| this.send(cx))),
            )
            .child(attach);
        body = body.child(footer);
        body.into_any_element()
    }
}

impl MailWriteView {
    /// Draws the writing card, taking nothing while `open` is false.
    fn card(state: &WriteState, open: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let title = if state.draft.forward.is_some() {
            "Forward"
        } else if state.draft.reply_to.is_some() {
            "Reply"
        } else {
            "New email"
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(16.0))
            .py(px(12.0))
            .border_b_1()
            .border_color(colors.line)
            .child(div().text_name().child(title))
            .child(
                Button::new("mail-write-close", "")
                    .quiet()
                    .icon_only(icons::X)
                    .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                        this.request_close(window, cx)
                    })),
            );
        let confirming = state.confirm.is_some();
        let inner = if confirming {
            Self::confirm_body(cx)
        } else {
            Self::write_body(state, cx)
        };
        div()
            .id(("mail-write", cx.entity_id()))
            .occlude()
            .when(open, |this| {
                this.key_context("MailWrite")
                    .on_drop(cx.listener(Self::files_dropped))
                    .on_action(cx.listener(Self::on_next_focus))
                    .on_action(cx.listener(Self::on_prev_focus))
                    .on_action(cx.listener(Self::on_activate))
                    .on_action(cx.listener(Self::on_dismiss))
            })
            .w(px(WIDTH))
            .flex()
            .flex_col()
            .rounded(px(sizes::CORNER_CONTAINER))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.raise)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(7.0), colors.shade).blur_radius(px(20.0)),
            ])
            .text_body()
            .text_color(colors.ink)
            .child(header)
            .child(inner)
    }
}

impl Render for MailWriteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.state.is_open() {
            self.ensure_controls(window, cx);
            self.take_focus(window, cx);
        }
        let view = {
            let state = &mut self.state;
            state.draw("mail-write-leave", Side::Below, |state, open| {
                Self::card(state, open, cx)
            })
        };
        match view {
            Some(view) => view.into_any_element(),
            None => div().into_any_element(),
        }
    }
}

/// A small quiet text button such as `Cc` or `Bcc` that shows its field.
fn small_button(
    id: &'static str,
    label: &'static str,
    cx: &mut Context<MailWriteView>,
) -> impl IntoElement {
    let colors = cx.theme().colors;
    let field = if id == "mail-write-cc" {
        AddressField::Cc
    } else {
        AddressField::Bcc
    };
    div()
        .id(id)
        .flex_none()
        .px(px(5.0))
        .py(px(2.0))
        .rounded(px(sizes::CORNER_SMALL))
        .text_meta()
        .text_color(colors.soft)
        .cursor_pointer()
        .hover(move |style| style.bg(colors.hover).text_color(colors.ink))
        .on_click(
            cx.listener(move |this, _: &ClickEvent, window, cx| match field {
                AddressField::Cc => this.show_cc(window, cx),
                AddressField::Bcc => this.show_bcc(window, cx),
                AddressField::To => {}
            }),
        )
        .child(label)
}

/// Makes an address label from a party given in a draft.
fn entry_from_party(party: &MailParty) -> AddressEntry {
    let valid = valid_address(&party.address);
    let name = party
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let label = if valid {
        match name {
            Some(name) => name.to_string(),
            None => party.address.clone(),
        }
    } else if let Some(name) = name {
        format!("{name} <{}>", party.address)
    } else {
        party.address.clone()
    };
    AddressEntry {
        party: MailParty {
            name: name.map(str::to_string),
            address: party.address.trim().to_string(),
        },
        valid,
        label,
    }
}

/// Reads one typed address as a label, marking it wrong when it does not look right.
fn entry_from_token(token: &str) -> AddressEntry {
    let raw = token.trim();
    let (name, address) = parse_party(raw);
    let valid = valid_address(&address);
    let label = if valid {
        match &name {
            Some(name) if !name.is_empty() => name.clone(),
            _ => address.clone(),
        }
    } else {
        raw.to_string()
    };
    AddressEntry {
        party: MailParty { name, address },
        valid,
        label,
    }
}

/// Splits `Name <address>` into its name and address.
fn parse_party(raw: &str) -> (Option<String>, String) {
    let trimmed = raw.trim();
    if trimmed.ends_with('>')
        && let Some(open) = trimmed.rfind('<')
    {
        let address = trimmed[open + 1..trimmed.len() - 1].trim().to_string();
        let mut name = trimmed[..open].trim().to_string();
        if name.len() >= 2 && name.starts_with('"') && name.ends_with('"') {
            name = name[1..name.len() - 1].to_string();
        }
        let name = name.trim();
        let name = if name.is_empty() {
            None
        } else {
            Some(name.to_string())
        };
        return (name, address);
    }
    (None, trimmed.to_string())
}

/// Splits typed addresses on commas, semicolons and line breaks, keeping what is still
/// being typed after the last one.
fn split_address_tokens(text: &str) -> (Vec<String>, String) {
    let mut tokens = Vec::new();
    let mut start = 0usize;
    let mut in_quotes = false;
    let mut angles = 0u32;
    for (index, ch) in text.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            '<' if !in_quotes => angles += 1,
            '>' if !in_quotes => angles = angles.saturating_sub(1),
            ',' | ';' | '\n' | '\r' if !in_quotes && angles == 0 => {
                let token = text[start..index].trim();
                if !token.is_empty() {
                    tokens.push(token.to_string());
                }
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    let rest = text[start..].trim().to_string();
    (tokens, rest)
}

/// Whether `address` looks like one address that could be written to.
pub(crate) fn valid_address(address: &str) -> bool {
    let address = address.trim();
    if address.is_empty()
        || address.chars().any(|ch| {
            ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>' | ',' | ';' | '"')
        })
    {
        return false;
    }
    let mut parts = address.split('@');
    let Some(local) = parts.next() else {
        return false;
    };
    let Some(domain) = parts.next() else {
        return false;
    };
    if parts.next().is_some() || local.is_empty() || domain.is_empty() {
        return false;
    }
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return false;
    }
    if domain.starts_with('.') || domain.ends_with('.') || domain.contains("..") {
        return false;
    }
    domain.contains('.') && domain.split('.').all(|label| !label.is_empty())
}

/// The parties of a field's labels, in order.
fn entry_parties(entries: &[AddressEntry]) -> Vec<MailParty> {
    entries.iter().map(|entry| entry.party.clone()).collect()
}

/// Whether two lists of people name the same people in the same order.
fn same_parties(left: &[MailParty], right: &[MailParty]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|(a, b)| {
            a.address.trim().eq_ignore_ascii_case(b.address.trim())
                && a.name.as_deref().map(str::trim) == b.name.as_deref().map(str::trim)
        })
}

/// Whether `party` is the person whose mailbox this is.
fn is_own(party: &MailParty, own_address: &str) -> bool {
    let own = own_address.trim();
    !own.is_empty() && party.address.trim().eq_ignore_ascii_case(own)
}

/// Adds `party` to `list` unless someone at that address is already there.
fn push_unique(list: &mut Vec<MailParty>, party: &MailParty) {
    let address = party.address.trim();
    if address.is_empty()
        || list
            .iter()
            .any(|other| other.address.trim().eq_ignore_ascii_case(address))
    {
        return;
    }
    list.push(MailParty {
        name: party
            .name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string),
        address: address.to_string(),
    });
}

/// The subject of a reply: one `Re: ` before it.
fn reply_subject(subject: &str) -> String {
    without_prefix(subject, &["re:"])
}

/// The subject of a forward: one `Fwd: ` before it.
fn forward_subject(subject: &str) -> String {
    without_prefix(subject, &["fwd:"])
}

/// Puts one prefix before `subject`, taking away earlier ones of the same kind.
fn without_prefix(subject: &str, prefixes: &[&str]) -> String {
    let label = if prefixes
        .first()
        .is_some_and(|prefix| prefix.starts_with("fwd"))
    {
        "Fwd"
    } else {
        "Re"
    };
    let mut rest = subject.trim_start();
    loop {
        let lowered = rest.to_ascii_lowercase();
        let Some(prefix) = prefixes.iter().find(|prefix| lowered.starts_with(**prefix)) else {
            break;
        };
        rest = rest[prefix.len()..].trim_start();
    }
    format!("{label}: {rest}")
}

/// A person as a forwarded header line shows them.
fn party_text(party: &MailParty) -> String {
    match party
        .name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(name) => format!("{name} <{}>", party.address),
        None => party.address.clone(),
    }
}

/// A moment as a forwarded header line shows it.
fn moment_text(unix: i64) -> String {
    let local = local_time(unix, None);
    format!(
        "{} at {}",
        full_date_text(local.day),
        clock_text(local.hour, local.minute)
    )
}

/// A reply to `message`, sent from `own_address`.
pub fn reply_draft(message: &MailMessage, own_address: &str) -> MailDraft {
    let mut to = Vec::new();
    if is_own(&message.from, own_address) {
        for party in &message.to {
            if !is_own(party, own_address) {
                push_unique(&mut to, party);
            }
        }
        if to.is_empty() {
            for party in &message.cc {
                if !is_own(party, own_address) {
                    push_unique(&mut to, party);
                }
            }
        }
    } else {
        push_unique(&mut to, &message.from);
    }
    MailDraft {
        to,
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: reply_subject(&message.subject),
        text: String::new(),
        reply_to: Some(message.id),
        forward: None,
        files: Vec::new(),
    }
}

/// A reply to everyone on `message`, sent from `own_address`.
pub fn reply_all_draft(message: &MailMessage, own_address: &str) -> MailDraft {
    let mut to = Vec::new();
    let mut cc = Vec::new();
    if !is_own(&message.from, own_address) {
        push_unique(&mut to, &message.from);
    }
    for party in &message.to {
        if !is_own(party, own_address) {
            push_unique(&mut to, party);
        }
    }
    for party in &message.cc {
        if is_own(party, own_address)
            || to.iter().any(|other| {
                other
                    .address
                    .trim()
                    .eq_ignore_ascii_case(party.address.trim())
            })
        {
            continue;
        }
        push_unique(&mut cc, party);
    }
    MailDraft {
        to,
        cc,
        bcc: Vec::new(),
        subject: reply_subject(&message.subject),
        text: String::new(),
        reply_to: Some(message.id),
        forward: None,
        files: Vec::new(),
    }
}

/// A forward of `message`, with its words, who wrote it, when and its attachments.
pub fn forward_draft(message: &MailMessage) -> MailDraft {
    let text = format!(
        "From: {}\nDate: {}\nSubject: {}\n\n{}",
        party_text(&message.from),
        moment_text(message.time),
        message.subject,
        message.text
    );
    MailDraft {
        to: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
        subject: forward_subject(&message.subject),
        text,
        reply_to: None,
        forward: Some(message.id),
        files: message.attachments.clone(),
    }
}

/// A file size in the shortest words that still tell it apart.
fn size_text(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    if bytes < KB {
        format!("{bytes} B")
    } else if bytes < MB {
        let value = bytes as f64 / KB as f64;
        if value < 10.0 {
            format!("{value:.1} KB")
        } else {
            format!("{value:.0} KB")
        }
    } else {
        let value = bytes as f64 / MB as f64;
        if value < 10.0 {
            format!("{value:.1} MB")
        } else {
            format!("{value:.0} MB")
        }
    }
}

/// The bytes of `bytes` written as base64.
pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        out.push(TABLE[(first >> 2) as usize] as char);
        out.push(TABLE[(((first & 0x03) << 4) | (second >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((second & 0x0f) << 2) | (third >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(third & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// The words under the card when it has something to tell.
const CHECK_ADDRESSES: &str = "Check the addresses.";
/// The words when too much is attached.
const TOO_BIG: &str = "Attachments can be 20 MB in all.";
/// The words when sending did not work.
const NOT_SENT: &str = "Not sent. Try again.";
/// The words when nobody can tell whether the email went out.
const MAYBE_SENT_WORDS: &str = "This may have been sent. Look in Sent before you try again.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_split_by_commas_semicolons_breaks_and_names() {
        let (tokens, rest) = split_address_tokens(
            "Sam Carter <sam@example.com>, bad; \"Doe, Jane\" <jane@example.org>\nnext@example.net",
        );
        assert_eq!(
            tokens,
            vec![
                "Sam Carter <sam@example.com>",
                "bad",
                "\"Doe, Jane\" <jane@example.org>",
            ]
        );
        assert_eq!(rest, "next@example.net");
        let sam = entry_from_token("Sam Carter <sam@example.com>");
        assert!(sam.valid);
        assert_eq!(sam.party.name.as_deref(), Some("Sam Carter"));
        assert_eq!(sam.party.address, "sam@example.com");
        let jane = entry_from_token("\"Doe, Jane\" <jane@example.org>");
        assert!(jane.valid);
        assert_eq!(jane.party.name.as_deref(), Some("Doe, Jane"));
        assert!(!entry_from_token("bad").valid);
        assert!(!valid_address("a@@b.com"));
        assert!(!valid_address("a@b"));
    }
}
