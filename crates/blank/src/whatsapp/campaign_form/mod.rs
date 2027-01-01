//! Making and changing a campaign.

mod about;
pub mod audience;
mod cards;
pub mod chosen;
pub mod columns;
mod moment;
pub mod people_words;
mod reach;
pub mod value_field;
pub mod values;
mod when;
pub mod written;

use std::rc::Rc;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Number, Part, WhatsAppNews},
};
use gpui::{
    App, Context, Div, Entity, IntoElement, Render, Subscription, Task, Window, div, prelude::*, px,
};

use self::{
    about::AboutFields,
    reach::Reached,
    when::{GoesOut, WhenFields},
    written::Written,
};
use crate::whatsapp::{
    CampaignStart, Frame, PlaceView,
    chats::files::Files,
    parts::{FormCell, Pictures, ask, form_page, form_section},
    template_form::beside::business_name,
};

/// The form of a campaign.
///
/// Every change goes into `written` first. What the fields, the phone and the buttons show
/// follows from it.
pub struct CampaignForm {
    frame: Frame,
    written: Written,
    goes_out: GoesOut,
    reached: Reached,
    /// The name customers see, over the message on the phone.
    business: String,
    account_read: Option<Task<()>>,
    /// The pictures of the files the workspace has.
    files: Entity<Files>,
    /// The fields need a window, so they are made when they are first drawn.
    about: Option<AboutFields>,
    when: Option<WhenFields>,
    /// Hears what is chosen in the window that is open.
    choosing: Option<Subscription>,
    _heard: Vec<Subscription>,
}

impl CampaignForm {
    pub fn new(_start: CampaignStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let files = cx.new(|_| Files::new(store.clone()));
        let mut heard = vec![cx.observe(&files, |_, _, cx| cx.notify())];
        // The numbers, and how many people can be written to today.
        heard.extend(store.map(|store| cx.observe(&store, |_, _, cx| cx.notify())));
        let written = Written {
            from: first_number(&frame, cx),
            ..Written::default()
        };
        let mut this = Self {
            frame,
            written,
            goes_out: GoesOut::default(),
            reached: Reached::default(),
            business: String::new(),
            account_read: None,
            files,
            about: None,
            when: None,
            choosing: None,
            _heard: heard,
        };
        this.read_business(cx);
        this
    }

    fn read_business(&mut self, cx: &mut Context<Self>) {
        let asked =
            ask::<call::WhatsAppAccount, _>(&self.frame, Nothing {}, cx, |this, account, cx| {
                if let Some(account) = account {
                    this.business = business_name(&account);
                    cx.notify();
                }
            });
        self.account_read = asked;
    }

    /// Somebody changed the campaign: looks again who gets it.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.read_reach(cx);
        cx.notify();
    }

    /// The pictures of the files that the workspace has.
    fn pictures(&self) -> Pictures {
        let files = self.files.clone();
        Rc::new(move |file, cx| Files::picture(&files, file, cx))
    }

    /// The section with the audience and the template.
    fn what_and_who(&self, cx: &mut Context<Self>) -> Div {
        let days = self.days_notice(cx);
        let days = days.map(|notice| div().mt(px(8.0)).child(notice));
        let audience = FormCell::new("Audience").columns(4);
        let audience = audience.child(self.audience_card(cx)).children(days);
        let template = FormCell::new("Template").columns(4);
        form_section(false, cx)
            .gap_y(px(16.0))
            .child(audience)
            .child(template.child(self.template_card(cx)))
    }
}

/// The numbers of the business.
fn numbers<'a>(frame: &Frame, cx: &'a App) -> &'a [Number] {
    let store = frame.store().map(|store| store.read(cx));
    let standing = store.and_then(|store| store.whatsapp());
    standing.map_or(&[], |standing| standing.numbers.as_slice())
}

/// The name of the number a campaign goes out from until somebody chooses another.
fn first_number(frame: &Frame, cx: &App) -> String {
    let first = numbers(frame, cx).first();
    first.map_or_else(String::new, |number| number.name.clone())
}

impl PlaceView for CampaignForm {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        // Somebody stopped offers, or was written to.
        let counts = [Part::Chats, Part::Campaigns, Part::Templates];
        if news.parts.iter().any(|part| counts.contains(part)) {
            self.read_reach_again(cx);
        }
        if news.parts.contains(&Part::Number) {
            self.read_business(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let day = self.when.as_ref().map(|when| when.moment.day.clone());
        if let Some(day) = day.filter(|day| day.read(cx).is_open()) {
            day.update(cx, |day, cx| day.close(cx));
            return true;
        }
        false
    }
}

impl Render for CampaignForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.written.from.is_empty() {
            // The numbers came after the form was opened.
            self.written.from = first_number(&self.frame, cx);
            self.read_reach(cx);
        }
        let about = self.about(window, cx);
        let middle = self.what_and_who(cx);
        let when = self.when(window, cx);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(form_page().child(about).child(middle).child(when))
            .child(self.phone(cx))
    }
}
