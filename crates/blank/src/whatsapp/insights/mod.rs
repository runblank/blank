//! The Insights tab: messages, cost and calls in figures.

mod choices;

use blank_protocol::{
    call,
    whatsapp::{Insights, InsightsOf, Part, WhatsAppNews},
};
use gpui::{Context, Entity, IntoElement, Render, Subscription, Task, Window, div, prelude::*};

use choices::{Choices, ChoicesEvent};

use crate::whatsapp::{
    Frame, InsightsPart, Place, PlaceView,
    parts::{ask, day_read},
};

/// The figures of all numbers.
pub struct InsightsView {
    frame: Frame,
    part: InsightsPart,
    /// It needs a window, so it is made when it is first drawn.
    choices: Option<(Entity<Choices>, Subscription)>,
    /// What was asked for, and the figures that came.
    found: Option<(InsightsOf, Insights)>,
    reading: Option<Task<()>>,
    _standing: Option<Subscription>,
}

impl InsightsView {
    pub fn new(part: InsightsPart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let store = frame.store();
        let standing = store.map(|store| cx.observe(store, |this, _, cx| this.meet_standing(cx)));
        Self {
            frame,
            part,
            choices: None,
            found: None,
            reading: None,
            _standing: standing,
        }
    }

    fn choices(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Choices> {
        if let Some((choices, _)) = &self.choices {
            return choices.clone();
        }
        let choices = cx.new(|cx| Choices::new(self.part, window, cx));
        let heard = cx.subscribe(&choices, |this, _, event, cx| match event {
            ChoicesEvent::Part(part) => {
                this.part = *part;
                cx.notify();
            }
            ChoicesEvent::Changed => this.read(cx),
        });
        self.choices = Some((choices.clone(), heard));
        self.meet_standing(cx);
        self.read(cx);
        choices
    }

    /// Takes which numbers there are, and how the money at Meta stands.
    fn meet_standing(&mut self, cx: &mut Context<Self>) {
        let standing = self
            .frame
            .store()
            .and_then(|store| store.read(cx).whatsapp());
        let names = standing.map(|now| now.numbers.iter().map(|one| one.name.clone()).collect());
        let names: Option<Vec<String>> = names;
        if let (Some((choices, _)), Some(names)) = (&self.choices, names) {
            choices.update(cx, |choices, cx| choices.set_numbers(&names, cx));
        }
        cx.notify();
    }

    /// What the choices ask for.
    fn asked(&self, cx: &Context<Self>) -> Option<InsightsOf> {
        let (choices, _) = self.choices.as_ref()?;
        let first_day = self.found.as_ref().map(|(_, found)| &found.first_day);
        let first_day = first_day.and_then(|day| day_read(day));
        Some(choices.read(cx).asked(first_day, cx))
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let Some(asked) = self.asked(cx) else {
            return;
        };
        let of = asked.clone();
        self.reading =
            ask::<call::WhatsAppInsights, _>(&self.frame, asked, cx, |this, came, cx| {
                this.take(of, came, cx);
            });
    }

    fn take(&mut self, asked: InsightsOf, came: Insights, cx: &mut Context<Self>) {
        let begins = |of: &Insights| of.first_day.clone();
        let other_begin = self.found.as_ref().map(|(_, old)| begins(old)) != Some(begins(&came));
        if let Some((choices, _)) = &self.choices {
            choices.update(cx, |choices, cx| choices.set_countries(&came.countries, cx));
        }
        self.found = Some((asked, came));
        // Only now it is known how far back the figures go.
        let is_same = self.found.as_ref().map(|(asked, _)| asked) == self.asked(cx).as_ref();
        if other_begin && !is_same {
            self.read(cx);
        }
        cx.notify();
    }
}

impl PlaceView for InsightsView {
    /// The tab of the title row shows everything from its start again.
    fn go(&mut self, place: &Place, cx: &mut Context<Self>) {
        let Place::Insights { part } = place else {
            return;
        };
        self.part = *part;
        if let Some((choices, _)) = &self.choices {
            choices.update(cx, |choices, cx| choices.reset(*part, cx));
        }
        self.read(cx);
        cx.notify();
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Insights) {
            self.read(cx);
        }
    }
}

impl Render for InsightsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = self.choices(window, cx);
        div().flex().flex_col().size_full().child(choices)
    }
}
