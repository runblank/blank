//! The name people find a number by.

use blank_protocol::{
    call,
    whatsapp::{ByName, NumberFound, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles};
use blank_whatsapp::{
    Refusal, SetUsername,
    refusals::numbers::{no_username_yet, username_on_instagram, username_on_number},
    rules::numbers::{LONGEST_USERNAME, check_username},
};
use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, IntoElement, Render, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::{refused_words, seen::seen};
use crate::whatsapp::{
    Frame, PlaceView,
    chats::Files,
    frame::first_why,
    parts::{
        FormCell, FormFieldEvent, FormText, Help, Notice, NoticeSign, When, ask, form_page,
        form_section,
    },
    write::send::run,
};

const INSTAGRAM: &str = "https://www.instagram.com/";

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
    /// Why the name could not be had, until another one is typed.
    refused: Vec<Refusal>,
    /// What is being done at Meta.
    doing: Option<(Doing, Task<()>)>,
    reading: Option<Task<()>>,
    /// Where the photo of the business comes from.
    files: Entity<Files>,
    _heard: Subscription,
}

/// What a button of the page does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Doing {
    Saves,
    /// Takes the name from another number of the business.
    Moves,
    Removes,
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
            refused: Vec::new(),
            doing: None,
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
        let held = !self.is_open() || self.doing.is_some();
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
                self.refused.clear();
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

    /// Another number of the business that has this name.
    fn other_with(&self, name: &str, cx: &App) -> Option<String> {
        let standing = self.frame.store()?.read(cx).whatsapp()?;
        let name = name.to_ascii_lowercase();
        let mut others = standing.numbers.iter();
        let has = others.find(|other| {
            other.name != self.number && other.username.as_deref() == Some(name.as_str())
        });
        has.map(|other| other.name.clone())
    }

    /// Whether the name can be asked for, and everything that is said about it.
    fn stands(&self, cx: &App) -> Name {
        let typed = self.typed(cx);
        let wrong = check_username(&typed);
        let is_right = wrong.is_empty();
        let other = is_right.then(|| self.other_with(&typed, cx)).flatten();
        let on_instagram = username_on_instagram(&self.number).why;
        let of_name = self.refused.iter().filter(|one| one.at.is_some());
        let (on_instagram, refused): (Vec<&Refusal>, Vec<&Refusal>) =
            of_name.partition(|one| one.why == on_instagram);
        let on_instagram = !on_instagram.is_empty();
        let is_free = is_right && other.is_none() && !on_instagram && refused.is_empty();
        let is_now = self.now() == Some(typed.to_ascii_lowercase().as_str());
        let wrong = wrong
            .into_iter()
            .filter(|_| self.tried && !typed.is_empty());
        Name {
            wrong: wrong.chain(refused.into_iter().cloned()).collect(),
            shown: is_free.then(|| typed.clone()),
            can_save: is_free && !is_now && self.is_open(),
            other,
            on_instagram,
        }
    }

    /// Has Meta do it. A name that is saved closes the page.
    fn act(&mut self, doing: Doing, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().filter(|_| self.doing.is_none()) else {
            return;
        };
        let typed = self.typed(cx);
        let with = SetUsername {
            number: self.number.clone(),
            username: (doing != Doing::Removes).then_some(typed),
            move_here: doing == Doing::Moves,
        };
        let asked = run::<SetUsername>(store, &with, cx);
        self.refused.clear();
        let task = cx.spawn(async move |this, cx| {
            let refused = asked.await;
            this.update(cx, |this, cx| {
                this.doing = None;
                this.refused = refused;
                if this.refused.is_empty() && doing != Doing::Removes {
                    this.frame.back(cx);
                }
                this.hold_field(cx);
                this.read(cx);
                cx.notify();
            })
            .ok();
        });
        self.doing = Some((doing, task));
        self.hold_field(cx);
        cx.notify();
    }

    fn does(&self, what: Doing) -> bool {
        self.doing.as_ref().is_some_and(|(doing, _)| *doing == what)
    }
}

/// How the name in the field stands.
struct Name {
    wrong: Vec<Refusal>,
    /// The name as customers would see it, when nothing is known against it.
    shown: Option<String>,
    can_save: bool,
    /// The number of the business that has it.
    other: Option<String>,
    on_instagram: bool,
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

    /// The name belongs to the business already, with the button that helps.
    fn elsewhere(&self, name: &Name, cx: &mut Context<Self>) -> Option<Div> {
        let colors = cx.theme().colors;
        let (why, ink, button) = if let Some(other) = &name.other {
            let words = format!("Move it to {}", self.number);
            let take = Button::new("move-username", words)
                .working(self.does(Doing::Moves))
                .disabled(!self.is_open())
                .on_click(cx.listener(|this, _, _, cx| this.act(Doing::Moves, cx)));
            (username_on_number(other).why, colors.note_ink, take)
        } else if name.on_instagram {
            let open = Button::new("open-instagram", "Open Instagram");
            let open = open.on_click(|_, _, cx| cx.open_url(INSTAGRAM));
            (username_on_instagram(&self.number).why, colors.bad, open)
        } else {
            return None;
        };
        let words = div().mt(px(5.0)).text_meta().text_color(ink).child(why);
        let button = div().flex().child(button.plain());
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .mt(px(7.0))
                .child(words)
                .child(button),
        )
    }

    /// The names Meta keeps for the business, until one is in the field.
    fn reserved(&self, found: &NumberFound, cx: &mut Context<Self>) -> Option<FormCell> {
        let typed = self.typed(cx).to_ascii_lowercase();
        let names = found.username.reserved.iter();
        let free = names.filter(|name| found.username.now.is_none() && **name != typed);
        let rows = free.enumerate().map(|(at, name)| {
            let take = name.clone();
            let take = cx.listener(move |this, _, _, cx| this.fill(&take, cx));
            let button = Button::new(("use-reserved", at), "Use it").plain();
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.0))
                .h(px(32.0))
                .text_body()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("@{name}")),
                )
                .child(button.on_click(take))
        });
        let rows: Vec<Div> = rows.collect();
        let is_shown = self.is_open() && !rows.is_empty();
        is_shown.then(|| FormCell::new("Reserved for you by Meta").children(rows))
    }

    fn remove_button(&self, cx: &mut Context<Self>) -> Div {
        let remove = Button::new("remove-username", "Remove username")
            .plain()
            .working(self.does(Doing::Removes))
            .on_click(cx.listener(|this, _, _, cx| this.act(Doing::Removes, cx)));
        div().col_span(4).flex().mt(px(-4.0)).child(remove)
    }
}

impl PlaceView for UsernameView {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let save = Button::new("save-username", "Save")
            .working(self.does(Doing::Saves))
            .disabled(!self.stands(cx).can_save)
            .on_click(cx.listener(|this, _, _, cx| this.act(Doing::Saves, cx)));
        let refused = self.refused.iter().find(|one| one.at.is_none());
        let refused = refused.map(|one| refused_words(one, cx));
        let save = save.into_any_element();
        refused.into_iter().chain([save]).collect()
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let mine = |part| news.parts.contains(&part);
        if (mine(Part::Number) || mine(Part::Standing)) && self.doing.is_none() {
            self.read(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.doing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused)
    }

    fn has_words(&self) -> bool {
        true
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
        let field = div().children(field).children(self.elsewhere(&name, cx));
        let notice = self.notice(&found);
        let now = found.username.now.as_deref();
        let section = form_section(true, cx)
            .children(notice.map(|notice| div().col_span(4).child(notice)))
            .child(FormCell::new("Username").mistakes(&name.wrong).child(field))
            .children(self.reserved(&found, cx))
            .when(now.is_some(), |this| this.child(self.remove_button(cx)));
        let tick = found.number.blue_tick;
        let username = name.shown.as_deref().or(now);
        page.child(form_page().child(section))
            .child(seen(&found, tick, username, &self.files, cx))
    }
}
