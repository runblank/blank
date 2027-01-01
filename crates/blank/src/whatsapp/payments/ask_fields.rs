//! The fields of the window that asks for a payment.

use blank_theme::ActiveTheme;
use blank_ui::{
    Button, PickChoice, PickList, PickListEvent, PickListSize, Segmented, SegmentedEvent,
    TextInput, icons, sizes::CONTROL_HEIGHT,
};
use blank_whatsapp::{
    PayButton,
    rules::{
        message::{LONGEST_BODY, LONGEST_FOOTER},
        selling::{LONGEST_ITEM, LONGEST_ORDER},
    },
};
use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, IntoElement, Subscription, Window, div,
    prelude::*, px,
};

use super::{
    CURRENCY,
    ask::AskForPayment,
    asked::{Asked, Item, LONGEST_ADDRESS, PAY_WITHIN},
};
use crate::whatsapp::{
    catalog::picture::row_picture,
    parts::{FormArea, FormCell, FormText, amount::sign},
    write::{
        fields::{MESSAGE_HEIGHT, Shape},
        rows::more_button,
    },
};

/// The field with the message.
pub(super) const TEXT: &str = "text";

/// The field with the account the money goes to.
pub(super) const THROUGH: &str = "through";

/// The room between two cells.
const GAP: f32 = 16.0;

/// The longest name of a person, a city and a state.
const LONGEST_NAME: usize = 200;

/// What the button of the message can say, in WhatsApp's own words.
const BUTTONS: [(PayButton, &str); 2] = [
    (PayButton::ReviewAndPay, "Review and Pay"),
    (PayButton::PayNow, "Pay Now"),
];

/// What customers buy, as the window calls it.
const GOODS: &str = "Goods";
const SERVICE: &str = "Service or digital";

/// How a field of one line is made.
#[derive(Clone, Copy)]
enum Look {
    /// Counts its characters against the most it holds.
    Counted(usize),
    /// Holds this many.
    Short(usize),
    /// An amount behind the sign of its currency. This stands there while it is empty.
    Amount(&'static str),
}

impl Look {
    fn make(self, window: &mut Window, cx: &mut Context<FormText>) -> FormText {
        match self {
            Self::Counted(max) => FormText::counted(max, window, cx).in_dialog(),
            Self::Short(max) => {
                FormText::with_input(window, cx, |input| input.with_max_length(max))
            }
            Self::Amount(empty) => {
                let amount = |input: TextInput| input.with_placeholder(empty).with_max_length(12);
                FormText::with_input(window, cx, amount).starts_with(sign(CURRENCY))
            }
        }
    }
}

/// The fields with a few choices.
pub(super) struct Picks {
    within: Entity<PickList>,
    pub(super) through: Entity<PickList>,
    button: Entity<PickList>,
    sold: Entity<Segmented>,
    _heard: [Subscription; 4],
}

fn same(words: &'static str) -> PickChoice {
    PickChoice::new(words, words)
}

impl AskForPayment {
    pub(super) fn make_picks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut list = |choices: &[&'static str], chosen: String, cx: &mut Context<Self>| {
            let choices = choices.iter().map(|words| same(words)).collect();
            cx.new(|cx| {
                PickList::new(window, cx)
                    .with_no_none()
                    .with_placeholder("None")
                    .with_choices(choices)
                    .with_chosen(chosen)
                    .with_size(PickListSize::Tall)
            })
        };
        let buttons = BUTTONS.map(|(_, words)| words);
        let chosen = BUTTONS.iter().find(|(it, _)| *it == self.asked.button);
        let button = chosen.map_or("", |(_, words)| words).to_string();
        let button = list(&buttons, button, cx);
        let within = list(&PAY_WITHIN, self.asked.pay_within.clone(), cx);
        let through = list(&[], self.asked.through.clone(), cx);
        let sold = cx.new(|cx| {
            Segmented::new(cx)
                .with_choices(vec![same(GOODS), same(SERVICE)])
                .with_chosen(if self.asked.goods { GOODS } else { SERVICE })
                .like_field()
                .full()
                .tall()
        });
        let heard = [
            cx.subscribe(&within, |this, _, event, cx| {
                this.picked(event, cx, |asked, words| asked.pay_within = words);
            }),
            cx.subscribe(&through, |this, _, event, cx| {
                this.picked(event, cx, |asked, words| asked.through = words);
            }),
            cx.subscribe(&button, |this, _, event, cx| {
                this.picked(event, cx, |asked, words| {
                    let taken = BUTTONS.iter().find(|(_, it)| *it == words);
                    asked.button = taken.map(|(button, _)| *button).unwrap_or_default();
                });
            }),
            cx.subscribe(&sold, |this, _, event, cx| {
                let SegmentedEvent::Picked(words) = event;
                this.asked.goods = words.as_ref() == GOODS;
                this.changed(cx);
            }),
        ];
        self.picks = Some(Picks {
            within,
            through,
            button,
            sold,
            _heard: heard,
        });
        self.show_accounts(cx);
    }

    fn picked(
        &mut self,
        event: &PickListEvent,
        cx: &mut Context<Self>,
        take: impl FnOnce(&mut Asked, String),
    ) {
        if let PickListEvent::Picked(Some(words)) = event {
            take(&mut self.asked, words.to_string());
            self.changed(cx);
        }
    }

    /// The field for the words known as `at`, made when it is first shown.
    fn line(
        &mut self,
        at: &str,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.fields.contains_key(at) {
            let words = self.asked.words(at).cloned().unwrap_or_default();
            let fixed = self.asked.is_fixed(at);
            let line = cx.new(|cx| {
                let mut line = look.make(window, cx);
                line.set_text(&words, cx);
                line.set_disabled(fixed, cx);
                line
            });
            let name = at.to_string();
            let heard = cx.subscribe(&line, move |this, _, event, cx| {
                this.told(&name, *event, cx);
            });
            self.fields
                .insert(at.to_string(), (Shape::Line(line), heard));
        }
        self.fields[at].0.draw()
    }

    /// A field of one line with its label and what is wrong with it.
    fn cell(
        &mut self,
        label: &'static str,
        at: &str,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let line = self.line(at, look, window, cx);
        let mistakes = self.mistakes.at(at);
        FormCell::new(label).close().mistakes(mistakes).child(line)
    }

    fn message(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FormCell {
        if !self.fields.contains_key(TEXT) {
            let words = self.asked.text.clone();
            let area = cx.new(|cx| {
                let mut area = FormArea::in_dialog(MESSAGE_HEIGHT, LONGEST_BODY, window, cx);
                area.set_text(&words, cx);
                area
            });
            let heard = cx.subscribe(&area, |this, _, event, cx| this.told(TEXT, *event, cx));
            let field = (Shape::Area(area), heard);
            self.fields.insert(TEXT.to_string(), field);
        }
        let area = self.fields[TEXT].0.draw();
        FormCell::new("Message").close().child(area)
    }

    /// One thing that is sold: its picture, its name, how many, what one costs, and the cross
    /// that takes it away.
    fn item(
        &mut self,
        place: usize,
        item: &Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let at = |what: &str| format!("items.{place}.{what}");
        let name = self.line(&at("name"), Look::Short(LONGEST_ITEM), window, cx);
        let quantity = self.line(&at("quantity"), Look::Short(4), window, cx);
        let price = self.line(&at("price"), Look::Amount(""), window, cx);
        let product = item.product.as_ref();
        let picture = product.and_then(|product| product.picture.as_ref());
        let remove = Button::new(format!("remove-item-{place}"), "")
            .quiet()
            .soft()
            .icon_only(icons::X)
            .disabled(self.asked.items.len() < 2)
            .on_click(cx.listener(move |this, _, _, cx| this.remove_item(place, cx)));
        let row = div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().flex_1().min_w_0().child(name))
            .child(div().flex_none().w(px(54.0)).child(quantity))
            .child(div().flex_none().w(px(108.0)).child(price))
            .child(
                div()
                    .flex_none()
                    .w(px(28.0))
                    .ml(px(-8.0))
                    .mr(px(8.0))
                    .child(remove),
            );
        let mut mistakes = self.mistakes.at(&at("name"));
        mistakes.extend(self.mistakes.at(&format!("items.{place}")));
        let cell = FormCell::new("").mistakes(mistakes).child(row);
        let picture = row_picture(&self.pictures, picture, cx);
        let picture = div().flex_none().mt(px(1.0)).child(picture);
        div()
            .flex()
            .gap(px(8.0))
            .child(picture)
            .child(div().flex_1().min_w_0().child(cell))
    }

    /// Everything that is sold, and the buttons that add to it.
    fn items(&mut self, window: &mut Window, cx: &mut Context<Self>) -> FormCell {
        let items = self.asked.items.clone();
        let items = items.iter().enumerate();
        let rows: Vec<Div> = items
            .map(|(place, item)| self.item(place, item, window, cx))
            .collect();
        let product = more_button("product", "Add product", false, cx).on_click(cx.listener(
            |this, click, window, cx| {
                this.choose_products(CONTROL_HEIGHT, click, window, cx);
            },
        ));
        let picker = self.picker.as_ref().map(|(picker, _)| picker.clone());
        let other = more_button("something", "Add something else", false, cx)
            .on_click(cx.listener(|this, _, _, cx| this.add_item(cx)));
        let more = div()
            .flex()
            .gap(px(6.0))
            .ml(px(-8.0))
            .child(div().relative().child(product).children(picker))
            .child(other);
        let all = div().flex().flex_col().gap(px(6.0));
        let all = all.children(rows).child(more);
        FormCell::new("Products").close().child(all)
    }

    /// What comes on top of the products or off it, and what it all comes to.
    fn sums(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut amount = |label, at| self.cell(label, at, Look::Amount("0"), window, cx);
        let cells = [
            amount("Tax", "extra.tax"),
            amount("Delivery", "extra.delivery"),
            amount("Discount", "extra.discount"),
        ];
        let total = self.asked.total().map(|total| total.to_string());
        let total = div()
            .h(px(32.0))
            .text_size(px(17.0))
            .line_height(px(32.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(cx.theme().colors.ink)
            .child(total.unwrap_or_default());
        let total = FormCell::new("Total").close().child(total);
        beside(cells.into_iter().chain([total]))
    }

    /// Where the goods go.
    fn delivery(&mut self, window: &mut Window, cx: &mut Context<Self>) -> [Div; 2] {
        let mut cell = |label, field: &str, max| {
            let at = format!("deliver_to.{field}");
            self.cell(label, &at, Look::Short(max), window, cx)
        };
        [
            beside([
                cell("Deliver to", "name", LONGEST_NAME),
                cell("Address", "address", LONGEST_ADDRESS),
            ]),
            beside([
                cell("City", "city", LONGEST_NAME),
                cell("State", "state", LONGEST_NAME),
                cell("Pin code", "pin", 6),
            ]),
        ]
    }

    /// All fields, from top to bottom.
    pub(super) fn form(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(picks) = &self.picks else {
            return Vec::new();
        };
        let (within, button) = (picks.within.clone(), picks.button.clone());
        let (through, sold) = (picks.through.clone(), picks.sold.clone());
        let pick = |label, field: AnyElement| FormCell::new(label).close().child(field);
        let order = self.cell(
            "Order number",
            "order",
            Look::Counted(LONGEST_ORDER),
            window,
            cx,
        );
        let account = pick("Paid through", through.into_any_element());
        let account = account.mistakes(self.mistakes.at(THROUGH));
        let mut rows = vec![
            beside([order, pick("Pay within", within.into_any_element())]).into_any_element(),
            self.message(window, cx).into_any_element(),
            self.items(window, cx).into_any_element(),
            self.sums(window, cx).into_any_element(),
            beside([pick("What you sell", sold.into_any_element()), account]).into_any_element(),
        ];
        if self.asked.goods {
            let delivery = self.delivery(window, cx);
            rows.extend(delivery.map(IntoElement::into_any_element));
        }
        let footer = self.cell(
            "Footer",
            "footer",
            Look::Counted(LONGEST_FOOTER),
            window,
            cx,
        );
        let button = pick("Button", button.into_any_element());
        rows.push(beside([button, footer.optional()]).into_any_element());
        rows
    }
}

/// Cells beside each other, all of the same width.
pub(super) fn beside(cells: impl IntoIterator<Item = FormCell>) -> Div {
    let cells = cells.into_iter();
    let cells = cells.map(|cell| div().flex_1().min_w_0().child(cell));
    div().flex().gap(px(GAP)).children(cells)
}
