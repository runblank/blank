//! The name people find a number by.

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound, Part, WhatsAppNews},
};
use blank_whatsapp::{
    Refusal,
    refusals::numbers::no_username_yet,
    rules::numbers::{LONGEST_USERNAME, check_username},
};
use gpui::{
    App, Context, Entity, IntoElement, Render, Subscription, Task, Window, div, prelude::*,
};

use super::seen::seen;
use crate::whatsapp::{
    Frame, PlaceView,
    chats::Files,
    parts::{
        FormCell, FormFieldEvent, FormText, Help, Notice, NoticeSign, When, ask, form_page,
        form_section,
    },
};

/// How many letters are typed before the page says what is wrong with them.
const SPEAKS_AFTER: usize = 2;

/// The username of one number.
pub struct UsernameView {
    frame: Frame,
    number: String,
    /// How the number stands, once the server has said.
    found: Option<NumberFound>,
    /// Where the name is typed, made when the window first draws the page.
    field: Option<(Entity<FormText>, Subscription)>,
    /// The name is far enough to say what is wrong with it.
    tried: bool,
    reading: Option<Task<()>>,
    /// Where the photo of the business comes from.
    files: Entity<Files>,
    _heard: Subscription,
}

impl UsernameView {
    pub fn new(number: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let heard = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            number,
            found: None,
            field: None,
            tried: false,
            reading: None,
            files,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let name = self.number.clone();
        let take = |this: &mut Self, found: Option<NumberFound>, cx: &mut Context<Self>| {
            let before = this.now().unwrap_or_default().to_string();
            this.found = found;
            // A name somebody is typing stays.
            if this.typed(cx) == before {
                this.show_now(cx);
            }
            this.hold_field(cx);
            cx.notify();
        };
        let asked = ask::<call::WhatsAppNumber, _>(&self.frame, ByName { name }, cx, take);
        self.reading = asked;
    }

    /// The username the number has.
    fn now(&self) -> Option<&str> {
        self.found.as_ref()?.username.now.as_deref()
    }

    /// The name in the field.
    fn typed(&self, cx: &App) -> String {
        let field = self.field.as_ref();
        let text = field.map(|(field, _)| field.read(cx).text(cx).trim());
        text.unwrap_or_default().to_string()
    }

    /// Puts the username the number has into the field.
    fn show_now(&self, cx: &mut Context<Self>) {
        let now = self.now().unwrap_or_default().to_string();
        self.fill(&now, cx);
    }

    fn fill(&self, name: &str, cx: &mut Context<Self>) {
        if let Some((field, _)) = &self.field {
            field.update(cx, |field, cx| field.set_text(name, cx));
        }
    }

    /// Whether Meta takes a name for this number now.
    fn is_open(&self) -> bool {
        let usernames = self.found.as_ref().map(|found| &found.username);
        usernames.is_some_and(|name| name.allowed && name.locked_until.is_none())
    }

    fn hold_field(&self, cx: &mut Context<Self>) {
        let held = !self.is_open();
        if let Some((field, _)) = &self.field {
            field.update(cx, |field, cx| field.set_disabled(held, cx));
        }
    }

    fn make_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = cx.new(|cx| {
            let field = FormText::counted(LONGEST_USERNAME, window, cx);
            field.starts_with("@").with_joined_start()
        });
        let heard = cx.subscribe(&field, |this, _, event, cx| this.heard_field(event, cx));
        self.field = Some((field, heard));
        self.show_now(cx);
        self.hold_field(cx);
    }

    fn heard_field(&mut self, event: &FormFieldEvent, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        match event {
            FormFieldEvent::Changed => {
                // The @ stands in front of the field, also when somebody pastes one.
                if let Some(name) = typed.strip_prefix('@') {
                    return self.fill(name, cx);
                }
                // A name that has only begun lacks letters and nothing else.
                let has_begun = typed.chars().count() <= SPEAKS_AFTER;
                let is_fine = has_begun && check_username(&typed).len() < 2;
                self.tried = !typed.is_empty() && (self.tried || !is_fine);
            }
            FormFieldEvent::Left => self.tried |= !typed.is_empty(),
            _ => {}
        }
        cx.notify();
    }

    /// What is wrong with the name, once it is far enough to say so.
    fn stands(&self, cx: &App) -> Name {
        let typed = self.typed(cx);
        let wrong = check_username(&typed);
        let is_right = wrong.is_empty();
        let wrong = wrong
            .into_iter()
            .filter(|_| self.tried && !typed.is_empty());
        Name {
            wrong: wrong.collect(),
            shown: is_right.then(|| typed.clone()),
        }
    }
}

/// How the name in the field stands.
struct Name {
    wrong: Vec<Refusal>,
    /// The name as customers would see it, when nothing is known against it.
    shown: Option<String>,
}

impl UsernameView {
    /// Why Meta takes no name now.
    fn notice(&self, found: &NumberFound) -> Option<Notice> {
        if !found.username.allowed {
            let verify = Help::Verify.button(&self.frame);
            return Some(Notice::new(no_username_yet().why).button(verify));
        }
        let again = When::at(found.username.locked_until?).full_date();
        let words = format!(
            "Meta allows 2 changes in 14 days, and you've used both. You can change it again on \
             {again}."
        );
        Some(Notice::new(words).sign(NoticeSign::Clock))
    }
}

impl PlaceView for UsernameView {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let mine = |part| news.parts.contains(&part);
        if mine(Part::Number) || mine(Part::Standing) {
            self.read(cx);
        }
    }
}

impl Render for UsernameView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div().flex().flex_1().min_h_0();
        let Some(found) = self.found.clone() else {
            return page;
        };
        if self.field.is_none() {
            self.make_field(window, cx);
        }
        let name = self.stands(cx);
        let field = self.field.as_ref().map(|(field, _)| field.clone());
        if let Some(field) = &field {
            let bad = !name.wrong.is_empty();
            field.update(cx, |field, cx| field.set_bad(bad, cx));
        }
        let field = div().children(field);
        let notice = self.notice(&found);
        let now = found.username.now.as_deref();
        let section = form_section(true, cx)
            .children(notice.map(|notice| div().col_span(4).child(notice)))
            .child(FormCell::new("Username").mistakes(&name.wrong).child(field));
        let tick = found.number.blue_tick;
        let username = name.shown.as_deref().or(now);
        page.child(form_page().child(section))
            .child(seen(&found, tick, username, &self.files, cx))
    }
}
