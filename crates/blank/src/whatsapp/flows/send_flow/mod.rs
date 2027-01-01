//! Sending a flow in a chat: the published ones, the message that goes with the chosen one, and
//! a phone that plays it.

mod draw;
mod reading;

use std::rc::Rc;

use blank_protocol::whatsapp::{FlowLine, Part, WhatsAppNews};
use blank_ui::TextInput;
use blank_whatsapp::{Content, Flow, Refusal, SendMessage, rules::flow::LONGEST_LABEL};
use gpui::{
    App, Context, Entity, EventEmitter, FocusHandle, Focusable, ScrollHandle, SharedString,
    Subscription, Task, Window, prelude::*,
};

use crate::whatsapp::{
    Frame, PlaceView,
    chats::Files,
    frame::first_why,
    parts::{
        FindEvent, FindField, FindKey, FormArea, FormFieldEvent, FormText, Pages, PagesEvent,
        Pictures,
    },
    write::{
        say::Sent,
        send::run,
        to_whom::{ToWhom, once_known},
    },
};

/// How high the field of the message is, and how much Meta takes in it.
const MESSAGE_HEIGHT: f32 = 118.0;
const LONGEST_MESSAGE: usize = 1024;

/// The fields. They need a window, so they are made when the dialog is first drawn.
struct Fields {
    find: Entity<FindField>,
    text: Entity<FormArea>,
    label: Entity<FormText>,
    _heard: [Subscription; 3],
}

/// The window that chooses a flow for one chat.
pub struct SendFlow {
    frame: Frame,
    focus: FocusHandle,
    list_focus: FocusHandle,
    chat: String,
    to: Option<ToWhom>,
    /// The id of the message the flow answers.
    answers: Option<String>,
    fields: Option<Fields>,
    pages: Entity<Pages>,
    rows: Vec<FlowLine>,
    /// How many are published, and how many of them the search leaves. Missing until they are
    /// read.
    published: Option<u64>,
    total: Option<u64>,
    chosen: Option<String>,
    /// The chosen flow with the words it goes out with, or the one before it until it is read.
    open: Option<Flow>,
    pictures: Pictures,
    /// The next page was reached with the keys: whether its first row is chosen, or its last.
    toward: Option<bool>,
    /// The page that is being read is shown from its top.
    from_top: bool,
    scroll: ScrollHandle,
    refused: Vec<Refusal>,
    known: Option<Subscription>,
    reading: Option<Task<()>>,
    list_read: Option<Task<()>>,
    flow_read: Option<Task<()>>,
    sending: Option<Task<()>>,
}

impl EventEmitter<Sent> for SendFlow {}

impl SendFlow {
    pub fn new(chat: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let pages = cx.new(|_| Pages::narrow());
        cx.subscribe(&pages, |this, _, _: &PagesEvent, cx| this.read_page(cx))
            .detach();
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        cx.observe(&files, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            frame,
            focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            chat,
            to: None,
            answers: None,
            fields: None,
            pages,
            rows: Vec::new(),
            published: None,
            total: None,
            chosen: None,
            open: None,
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            toward: None,
            from_top: false,
            scroll: ScrollHandle::new(),
            refused: Vec::new(),
            known: None,
            reading: None,
            list_read: None,
            flow_read: None,
            sending: None,
        };
        this.known = once_known(this.frame.store().cloned(), &mut this, cx, Self::read_chat);
        this.read_page(cx);
        this
    }

    /// Answers the message with this id.
    pub fn answering(mut self, message: Option<String>) -> Self {
        self.answers = message;
        self
    }

    fn make_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| FindField::new("Search flows", window, cx).width(292.0));
        let text = cx.new(|cx| FormArea::in_dialog(MESSAGE_HEIGHT, LONGEST_MESSAGE, window, cx));
        let set_up = |input: TextInput| input.with_max_length(LONGEST_LABEL);
        let label = cx.new(|cx| FormText::with_input(window, cx, set_up));
        let heard = [
            cx.subscribe(&find, |this, _, event, cx| match event {
                FindEvent::Changed => this.search(cx),
                FindEvent::Key(key) => this.key(*key, cx),
            }),
            cx.subscribe(&text, |this, text, event, cx| {
                let words = text.read(cx).text(cx).to_string();
                this.typed(event, |flow| &mut flow.text, words, cx);
            }),
            cx.subscribe(&label, |this, label, event, cx| {
                let words = label.read(cx).text(cx).to_string();
                this.typed(event, |flow| &mut flow.label, words, cx);
            }),
        ];
        if self.focus.is_focused(window) {
            let focus = find.focus_handle(cx);
            window.focus(&focus, cx);
        }
        self.fields = Some(Fields {
            find,
            text,
            label,
            _heard: heard,
        });
        self.fill_in(cx);
    }

    /// Takes what somebody wrote to go with the flow.
    fn typed(
        &mut self,
        event: &FormFieldEvent,
        place: fn(&mut Flow) -> &mut String,
        words: String,
        cx: &mut Context<Self>,
    ) {
        if *event == FormFieldEvent::Changed
            && let Some(written) = self.open.as_mut().map(place)
            && *written != words
        {
            *written = words;
            self.refused.clear();
            cx.notify();
        }
    }

    /// Writes the words of the flow into the fields.
    fn fill_in(&self, cx: &mut Context<Self>) {
        if let (Some(fields), Some(flow)) = (&self.fields, &self.open) {
            let (text, label) = (&flow.text, &flow.label);
            fields.text.update(cx, |field, cx| field.set_text(text, cx));
            let field = &fields.label;
            field.update(cx, |field, cx| field.set_text(label, cx));
        }
    }

    /// Chooses the flow of this name and reads the rest of it.
    fn choose(&mut self, name: String, cx: &mut Context<Self>) {
        if self.chosen.as_ref() != Some(&name) {
            self.chosen = Some(name.clone());
            self.refused.clear();
            self.read_flow(name, cx);
            cx.notify();
        }
    }

    /// Takes a key pressed in the search field or in the list.
    fn key(&mut self, key: FindKey, cx: &mut Context<Self>) {
        let down = match key {
            // While the list is read, another flow may be about to be chosen.
            FindKey::Enter if self.list_read.is_some() => return,
            FindKey::Enter => return self.send(cx),
            FindKey::Down => true,
            FindKey::Up => false,
        };
        let chosen = self.chosen.as_ref();
        let here = self.rows.iter().position(|line| Some(&line.name) == chosen);
        let next = match here {
            Some(at) if down => Some(at + 1),
            Some(at) => at.checked_sub(1),
            None => Some(0),
        };
        if let Some((at, line)) = next.and_then(|at| Some((at, self.rows.get(at)?))) {
            let name = line.name.clone();
            self.scroll.scroll_to_item(at);
            return self.choose(name, cx);
        }
        let before = self.pages.read(cx).offset();
        self.pages.update(cx, |pages, cx| pages.turn(down, cx));
        if self.pages.read(cx).offset() != before {
            self.toward = Some(down);
        }
    }

    /// The flow as it goes out, when nothing is missing.
    fn ready(&self) -> Option<&Flow> {
        let flow = self.open.as_ref()?;
        let whole = self.chosen.as_ref() == Some(&flow.name)
            && !flow.text.trim().is_empty()
            && !flow.label.trim().is_empty();
        (whole && self.to.is_some() && self.sending.is_none()).then_some(flow)
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let (Some(flow), Some(to)) = (self.ready(), &self.to) else {
            return;
        };
        let Some(store) = self.frame.store() else {
            return;
        };
        let message = SendMessage {
            to: to.chat.id.clone(),
            from: Some(to.chat.number.clone()),
            reply_to: self.answers.clone(),
            content: Some(Box::new(Content::Flow {
                text: flow.text.clone(),
                label: flow.label.clone(),
                flow: flow.name.clone(),
            })),
            ..SendMessage::default()
        };
        let sent = run::<SendMessage>(store, &message, cx);
        self.sending = Some(cx.spawn(async move |this, cx| {
            let refused = sent.await;
            this.update(cx, |this, cx| {
                this.sending = None;
                if refused.is_empty() {
                    cx.emit(Sent);
                    this.frame.close_dialog(cx);
                }
                this.refused = refused;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl PlaceView for SendFlow {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let fields = self.fields.as_ref();
        let find = fields.map(|fields| fields.find.focus_handle(cx));
        Some(find.unwrap_or_else(|| self.focus.clone()))
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Flows) {
            self.read(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.sending.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused)
    }

    fn has_words(&self) -> bool {
        true
    }
}
