//! What Insights looks at: messages, cost or calls.

use blank_ui::{PickChoice, Segmented, SegmentedEvent};
use gpui::{
    AppContext, Context, Entity, EventEmitter, IntoElement, Render, Subscription, Window, div,
    prelude::*, px,
};

use crate::whatsapp::InsightsPart;

const PARTS: [(InsightsPart, &str); 3] = [
    (InsightsPart::Messages, "Messages"),
    (InsightsPart::Cost, "Cost"),
    (InsightsPart::Calls, "Calls"),
];

/// What [`Choices`] tells its owner.
pub(super) enum ChoicesEvent {
    /// Another part is shown.
    Part(InsightsPart),
}

/// The line over the figures.
pub(super) struct Choices {
    parts: Entity<Segmented>,
    _heard: [Subscription; 1],
}

impl Choices {
    pub(super) fn new(part: InsightsPart, cx: &mut Context<Self>) -> Self {
        let parts = cx.new(|cx| {
            let choices = PARTS.map(|(_, name)| PickChoice::new(name, name));
            let parts = Segmented::new(cx).like_field();
            parts
                .with_choices(choices.to_vec())
                .with_chosen(name_of(part))
        });
        let heard = [
            cx.subscribe(&parts, |_, _, SegmentedEvent::Picked(name), cx| {
                if let Some((part, _)) = PARTS.iter().find(|(_, known)| *known == name.as_ref()) {
                    cx.emit(ChoicesEvent::Part(*part));
                }
            }),
        ];
        Self {
            parts,
            _heard: heard,
        }
    }

    /// Shows a part.
    pub(super) fn reset(&mut self, part: InsightsPart, cx: &mut Context<Self>) {
        let name = name_of(part).into();
        self.parts
            .update(cx, |parts, cx| parts.set_chosen(Some(name), cx));
    }
}

fn name_of(part: InsightsPart) -> &'static str {
    let named = PARTS.iter().find(|(known, _)| *known == part);
    named.map_or("", |(_, name)| name)
}

impl EventEmitter<ChoicesEvent> for Choices {}

impl Render for Choices {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(8.0))
            .h(px(40.0))
            .pt(px(8.0))
            .pl(px(26.0))
            .pr(px(20.0))
            .child(self.parts.clone())
    }
}
