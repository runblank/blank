//! The WhatsApp chats with the person a record is about.

use blank_core::{ActionTemplate, ActionWhatsApp, Filter, ListQuery, Sheet};
use blank_protocol::{
    call,
    whatsapp::{ChatLine, ListOf, Part, Standing, TemplateOf, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::Button;
use blank_whatsapp::rules::address::full_phone;
use gpui::{
    AnyElement, App, Context, Entity, IntoElement, Render, Subscription, Task, Window, canvas, div,
    prelude::*, px,
};

use crate::{
    store::StoreEvent,
    whatsapp::{
        Frame, Place, Somebody,
        chats::{OpenChat, OpenChatEvent, Who},
        write::choose_template::ChooseTemplate,
    },
};

/// How many chats show first, and how many more each press of `Show more` adds.
const PART: usize = 3;
/// The most chats that are looked for.
const MOST: u64 = 50;
/// How high a chat is when the workspace doesn't say, and the least that leaves room for
/// messages over the box.
const HEIGHT: f32 = 420.0;
const LEAST_HEIGHT: f32 = 260.0;

/// Opens what an action that writes on WhatsApp is for: the template it names, over what the
/// window shows, or the chat. Without a number of the business that is connecting one.
pub(crate) fn write_to(whom: &ActionWhatsApp, frame: &Frame, cx: &mut App) {
    let standing = frame.store().and_then(|store| store.read(cx).whatsapp());
    let phone = standing.and_then(|standing| phone_of(&whom.to, standing));
    let number = standing.and_then(|standing| standing.numbers.first());
    let number = number.map(|number| number.name.clone());
    let (Some(phone), Some(number), Some(template)) = (phone.clone(), number, &whom.template)
    else {
        return frame.open(Place::Chats { chat: phone }, cx);
    };
    let ActionTemplate { name, language } = template.clone();
    let somebody = Somebody {
        name: String::new(),
        phone: phone.clone(),
        number,
    };
    let dialog = cx.new(|cx| {
        ChooseTemplate::new(phone.clone(), frame.clone(), cx)
            .writing_to(Some(somebody))
            .starting_with(TemplateOf { name, language })
    });
    frame.open_dialog(Place::ChooseTemplate { chat: phone }, dialog, cx);
}

/// A record's phone number in the form a chat keeps it in. Written without a country, it is
/// one of the country of the business.
fn phone_of(written: &str, standing: &Standing) -> Option<String> {
    let own = standing.numbers.first()?;
    full_phone(written, &own.phone)
}

/// The WhatsApp chats with the phone numbers of a record, the newest first. Each is the open
/// chat of WhatsApp.
pub struct SheetWhatsApp {
    frame: Frame,
    /// The phone numbers as they are written in the record.
    written: Vec<String>,
    /// The same in the form a chat keeps them in. None until the business has a number.
    phones: Vec<String>,
    chats: Vec<Shown>,
    /// How many of them show.
    most: usize,
    height: f32,
    /// How WhatsApp stood when it was last looked at.
    standing: Option<Standing>,
    reading: Option<Task<()>>,
    /// Something changed while the chats were read, so they have to be read once more.
    stale: bool,
    _heard: Vec<Subscription>,
}

/// One chat on the record.
struct Shown {
    phone: String,
    /// The chat's id. Missing while nobody has written yet.
    chat: Option<String>,
    /// The chat itself. It needs a window, so it is made when it is first drawn.
    open: Option<(Entity<OpenChat>, Subscription)>,
}

impl SheetWhatsApp {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let heard = frame.store().map(|store| {
            [
                cx.subscribe(store, |this, _, event: &StoreEvent, cx| {
                    if let StoreEvent::WhatsApp(news) = event {
                        this.heard(news, cx);
                    }
                }),
                cx.observe(store, |this, store, cx| {
                    // Without an answer of the server everything stays as it was.
                    let standing = store.read(cx).whatsapp();
                    if standing.is_some() && this.standing.as_ref() != standing {
                        this.standing = standing.cloned();
                        this.find_phones(cx);
                        for open in this.open_chats() {
                            open.update(cx, |open, cx| open.standing_changed(cx));
                        }
                    }
                }),
            ]
        });
        let standing = frame.store().and_then(|store| store.read(cx).whatsapp());
        Self {
            standing: standing.cloned(),
            _heard: heard.into_iter().flatten().collect(),
            frame,
            written: Vec::new(),
            phones: Vec::new(),
            chats: Vec::new(),
            most: PART,
            height: HEIGHT,
            reading: None,
            stale: false,
        }
    }

    /// Takes the phone numbers of a record as it was read now.
    pub fn show(&mut self, sheet: &Sheet, cx: &mut Context<Self>) {
        let parts = sheet.layout.iter().flat_map(|layout| &layout.rows);
        let mut parts = parts.flatten();
        let part = parts.find(|part| part.kind_name() == "whatsapp");
        let height = part.and_then(|part| part.height);
        self.height = height.map_or(HEIGHT, |height| height.value().max(LEAST_HEIGHT));
        if self.written != sheet.whatsapp {
            self.written = sheet.whatsapp.clone();
            self.find_phones(cx);
        }
        cx.notify();
    }

    /// Whether there is nothing to show.
    pub fn is_empty(&self) -> bool {
        self.chats.is_empty()
    }

    /// Closes the topmost thing that is open in a chat. Returns whether there was one.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let mut open = self.open_chats().into_iter();
        open.any(|open| open.update(cx, |open, cx| open.dismiss(cx)))
    }

    fn open_chats(&self) -> Vec<Entity<OpenChat>> {
        let open = self.chats.iter().filter_map(|shown| shown.open.as_ref());
        open.map(|(open, _)| open.clone()).collect()
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        for open in self.open_chats() {
            open.update(cx, |open, cx| open.heard(news, cx));
        }
        if news.parts.contains(&Part::Chats) {
            self.read(cx);
        }
    }

    /// Brings the record's numbers into the form of a chat, and looks for their chats when
    /// they are other ones than before.
    fn find_phones(&mut self, cx: &mut Context<Self>) {
        let mut phones = Vec::new();
        for written in &self.written {
            let phone = self
                .standing
                .as_ref()
                .and_then(|now| phone_of(written, now));
            if let Some(phone) = phone.filter(|phone| !phones.contains(phone)) {
                phones.push(phone);
            }
        }
        if phones != self.phones {
            self.phones = phones;
            let here = &self.phones;
            self.chats.retain(|shown| here.contains(&shown.phone));
            self.read(cx);
            cx.notify();
        }
    }

    /// Reads which chats there are, once at a time.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            self.stale = true;
            return;
        }
        if self.phones.is_empty() {
            return;
        }
        let with = Filter {
            column: "phone".to_string(),
            keep: self.phones.clone(),
            from: None,
            to: None,
        };
        let asked = ListOf {
            find: ListQuery {
                filters: vec![with],
                ..ListQuery::default()
            },
            from: 0,
            count: MOST,
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let asked = store.and_then(|store| store.whatsapp_ask::<call::WhatsAppChats>(asked, cx));
        self.reading = asked.map(|asked| {
            cx.spawn(async move |this, cx| {
                let found = asked.await;
                this.update(cx, |this, cx| {
                    this.reading = None;
                    if let Ok(found) = found {
                        this.take(found.rows, cx);
                    }
                    if std::mem::take(&mut this.stale) {
                        this.read(cx);
                    }
                })
                .ok();
            })
        });
    }

    /// Puts the chats that weren't here yet on top, the newest first. The others keep their
    /// places while the record is open. Whoever has no chat yet gets an empty one.
    fn take(&mut self, found: Vec<ChatLine>, cx: &mut Context<Self>) {
        let mut new = Vec::new();
        for ChatLine {
            id, phone, number, ..
        } in found
        {
            let here = |shown: &Shown| shown.chat.as_ref() == Some(&id);
            let Some(phone) = phone.filter(|phone| self.phones.contains(phone)) else {
                continue;
            };
            if self.chats.iter().any(here) {
                continue;
            }
            let empty = |shown: &&mut Shown| shown.chat.is_none() && shown.phone == phone;
            if let Some(shown) = self.chats.iter_mut().find(empty) {
                // What was opened empty finds this chat itself, unless it is on another number.
                shown.open.take_if(|(open, _)| match open.read(cx).who() {
                    Some(Who::With(somebody)) => somebody.number != number,
                    Some(Who::Chat(open)) => *open != id,
                    _ => true,
                });
                shown.chat = Some(id);
                continue;
            }
            new.push(Shown {
                phone,
                chat: Some(id),
                open: None,
            });
        }
        for phone in &self.phones {
            let has_one = |shown: &Shown| shown.phone == *phone;
            if !new.iter().any(has_one) && !self.chats.iter().any(has_one) {
                self.chats.push(Shown {
                    phone: phone.clone(),
                    chat: None,
                    open: None,
                });
            }
        }
        self.chats.splice(0..0, new);
        cx.notify();
    }
}

impl SheetWhatsApp {
    /// The chat to draw at this place.
    fn open(
        &mut self,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<OpenChat>> {
        let shown = self.chats.get_mut(at)?;
        if let Some((open, _)) = &shown.open {
            return Some(open.clone());
        }
        let open = cx.new(|cx| OpenChat::new(self.frame.clone(), false, window, cx));
        let heard = cx.subscribe(&open, Self::told);
        let chat = shown.chat.clone().map(Who::Chat);
        let who = chat.unwrap_or_else(|| Who::Phone(shown.phone.clone()));
        shown.open = Some((open.clone(), heard));
        open.update(cx, |open, cx| open.open(who, cx));
        Some(open)
    }

    fn told(&mut self, told: Entity<OpenChat>, event: &OpenChatEvent, cx: &mut Context<Self>) {
        match event {
            OpenChatEvent::Found(chat) => {
                let is_it = |shown: &&mut Shown| {
                    let open = shown.open.as_ref();
                    open.is_some_and(|(open, _)| *open == told)
                };
                if let Some(shown) = self.chats.iter_mut().find(is_it) {
                    shown.chat = Some(chat.to_string());
                }
            }
            OpenChatEvent::WriteTo(somebody) => {
                self.frame.open(Place::ChatWith(somebody.clone()), cx);
            }
        }
    }

    /// One chat in its frame. Only where its lower half is in sight its messages count as
    /// seen, and the record scrolls on where the chat has nothing more to scroll to.
    fn draw_chat(&self, open: Entity<OpenChat>, cx: &mut Context<Self>) -> AnyElement {
        let (seen, scrolled) = (open.clone(), open.clone());
        let look = canvas(
            move |bounds, window, cx| {
                let sight = window.content_mask().bounds;
                let in_sight =
                    sight.top() <= bounds.center().y && bounds.bottom() <= sight.bottom() + px(2.0);
                cx.defer(move |cx| seen.update(cx, |open, cx| open.set_in_sight(in_sight, cx)));
            },
            |_, _, _, _| {},
        );
        div()
            .relative()
            .flex()
            .flex_none()
            .w_full()
            .h(px(self.height))
            .border_1()
            .border_color(cx.theme().colors.line)
            .rounded(px(8.0))
            .overflow_hidden()
            .on_scroll(move |event, window, cx| {
                let by = event.delta.pixel_delta(window.line_height()).y;
                if scrolled.read(cx).scrolls(by, cx) {
                    cx.stop_propagation();
                }
            })
            .child(open)
            .child(look.absolute().top_0().left_0().size_full())
            .into_any_element()
    }
}

impl Render for SheetWhatsApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.chats.len().min(self.most);
        let chats = (0..shown).filter_map(|at| self.open(at, window, cx));
        let chats: Vec<_> = chats.collect();
        let chats: Vec<_> = chats
            .into_iter()
            .map(|open| self.draw_chat(open, cx))
            .collect();
        let more = (self.chats.len() > self.most).then(|| {
            let more = Button::new("sheet-whatsapp-more", "Show more").quiet();
            let more = more.on_click(cx.listener(|this, _, _, cx| {
                this.most += PART;
                cx.notify();
            }));
            div().flex().ml(px(-12.0)).child(more)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .w_full()
            .children(chats)
            .children(more)
    }
}
