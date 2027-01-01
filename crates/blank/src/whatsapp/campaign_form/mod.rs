//! Making and changing a campaign.

mod about;
pub mod audience;
mod begin;
pub mod by_meta;
mod cards;
pub mod chosen;
pub mod columns;
mod keep;
mod merge;
mod meta_chooses;
pub mod meta_fields;
pub mod meta_reads;
pub mod people_words;
mod reach;
mod send;
pub mod value_field;
pub mod values;
mod variables;
mod when;
pub mod written;

use std::rc::Rc;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Number, Part, WhatsAppNews},
};
use blank_whatsapp::{Refusal, ValueFrom};
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, Render, ScrollHandle, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};

use self::{
    about::AboutFields,
    by_meta::ByMeta,
    keep::Draft,
    reach::Reached,
    variables::VariableFields,
    when::{GoesOut, WhenFields},
    written::Written,
};
use crate::whatsapp::{
    CampaignStart, Frame, PlaceView,
    chats::files::Files,
    frame::first_why,
    parts::{FormCell, Notice, Pictures, ask, form_page, form_section},
    template_form::beside::business_name,
};

/// The form of a campaign.
///
/// Every change goes into `written` first. What the fields, the phone and the buttons show
/// follows from it.
pub struct CampaignForm {
    frame: Frame,
    written: Written,
    /// What stood in the form before anybody changed something.
    begun: Written,
    /// What it begins with is being read.
    beginning: Option<Task<()>>,
    /// What somebody else changed since is being read.
    reading_again: Option<Task<()>>,
    goes_out: GoesOut,
    /// The campaign is scheduled, and stays so until one of the buttons is clicked.
    scheduled: bool,
    draft: Draft,
    reached: Reached,
    /// What stood in the way of sending it.
    refused: Vec<Refusal>,
    scroll: ScrollHandle,
    /// It is being kept or sent.
    finishing: Option<Task<()>>,
    /// It was, and the form is about to close.
    done: bool,
    /// The name customers see, over the message on the phone.
    business: String,
    account_read: Option<Task<()>>,
    /// The pictures of the files the workspace has.
    files: Entity<Files>,
    /// The fields need a window, so they are made when they are first drawn.
    about: Option<AboutFields>,
    variables: VariableFields,
    when: Option<WhenFields>,
    by_meta: ByMeta,
    /// Hears what is chosen in the window that is open.
    choosing: Option<Subscription>,
    _heard: Vec<Subscription>,
}

impl CampaignForm {
    pub fn new(start: CampaignStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store().cloned();
        let files = cx.new(|_| Files::new(store.clone()));
        let mut heard = vec![
            cx.observe(&files, |_, _, cx| cx.notify()),
            cx.on_release(Self::left),
        ];
        // The numbers, and how many people can be written to today.
        heard.extend(store.map(|store| cx.observe(&store, |_, _, cx| cx.notify())));
        let written = Written {
            from: first_number(&frame, cx),
            ..Written::default()
        };
        let mut this = Self {
            frame,
            begun: written.clone(),
            beginning: None,
            reading_again: None,
            written,
            goes_out: GoesOut::default(),
            scheduled: false,
            draft: Draft::default(),
            reached: Reached::default(),
            refused: Vec::new(),
            scroll: ScrollHandle::new(),
            finishing: None,
            done: false,
            business: String::new(),
            account_read: None,
            files,
            about: None,
            variables: VariableFields::default(),
            when: None,
            by_meta: ByMeta::default(),
            choosing: None,
            _heard: heard,
        };
        this.read_business(cx);
        this.begin(start, cx);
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

    /// Somebody changed the campaign: looks again who gets it, and keeps the draft.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.refused.clear();
        self.read_reach(cx);
        self.keep_soon(cx);
        cx.notify();
    }

    /// Says where the value of a variable comes from.
    fn set_value(&mut self, key: &str, from: ValueFrom, cx: &mut Context<Self>) {
        if self.written.values.get(key) != Some(&from) {
            self.written.values.insert(key.to_string(), from);
            self.changed(cx);
        }
    }

    /// What is wrong with the values that are the same for everybody.
    fn wrong_values(&self) -> Vec<Refusal> {
        let template = self.written.template.as_ref();
        let mut wrong = template.map_or_else(Vec::new, |template| {
            values::wrong_values(template, &self.written.values, self.goes_out.at())
        });
        wrong.retain(|refusal| {
            !refusal
                .at
                .as_deref()
                .is_some_and(|key| self.meta_picks(key))
        });
        wrong
    }

    /// The pictures of the files that the workspace has.
    fn pictures(&self) -> Pictures {
        let files = self.files.clone();
        Rc::new(move |file, cx| Files::picture(&files, file, cx))
    }

    /// What stood in the way, over the fields.
    fn notices(&self) -> Vec<Div> {
        let failed = self.draft.failed;
        let failed = failed.then_some("Blank couldn't keep this draft. Trying again.");
        let refused = self.refused.iter().map(|refusal| refusal.why.as_str());
        let words = failed.into_iter().chain(refused);
        let notice = |words: &str| div().pt(px(16.0)).child(Notice::new(words.to_string()));
        words.map(notice).collect()
    }

    /// The section with the audience, the template and its variables.
    fn what_and_who(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let wrong = self.wrong_values();
        let notice = match self.meta_chooses() {
            true => self.review_notice(),
            false => self.days_notice(cx),
        };
        let notice = notice.map(|notice| div().mt(px(8.0)).child(notice));
        let audience = FormCell::new("Audience")
            .columns(4)
            .mistakes(&self.under_audience())
            .child(self.audience_card(cx))
            .children(notice);
        let template = FormCell::new("Template").columns(4);
        let variables = self.variables(&wrong, window, cx);
        form_section(false, cx)
            .gap_y(px(16.0))
            .child(audience)
            .child(template.child(self.template_card(cx)))
            .children(variables)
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
    fn title(&self, _cx: &App) -> Option<SharedString> {
        self.draft.name.as_ref()?;
        Some(match self.scheduled {
            true => "Edit campaign".into(),
            false => "New campaign".into(),
        })
    }

    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        self.finish_buttons(cx)
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        // Somebody stopped offers, or was written to.
        let counts = [Part::Chats, Part::Campaigns, Part::Templates];
        if news.parts.iter().any(|part| counts.contains(part)) {
            self.read_reach_again(cx);
        }
        if news.parts.contains(&Part::Campaigns) {
            self.read_again(cx);
        }
        if news.parts.contains(&Part::Offers) {
            self.read_offers_again(cx);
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
        let of_meta = self.by_meta.fields.as_ref();
        if of_meta.is_some_and(|fields| fields.close_days(cx)) {
            return true;
        }
        self.variables.dismiss(cx)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.finishing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        first_why(&self.refused).or_else(|| first_why(&self.draft.wrong_name(&self.written.name)))
    }

    fn called(&self) -> Option<SharedString> {
        Some(self.written.name.clone().into())
    }
}

impl Render for CampaignForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.written.from.is_empty() {
            // The numbers came after the form was opened.
            self.written.from = first_number(&self.frame, cx);
            self.begun.from.clone_from(&self.written.from);
            self.read_reach(cx);
        }
        let about = self.about(window, cx);
        let middle = self.what_and_who(window, cx);
        let who = self.who_gets_it(window, cx);
        let when = (!self.meta_chooses()).then(|| self.when(window, cx));
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(
                form_page()
                    .track_scroll(&self.scroll)
                    .children(self.notices())
                    .child(about)
                    .child(middle)
                    .children(who)
                    .children(when),
            )
            .child(self.phone(cx))
    }
}
