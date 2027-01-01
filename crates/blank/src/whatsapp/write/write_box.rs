//! The box under a chat, where a message is written. What somebody was writing stays in each
//! chat until it is sent.

use std::{
    mem,
    time::{Duration, Instant},
};

use blank_protocol::{
    call,
    whatsapp::{Chat, Group, InChat, Number},
};
use blank_ui::{LongTextInput, LongTextInputEvent};
use blank_whatsapp::{
    Content,
    rules::message::{LONGEST_BODY, LONGEST_TEXT, check},
    stops,
};
use gpui::{
    App, AppContext, Context, Entity, Focusable, SharedString, Subscription, Task, Window, px,
};

use super::{
    drafts::{Draft, Drafts, Key},
    plus_menu::{Offers, PlusMenu},
    recording::Recording,
    upload::Uploads,
};
use crate::{
    cloud_file::now_secs,
    whatsapp::{Frame, Somebody, call::name, chats::Quoted, parts::EmojiMenu},
};

/// WhatsApp shows that somebody types for about this long after it was told.
const TYPING_SHOWS: Duration = Duration::from_secs(20);
/// The emoji of the box.
const EMOJI: [[&str; 6]; 2] = [
    ["😊", "🙏", "👍", "🎉", "❤️", "😂"],
    ["😮", "😢", "👋", "✅", "📍", "📅"],
];

/// The box under the open chat. Chats holds one and tells it which chat is open.
pub struct WriteBox {
    pub(super) frame: Frame,
    /// Whose drafts stand in the box.
    whose: String,
    /// The open chat, once it was read.
    pub(super) chat: Option<Chat>,
    /// The group, when it is the chat of one.
    pub(super) group: Option<Group>,
    /// Who to write to when there is no chat with them yet.
    pub(super) new: Option<Somebody>,
    /// The field for the words. It is made with the first picture of the box.
    pub(super) words: Option<Entity<LongTextInput>>,
    pub(super) recording: Option<Entity<Recording>>,
    pub(super) uploads: Entity<Uploads>,
    pub(super) emoji: Entity<EmojiMenu>,
    pub(super) menu: Entity<PlusMenu>,
    /// The microphone can't be used.
    pub(super) no_microphone: bool,
    /// The field gets the keys with the next picture of the box.
    pub(super) hold: bool,
    pub(super) choosing: Option<Task<()>>,
    typing_told: Option<Instant>,
    _heard: Vec<Subscription>,
}

impl WriteBox {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let uploads = Drafts::uploads(frame.store(), cx);
        let emoji = cx.new(|cx| EmojiMenu::new(28.0, cx).with(EMOJI));
        let menu = cx.new(PlusMenu::new);
        let whose = frame.store().map(|store| store.read(cx).whose());
        let mut heard = vec![
            cx.observe(&uploads, |_, _, cx| cx.notify()),
            cx.subscribe(&menu, Self::add),
            cx.observe_global::<Drafts>(Self::draft_changed),
        ];
        // A recording that runs when the box is closed stays in the box, and is never sent.
        heard.push(cx.on_release(|this, cx| {
            if let Some(key) = this.key() {
                this.keep_recording(key, cx);
            }
        }));
        heard.extend(frame.store().map(|store| {
            cx.observe(store, |this, store, cx| {
                let whose = store.read(cx).whose();
                if whose != this.whose {
                    let before = this.key();
                    this.whose = whose;
                    this.turn(before, cx);
                }
            })
        }));
        Self {
            frame,
            whose: whose.unwrap_or_default(),
            chat: None,
            group: None,
            new: None,
            words: None,
            recording: None,
            uploads,
            emoji,
            menu,
            no_microphone: false,
            hold: false,
            choosing: None,
            typing_told: None,
            _heard: heard,
        }
    }

    /// Takes the chat that is open, each time it was read, or somebody to write to for the
    /// first time. Neither while another chat is on its way.
    pub fn set_chat(&mut self, chat: Option<Chat>, new: Option<Somebody>, cx: &mut Context<Self>) {
        let before = self.key();
        let with = |chat: &Option<Chat>| {
            let chat = chat.as_ref()?;
            Some((chat.number.clone(), chat.phone.clone()?))
        };
        let new_with = (self.new.as_ref()).map(|new| (new.number.clone(), new.phone.clone()));
        let was_with = new_with.or_else(|| with(&self.chat));
        let same_person = was_with.is_some() && was_with == with(&chat);
        self.chat = chat;
        self.new = new;
        let key = self.key();
        if before == key {
            cx.notify();
            return;
        }
        if let (true, Some(before), Some(key)) = (same_person, &before, &key) {
            // There is a chat with them after all, or another one took theirs in, so what was
            // written belongs to it.
            let mut draft = Draft::default();
            Drafts::change(before, cx, |here| draft = mem::take(here));
            Drafts::give_back(key, draft, cx);
            self.show_draft(cx);
            cx.notify();
        } else {
            self.turn(before, cx);
        }
    }

    /// Puts away what stood in the box for `before`, and takes out what is kept for the chat
    /// and the person it is for now.
    fn turn(&mut self, before: Option<Key>, cx: &mut Context<Self>) {
        if let Some(before) = before {
            self.keep_recording(before, cx);
        }
        self.recording = None;
        self.no_microphone = false;
        self.choosing = None;
        self.typing_told = None;
        self.show_draft(cx);
        cx.notify();
    }

    /// Takes the group whose chat is open.
    pub fn set_group(&mut self, group: Option<Group>, cx: &mut Context<Self>) {
        self.group = group;
        cx.notify();
    }

    /// Answers a message of the open chat.
    pub fn answer(&mut self, message: SharedString, quoted: Quoted, cx: &mut Context<Self>) {
        if let Some(key) = self.key() {
            Drafts::change(&key, cx, |draft| draft.answers = Some((message, quoted)));
        }
        self.hold = true;
        cx.notify();
    }

    /// What the words of the open chat are kept under.
    pub(super) fn key(&self) -> Option<Key> {
        let new = self.new.as_ref();
        let chat = self.chat.as_ref().map(|chat| chat.id.clone());
        let chat = chat.or_else(|| new.map(|new| format!("{} {}", new.number, new.phone)))?;
        let whose = self.whose.clone();
        Some(Key { whose, chat })
    }

    /// What a function takes as the one it writes to.
    pub(super) fn to(&self) -> Option<String> {
        let new = self.new.as_ref().map(|new| new.phone.clone());
        self.chat.as_ref().map(|chat| chat.id.clone()).or(new)
    }

    /// What the person or the group is called.
    pub(super) fn name(&self) -> String {
        match (&self.chat, &self.new) {
            (Some(chat), _) => name(&chat.person, chat.phone.as_deref()),
            (None, Some(new)) => name(&new.name, Some(&new.phone)),
            (None, None) => String::new(),
        }
    }

    /// The name of the number the chat is on.
    pub(super) fn from(&self) -> String {
        let new = self.new.as_ref().map(|new| new.number.clone());
        let chat = self.chat.as_ref().map(|chat| chat.number.clone());
        chat.or(new).unwrap_or_default()
    }

    /// Whether anything can be written now.
    pub(super) fn is_open(&self) -> bool {
        let until = self.chat.as_ref().and_then(|chat| chat.can_write_until);
        until.is_some_and(|until| until > now_secs() as i64)
    }

    /// Whether the business writes here without a template although the 24 hours are over.
    pub(super) fn without_template(&self) -> bool {
        let allowed = (self.chat.as_ref()).is_some_and(|chat| chat.without_template);
        allowed && !self.is_open()
    }

    /// What the menu of the paper clip offers in this chat.
    pub(super) fn offers(&self, cx: &App) -> Offers {
        let from = self.from();
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let mut numbers = standing.into_iter().flat_map(|standing| &standing.numbers);
        let number: Option<&Number> = numbers.find(|number| number.name == from);
        Offers {
            group: self.chat.as_ref().is_some_and(|chat| chat.is_group),
            few: self.without_template(),
            call_button: number.is_some_and(|number| number.can_call),
            asks_number: self.chat.as_ref().is_some_and(|chat| chat.phone.is_none()),
            payment: number.is_some_and(|number| number.phone.starts_with("+91")),
        }
    }

    /// The field for the words, made when it is needed first.
    pub(super) fn field(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<LongTextInput> {
        if let Some(words) = &self.words {
            return words.clone();
        }
        let words = cx.new(|cx| {
            LongTextInput::new(window, cx)
                .unboxed(px(18.0))
                .with_line_height(18.0)
                .with_max_lines(5)
                .submit_on_enter()
                .escape_leaves_text()
        });
        let heard = cx.subscribe(&words, |this, _, event, cx| match event {
            LongTextInputEvent::Changed => this.typed(cx),
            LongTextInputEvent::Submitted(_) => this.send(cx),
            LongTextInputEvent::Cancelled => {}
        });
        self._heard.push(heard);
        let heard = cx.subscribe_in(&self.emoji, window, |this, _, emoji, window, cx| {
            if let Some(words) = this.words.clone() {
                words.update(cx, |words, cx| words.insert(emoji.0, window, cx));
                window.focus(&words.focus_handle(cx), cx);
            }
        });
        self._heard.push(heard);
        self.words = Some(words.clone());
        self.show_draft(cx);
        words
    }

    /// What was written in this chat and not sent yet.
    pub(super) fn draft<'a>(&self, cx: &'a App) -> Option<&'a Draft> {
        Drafts::of(&self.key()?, cx)
    }

    /// Puts what was being written in this chat into the field.
    fn show_draft(&mut self, cx: &mut Context<Self>) {
        let draft = self.draft(cx).map(|draft| draft.words.clone());
        if let Some(words) = &self.words {
            words.update(cx, |words, cx| {
                words.set_text(draft.unwrap_or_default(), cx)
            });
        }
    }

    /// Takes what was written or sent in this chat in another box, such as on a record, and
    /// what came back into it.
    fn draft_changed(&mut self, cx: &mut Context<Self>) {
        let words = self.draft(cx).map_or("", |draft| draft.words.trim());
        if self.words.is_some() && self.key().is_some() && words != self.text(cx).trim() {
            self.show_draft(cx);
        }
        cx.notify();
    }

    pub(super) fn text(&self, cx: &App) -> String {
        let words = self.words.as_ref();
        words.map_or_else(String::new, |words| words.read(cx).text().to_string())
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if let Some(key) = self.key() {
            let words = self.draft(cx).map_or("", |draft| &draft.words);
            if words != text {
                self.tell_typing(&text, cx);
                Drafts::change(&key, cx, |draft| {
                    draft.words = text;
                    draft.refused.clear();
                });
            }
        }
        cx.notify();
    }

    /// Lets the customer see that somebody types, as long as the words can be sent.
    fn tell_typing(&mut self, text: &str, cx: &mut Context<Self>) {
        let told = self.typing_told;
        let shows = told.is_some_and(|told| told.elapsed() < TYPING_SHOWS);
        let (Some(store), Some(chat)) = (self.frame.store(), &self.chat) else {
            return;
        };
        if shows || text.trim().is_empty() || !self.is_open() {
            return;
        }
        let chat = InChat {
            chat: chat.id.clone(),
        };
        let told = store
            .read(cx)
            .whatsapp_ask::<call::WhatsAppTyping>(chat, cx);
        if let Some(told) = told {
            self.typing_told = Some(Instant::now());
            told.detach();
        }
    }

    /// The message as it stands in the box.
    fn content(&self, cx: &App) -> Content {
        let draft = self.draft(cx);
        draft.map_or_else(|| Draft::default().content(), Draft::content)
    }

    /// How many letters are too many, when it is another number than everywhere else.
    pub(super) fn too_long(&self, cx: &App) -> Option<(usize, usize)> {
        let file = self.draft(cx).is_some_and(|draft| draft.file.is_some());
        let most = match file || self.without_template() {
            true => LONGEST_BODY,
            false => LONGEST_TEXT,
        };
        let letters = self.text(cx).trim().chars().count();
        (letters > most).then_some((letters, most))
    }

    pub(super) fn can_send(&self, cx: &App) -> bool {
        if let Some(recording) = &self.recording {
            return !recording.read(cx).is_empty();
        }
        self.too_long(cx).is_none() && !stops(&check(&self.content(cx)))
    }
}
