//! The card with the audience, and the window that it opens.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons, sizes::CORNER_CONTROL};
use gpui::{
    App, Context, Div, FontWeight, IntoElement, SharedString, Stateful, div, prelude::*, px, svg,
};

use super::{
    CampaignForm,
    audience::{Audience, AudienceFor, AudienceTaken},
    chosen::Chosen,
    people_words::{cost, left_out, summary},
    written::template_of,
};
use crate::whatsapp::Place;

/// The card in place of a field, to click.
fn card(id: &'static str, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    div()
        .id(id)
        .flex()
        .items_center()
        .w_full()
        .py(px(9.0))
        .px(px(12.0))
        .rounded(px(CORNER_CONTROL))
        .border_1()
        .border_color(colors.edge)
        .bg(colors.field)
        .text_body()
        .line_height(px(20.0))
        .cursor_pointer()
        .hover(move |style| style.border_color(colors.edge_over))
}

/// The card while nothing is chosen.
fn empty_card(id: &'static str, words: &'static str, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let words = div()
        .flex_1()
        .line_height(px(22.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.wait)
        .child(words);
    let more = svg()
        .data(icons::CHEVRON_RIGHT)
        .flex_none()
        .size(px(15.0))
        .text_color(colors.soft);
    card(id, cx).child(words).child(more)
}

/// The card with what is chosen: its name, quiet words beside it, and more under both.
fn full_card(
    id: &'static str,
    (name, words): (SharedString, String),
    under: impl IntoElement,
    cx: &App,
) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let head = div()
        .flex()
        .gap(px(10.0))
        .child(
            div()
                .flex_none()
                .max_w_full()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(colors.soft)
                .child(words),
        );
    let change = div()
        .flex_none()
        .ml(px(18.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(colors.wait)
        .child("Change");
    card(id, cx)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(1.0))
                .child(head)
                .child(under),
        )
        .child(change)
}

impl CampaignForm {
    pub(super) fn audience_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        const ID: &str = "campaign-audience";
        let card = match &self.written.audience {
            None => empty_card(ID, "Choose an audience", cx),
            Some(chosen) => {
                let reach = self.reached.last();
                let words = reach.map(|reach| {
                    let rest = left_out(&reach.left_out).into_iter().chain(cost(reach));
                    summary(reach.gets_it, rest, cx)
                });
                let under = div()
                    .min_h(px(18.0))
                    .line_height(px(18.0))
                    .text_color(cx.theme().colors.soft)
                    .children(words);
                full_card(ID, (chosen.name.clone(), chosen.words()), under, cx)
            }
        };
        card.on_click(cx.listener(|this, _, _, cx| this.choose_audience(cx)))
    }

    /// Opens the window that chooses people.
    fn choose_audience(&mut self, cx: &mut Context<Self>) {
        let why = AudienceFor {
            number: self.written.from.clone(),
            template: self.written.template.as_ref().map(template_of),
            chosen: self.written.audience.clone(),
        };
        let frame = self.frame.clone();
        let window = cx.new(|cx| Audience::choose(why, frame, cx));
        self.choosing = Some(cx.subscribe(&window, |this, _, AudienceTaken(chosen), cx| {
            this.take_audience(chosen.as_ref().clone(), cx);
        }));
        self.frame.open_dialog(Place::Audience, window, cx);
    }

    pub(super) fn take_audience(&mut self, chosen: Chosen, cx: &mut Context<Self>) {
        let before = self.written.audience.replace(chosen);
        let before = before.map(|before| before.list);
        let now = self.written.audience.as_ref().map(|now| &now.list);
        // Another list has other columns.
        if before.as_ref() != now {
            self.written.guess_values();
        }
        self.changed(cx);
    }
}
