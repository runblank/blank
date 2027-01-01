//! The cards of a message by their numbers, to open one, take one away or add another.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::{
    TextStyles, icons,
    sizes::{CORNER_CONTAINER, CORNER_SMALL},
};
use blank_whatsapp::rules::message::{FEWEST_CARDS, MOST_CARDS};
use gpui::{App, Div, ElementId, Stateful, Window, div, prelude::*, px, svg};

/// How high the button of a card is, and the room at its sides.
const HEIGHT: f32 = 32.0;
const PAD_LEFT: f32 = 9.0;
const PAD_RIGHT: f32 = 11.0;

/// What was clicked in [`CardChips`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardClick {
    Open(usize),
    Remove(usize),
    Add,
}

/// Is told what was clicked.
type Click = Rc<dyn Fn(CardClick, &mut Window, &mut App)>;

/// The cards to choose from, and the button that adds one while there is room for it.
#[derive(Clone, Debug, Default)]
pub struct CardChips {
    pub count: usize,
    pub open: usize,
    /// The cards in which something is wrong.
    pub bad: Vec<usize>,
}

impl CardChips {
    pub fn draw(
        &self,
        click: impl Fn(CardClick, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let click: Click = Rc::new(click);
        let chips = (0..self.count).map(|place| self.chip(place, &click, cx));
        let chips: Vec<Stateful<Div>> = chips.collect();
        let more = (self.count < MOST_CARDS).then(|| add(&click, cx));
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .children(chips)
            .children(more)
    }

    /// One card by its number, with a cross while there are more than enough.
    fn chip(&self, place: usize, click: &Click, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let is_open = place == self.open;
        let (fill, line) = match is_open {
            true => (colors.pick, colors.pick_line),
            false => (colors.btn, colors.edge),
        };
        let bad = self.bad.contains(&place);
        let cross = (self.count > FEWEST_CARDS).then(|| {
            let click = click.clone();
            div()
                .id(("remove-card", place))
                .flex()
                .items_center()
                .justify_center()
                .size(px(20.0))
                .mr(px(-5.0))
                .rounded(px(CORNER_SMALL))
                .hover(move |style| style.bg(colors.fill))
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    click(CardClick::Remove(place), window, cx);
                })
                .child(svg().data(icons::X).size(px(13.0)).text_color(colors.soft))
        });
        let click = click.clone();
        chip_box(("card", place))
            .border_1()
            .border_color(if bad { colors.bad } else { line })
            .bg(fill)
            .text_body()
            .text_color(colors.soft)
            .when(!is_open, |this| {
                this.hover(move |style| style.bg(colors.btn_over))
            })
            .on_click(move |_, window, cx| click(CardClick::Open(place), window, cx))
            .child((place + 1).to_string())
            .children(cross)
    }
}

/// The button that adds a card.
fn add(click: &Click, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    let click = click.clone();
    let plus = svg().data(icons::PLUS).size(px(13.0));
    chip_box("add-card")
        .text_button()
        .text_color(colors.soft)
        .hover(move |style| style.bg(colors.btn_over))
        .on_click(move |_, window, cx| click(CardClick::Add, window, cx))
        .child(plus.text_color(colors.soft))
        .child("Add card")
}

fn chip_box(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(7.0))
        .h(px(HEIGHT))
        .pl(px(PAD_LEFT))
        .pr(px(PAD_RIGHT))
        .rounded(px(CORNER_CONTAINER))
        .cursor_pointer()
}
