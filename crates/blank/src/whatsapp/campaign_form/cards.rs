//! The cards with the audience and the template, and the windows that they open.

use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, icons, sizes::CORNER_CONTROL};
use blank_whatsapp::Template;
use gpui::{
    App, Context, Div, FontWeight, IntoElement, SharedString, Stateful, Window, div, prelude::*,
    px, svg,
};

use super::{
    CampaignForm,
    audience::{Audience, AudienceFor, AudienceTaken},
    chosen::Chosen,
    people_words::{cost, left_out, summary},
    written::template_of,
};
use crate::whatsapp::{
    Place,
    parts::{ChooseFor, ChooserEvent, TemplateChooser},
};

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
                    let cost = match self.meta_chooses() {
                        true => Some("Meta will get their numbers and first names.".to_string()),
                        false => cost(reach),
                    };
                    let rest = left_out(&reach.left_out).into_iter().chain(cost);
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

    pub(super) fn template_card(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        const ID: &str = "campaign-template";
        let card = match &self.written.template {
            None => empty_card(ID, "Choose a template", cx),
            Some(template) => {
                let words = format!("{}, {}", template.category.name(), template.language);
                let under = div()
                    .truncate()
                    .text_color(cx.theme().colors.soft)
                    .child(in_one_line(&template.body));
                full_card(ID, (template.name.clone().into(), words), under, cx)
            }
        };
        card.on_click(cx.listener(|this, _, window, cx| this.choose_template(window, cx)))
    }

    /// Opens the window that chooses people. Not before those of the campaign are here, or the
    /// window would begin with everybody.
    fn choose_audience(&mut self, cx: &mut Context<Self>) {
        if self.beginning.is_some() {
            return;
        }
        let why = AudienceFor {
            number: self.written.from.clone(),
            template: self.written.template.as_ref().map(template_of),
            chosen: self.written.audience.clone(),
            values: self.written.from_columns(),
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

    /// Opens the chooser of templates.
    fn choose_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.beginning.is_some() {
            return;
        }
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let why = ChooseFor {
            business: self.business.clone().into(),
            pictures: Some(self.pictures()),
            chosen: self.written.template.as_ref().map(template_of),
            ..ChooseFor::default()
        };
        let chooser = cx.new(|cx| TemplateChooser::of_store(why, &store, window, cx));
        self.choosing = Some(cx.subscribe(&chooser, |this, _, event, cx| {
            if let ChooserEvent::Taken(taken) = event {
                this.take_template(taken.template.clone(), cx);
            }
            this.frame.close_dialog(cx);
        }));
        self.frame.open_dialog(
            Place::ChooseTemplate {
                chat: String::new(),
            },
            chooser,
            cx,
        );
    }

    pub(super) fn take_template(&mut self, template: Template, cx: &mut Context<Self>) {
        self.written.template = Some(template);
        self.written.highest_price = None;
        self.offer_changed();
        self.written.guess_values();
        self.changed(cx);
    }
}

/// A message without its line breaks and the signs for bold words.
fn in_one_line(text: &str) -> String {
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ").replace('*', "")
}
