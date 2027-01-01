//! The window for a message with cards to slide through. It shows one card at a time.

use blank_theme::ActiveTheme;
use blank_ui::{
    TextStyles, icons,
    sizes::{CORNER_CONTAINER, CORNER_SMALL},
};
use blank_whatsapp::{
    Content,
    rules::message::{FEWEST_CARDS, LONGEST_BODY, LONGEST_BUTTON, LONGEST_CARD, MOST_CARDS},
};
use gpui::{AnyElement, Context, Div, SharedString, Stateful, Window, div, prelude::*, px, svg};

use super::{
    fields::{LineLook, counted, halves},
    say::SayDialog,
};
use crate::whatsapp::parts::FormCell;

/// The buttons every card can have. The place of one is how many answers a card then has.
const BUTTONS: [&str; 3] = ["Link", "1 reply button", "2 reply buttons"];

impl SayDialog {
    /// The fields of the message and of the card that is open.
    pub(super) fn carousel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Content::Cards { cards, .. } = &self.written.content else {
            return Vec::new();
        };
        let (count, open) = (cards.len(), self.card.min(cards.len().saturating_sub(1)));
        let answers = cards.first().map_or(0, |card| card.answers.len());
        let choices = BUTTONS.iter().enumerate();
        let choices = choices.map(|(place, words)| (place.to_string().into(), (*words).into()));
        let chosen = SharedString::from(answers.to_string());
        let kind = self.pick("cards", choices, chosen, Self::set_answers, window, cx);
        let others = (0..count).filter(|place| *place != open);
        let unfinished = others
            .flat_map(|place| self.mistakes.at(&format!("cards.{place}")))
            .next();
        let kind = FormCell::new("Buttons on every card")
            .close()
            .mistakes(unfinished)
            .child(kind);
        let card = format!("cards.{open}");
        let text = format!("{card}.text");
        let text = self.cell("Text on the card", &text, counted(LONGEST_CARD), window, cx);
        let mut all = vec![
            self.message(LONGEST_BODY, window, cx).into_any_element(),
            kind.into_any_element(),
            self.cards(count, open, cx).into_any_element(),
            self.file_field("Photo or video", &card, cx)
                .into_any_element(),
            text.optional().into_any_element(),
        ];
        if answers == 0 {
            let address = format!("{card}.address");
            let link = self.cell("Link", &address, LineLook::default(), window, cx);
            let label = self.button_text(&format!("{card}.label"), window, cx);
            all.extend([label.into_any_element(), link.into_any_element()]);
        } else {
            let first = self.button_text(&format!("{card}.answers.0"), window, cx);
            let second = (answers > 1).then(|| {
                let at = format!("{card}.answers.1");
                let look = counted(LONGEST_BUTTON);
                self.cell("Second button text", &at, look, window, cx)
            });
            all.push(halves(first, second).into_any_element());
        }
        all
    }

    /// Gives every card this many answers, and keeps the words of its first button.
    fn set_answers(&mut self, count: &str, cx: &mut Context<Self>) {
        let count = count.parse().unwrap_or(0);
        if let Content::Cards { cards, .. } = &mut self.written.content {
            for card in cards {
                match card.answers.first() {
                    Some(first) => card.label = first.clone(),
                    None if count > 0 => card.answers = vec![card.label.clone()],
                    None => {}
                }
                card.answers.resize(count, String::new());
            }
        }
        self.fill_again(cx);
    }

    /// Opens another card. What is missing on the one before it may be said from now on.
    fn open_card(&mut self, place: usize, cx: &mut Context<Self>) {
        self.mistakes.reached(&format!("cards.{}", self.card));
        self.card = place;
        cx.notify();
    }

    /// The cards to choose from, and the button that adds one.
    fn cards(&self, count: usize, open: usize, cx: &mut Context<Self>) -> FormCell {
        let mut row = div().flex().flex_wrap().gap(px(6.0));
        for place in 0..count {
            row = row.child(self.chip(place, open, count, cx));
        }
        let colors = cx.theme().colors;
        let more = div()
            .id("add-card")
            .flex()
            .items_center()
            .gap(px(7.0))
            .h(px(32.0))
            .pl(px(9.0))
            .pr(px(11.0))
            .rounded(px(CORNER_CONTAINER))
            .cursor_pointer()
            .text_button()
            .text_color(colors.soft)
            .hover(move |style| style.bg(colors.btn_over))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.add("cards", cx);
                this.open_card(count, cx);
            }))
            .child(
                svg()
                    .data(icons::PLUS)
                    .size(px(13.0))
                    .text_color(colors.soft),
            )
            .child("Add card");
        let row = row.when(count < MOST_CARDS, |row| row.child(more));
        FormCell::new("Cards").close().child(row)
    }

    /// One card by its number, with a cross while there are more than enough.
    fn chip(
        &self,
        place: usize,
        open: usize,
        count: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let is_open = place == open;
        let (fill, line) = match is_open {
            true => (colors.pick, colors.pick_line),
            false => (colors.btn, colors.edge),
        };
        let cross = (count > FEWEST_CARDS).then(|| {
            div()
                .id(("remove-card", place))
                .flex()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .mr(px(-5.0))
                .rounded(px(CORNER_SMALL))
                .hover(move |style| style.bg(colors.fill))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.card > place || this.card + 1 == count {
                        this.card -= 1;
                    }
                    this.remove(&format!("cards.{place}"), cx);
                }))
                .child(svg().data(icons::X).size(px(13.0)).text_color(colors.soft))
        });
        div()
            .id(("card", place))
            .flex()
            .items_center()
            .gap(px(7.0))
            .h(px(32.0))
            .pl(px(9.0))
            .pr(px(11.0))
            .rounded(px(CORNER_CONTAINER))
            .border_1()
            .border_color(line)
            .bg(fill)
            .cursor_pointer()
            .text_body()
            .text_color(colors.soft)
            .when(!is_open, |this| {
                this.hover(move |style| style.bg(colors.btn_over))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.open_card(place, cx)))
            .child((place + 1).to_string())
            .children(cross)
    }
}
