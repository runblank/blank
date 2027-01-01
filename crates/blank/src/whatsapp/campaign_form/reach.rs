//! Who gets the campaign, as the server works it out, and whose message the phone shows.

use blank_protocol::{
    call,
    whatsapp::{Audience, AudienceOf, AudiencePerson},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use gpui::{Context, Div, FontWeight, IntoElement, Task, div, prelude::*, px};

use super::{CampaignForm, values::message_for};
use crate::{
    cloud_time::full_date_text,
    store::Store,
    whatsapp::parts::{
        Notice, NoticeSign, When, amount::count, ask, month::days_after, phone, phone_side_over,
        sample_products::show_products, sent_phone,
    },
};

/// How many people are read at once for the phone.
const PART: u64 = 20;

/// Who gets the campaign.
#[derive(Default)]
pub struct Reached {
    /// What was asked last.
    asked: Option<AudienceOf>,
    /// What came last. It may still be of what was asked before.
    came: Option<Audience>,
    /// The answer belongs to what stands in the form.
    fresh: bool,
    /// Something else changed since it was asked.
    stale: bool,
    /// Whose message the phone shows, counted from 0.
    at: u64,
    /// Who that is. They stay until the next one is read.
    shown: Option<AudiencePerson>,
    reading: Option<Task<()>>,
}

impl Reached {
    /// The answer for what stands in the form now.
    pub fn now(&self) -> Option<&Audience> {
        self.came.as_ref().filter(|_| self.fresh)
    }

    /// The last answer there was, until the next one comes.
    pub fn last(&self) -> Option<&Audience> {
        self.came.as_ref()
    }

    /// How many people get it by now.
    pub fn people(&self) -> u64 {
        self.now().map_or(0, |reach| reach.gets_it)
    }

    fn show(&mut self) {
        let Some(reach) = &self.came else {
            return;
        };
        let place = self.at.checked_sub(reach.people.from);
        let place = place.and_then(|place| usize::try_from(place).ok());
        let person = place.and_then(|place| reach.people.rows.get(place));
        if person.is_some() || reach.gets_it == 0 {
            self.shown = person.cloned();
        }
    }
}

impl CampaignForm {
    /// Asks who gets it, when something in that changed.
    pub(super) fn read_reach(&mut self, cx: &mut Context<Self>) {
        let page = |at: u64| (at / PART * PART, PART);
        let asked = self.written.asked(page(self.reached.at));
        let asked = asked.filter(|asked| !asked.number.is_empty());
        if asked == self.reached.asked && !self.reached.stale {
            return;
        }
        let Some(mut asked) = asked else {
            self.reached = Reached::default();
            return;
        };
        let same = self.reached.asked.as_ref().is_some_and(|known| {
            let known = AudienceOf {
                from: asked.from,
                ..known.clone()
            };
            known == asked
        });
        if !same {
            self.reached.fresh = false;
            self.reached.at = 0;
            (asked.from, asked.count) = page(0);
        }
        self.reached.asked = Some(asked.clone());
        self.reached.stale = false;
        self.reached.reading =
            ask::<call::WhatsAppAudience, _>(&self.frame, asked, cx, |this, reach, cx| {
                let reached = &mut this.reached;
                reached.fresh = true;
                if reached.at >= reach.gets_it {
                    reached.at = 0;
                }
                reached.came = Some(reach);
                reached.show();
                cx.notify();
                // Fewer people than before: the first ones have to be read.
                this.read_reach(cx);
            });
    }

    /// Asks again, because something changed that the form doesn't hold. What came last stays
    /// until then.
    pub(super) fn read_reach_again(&mut self, cx: &mut Context<Self>) {
        self.reached.stale = true;
        self.read_reach(cx);
    }

    /// Shows the message of the next person, or of the one before. After the last one comes
    /// the first.
    fn turn(&mut self, forward: bool, cx: &mut Context<Self>) {
        let people = self.reached.people();
        if people == 0 {
            return;
        }
        let step = if forward { 1 } else { people - 1 };
        self.reached.at = (self.reached.at + step) % people;
        self.reached.show();
        self.read_reach(cx);
        cx.notify();
    }

    /// What is said when more people get it than can be written to today.
    pub(super) fn days_notice(&self, cx: &Context<Self>) -> Option<Notice> {
        let reach = self.reached.now().filter(|_| !self.goes_out.later)?;
        let (today, after) = reach.days.split_first()?;
        let most = self.number(cx)?.people_a_day?;
        let rest: u64 = after.iter().sum();
        let days = after.len();
        let last = days_after(When::now().day(), i64::try_from(days).unwrap_or(1));
        // The month and the day stay on one line.
        let last = full_date_text(last).replacen(' ', "\u{a0}", 1);
        let until = if days > 1 { "by" } else { "on" };
        let words = format!(
            "Meta lets you write to {} people a day across all your numbers. {} messages go out \
             today and the other {} {until} {last}.",
            count(most.into()),
            count(*today),
            count(rest),
        );
        Some(Notice::new(words).sign(NoticeSign::Clock))
    }

    /// The phone with the message of one person, and the way to the next one.
    pub(super) fn phone(&self, cx: &mut Context<Self>) -> Div {
        const ID: &str = "campaign-phone";
        let business = self.business.clone();
        let Some(template) = &self.written.template else {
            return phone_side_over(phone(ID, business), self.pager(false, cx), cx);
        };
        let person = self.reached.shown.as_ref();
        let (values, chosen) = (&self.written.values, self.variables.products(cx));
        let mut sent = message_for(template, values, &chosen, person, self.goes_out.at());
        if let Some(store) = Store::shared(cx).filter(|_| chosen.is_empty()) {
            // Some that could be chosen, by somebody or by Meta.
            let products = store.read(cx).whatsapp_products();
            show_products(&mut sent, &template.kind, products);
        }
        let phone = sent_phone(ID, business, sent, Some(&self.pictures()), cx);
        phone_side_over(phone, self.pager(person.is_some(), cx), cx)
    }

    /// Whose message it is. It keeps its room while there is nobody.
    fn pager(&self, shown: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let arrow =
            |id: &'static str, icon: &'static [u8], forward: bool, cx: &mut Context<Self>| {
                Button::new(id, "")
                    .quiet()
                    .icon_only(icon)
                    .on_click(cx.listener(move |this, _, _, cx| this.turn(forward, cx)))
            };
        let person = self.reached.shown.as_ref().filter(|_| shown);
        let name = person.map(|person| person.person.clone());
        let people = self.reached.last().map_or(0, |reach| reach.gets_it);
        let place = format!("{} of {}", count(self.reached.at + 1), count(people));
        div()
            .flex()
            .items_center()
            .h(px(28.0))
            .when(name.is_none(), |this| this.invisible())
            .child(arrow("person-before", icons::CHEVRON_LEFT, false, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .justify_center()
                    .gap(px(8.0))
                    .font_weight(FontWeight::NORMAL)
                    .child(div().min_w_0().truncate().children(name))
                    .child(
                        div()
                            .flex_none()
                            .text_color(cx.theme().colors.soft)
                            .child(place),
                    ),
            )
            .child(arrow("person-after", icons::CHEVRON_RIGHT, true, cx))
    }
}
