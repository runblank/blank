//! The Insights tab: messages, cost and calls in figures.

mod choices;

use gpui::{Context, Entity, IntoElement, Render, Subscription, Window, div, prelude::*};

use choices::{Choices, ChoicesEvent};

use crate::whatsapp::{Frame, InsightsPart, Place, PlaceView};

/// The figures of all numbers.
pub struct InsightsView {
    part: InsightsPart,
    choices: Option<(Entity<Choices>, Subscription)>,
}

impl InsightsView {
    pub fn new(part: InsightsPart, _frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            part,
            choices: None,
        }
    }

    fn choices(&mut self, cx: &mut Context<Self>) -> Entity<Choices> {
        if let Some((choices, _)) = &self.choices {
            return choices.clone();
        }
        let choices = cx.new(|cx| Choices::new(self.part, cx));
        let heard = cx.subscribe(&choices, |this, _, event, cx| match event {
            ChoicesEvent::Part(part) => {
                this.part = *part;
                cx.notify();
            }
        });
        self.choices = Some((choices.clone(), heard));
        choices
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
        cx.notify();
    }
}

impl Render for InsightsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = self.choices(cx);
        div().flex().flex_col().size_full().child(choices)
    }
}
