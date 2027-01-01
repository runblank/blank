//! The WhatsApp chats with the person a record is about.

use blank_core::{ActionTemplate, ActionWhatsApp, Filter, ListQuery, Sheet};
use blank_protocol::{
    call,
    whatsapp::{ChatLine, ListOf, Part, Standing, TemplateOf, WhatsAppNews},
};
use blank_whatsapp::rules::address::full_phone;
use gpui::{
    App, Context, Empty, Entity, IntoElement, Render, Subscription, Task, Window, prelude::*,
};

use crate::{
    store::StoreEvent,
    whatsapp::{
        Frame, Place, Somebody,
        chats::{OpenChat, Who},
        write::choose_template::ChooseTemplate,
    },
};

/// The most chats that are looked for.
const MOST: u64 = 50;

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
                    let standing = store.read(cx).whatsapp();
                    if this.standing.as_ref() != standing {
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
            reading: None,
            stale: false,
        }
    }

    /// Takes the phone numbers of a record as it was read now.
    pub fn show(&mut self, sheet: &Sheet, cx: &mut Context<Self>) {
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

impl Render for SheetWhatsApp {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
