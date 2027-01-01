//! The WhatsApp chats with the person a record is about.

use blank_core::{ActionTemplate, ActionWhatsApp};
use blank_protocol::whatsapp::{Standing, TemplateOf};
use blank_whatsapp::rules::address::full_phone;
use gpui::{App, Context, Empty, Entity, IntoElement, Render, Window, prelude::*};

use crate::{
    store::Store,
    whatsapp::{Frame, Place, Somebody, write::choose_template::ChooseTemplate},
};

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

/// The chats with one phone number on a record's sheet, the newest first.
pub struct SheetWhatsApp;

impl SheetWhatsApp {
    pub fn new(_phone: String, _store: Entity<Store>, _cx: &mut Context<Self>) -> Self {
        Self
    }
}

impl Render for SheetWhatsApp {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
