//! What somebody writes down to ask for a payment: the order, its sums and where it goes.

use blank_whatsapp::{
    AskForPayment, AskedItem, DeliverTo, Delivery, Extra, Money, OrderItem, PayButton, Payment,
    Refusal,
    rules::selling::{MOST_BY_UPI, above_upi, check_payment, pay_within},
};

use super::CURRENCY;
use crate::whatsapp::parts::amount::units;

/// How long an order can be paid.
pub const PAY_WITHIN: [&str; 5] = ["No limit", "1 hour", "1 day", "3 days", "7 days"];

/// The longest address Meta takes.
pub const LONGEST_ADDRESS: usize = 100;

/// An order as it stands in the fields.
pub struct Asked {
    pub order: String,
    /// One of [`PAY_WITHIN`].
    pub pay_within: String,
    pub text: String,
    pub items: Vec<Item>,
    pub tax: String,
    pub delivery: String,
    pub discount: String,
    /// Goods are delivered somewhere. Services and what is digital are not.
    pub goods: bool,
    /// The name of the payment account.
    pub through: String,
    pub deliver_to: DeliverTo,
    pub button: PayButton,
    pub footer: String,
}

/// One line of it.
#[derive(Clone, Default)]
pub struct Item {
    pub name: String,
    pub quantity: String,
    /// What one costs.
    pub price: String,
}

impl Item {
    /// Something that isn't in the catalog.
    pub fn other() -> Self {
        Self {
            quantity: "1".to_string(),
            ..Self::default()
        }
    }
}

impl Asked {
    /// A new one. `ordered` says that it answers an order from the catalog.
    pub fn new(ordered: bool) -> Self {
        let text = match ordered {
            true => "Thank you for your order. You can pay here.",
            false => "Here is the amount for your order.",
        };
        Self {
            order: String::new(),
            pay_within: PAY_WITHIN[2].to_string(),
            text: text.to_string(),
            items: vec![Item::other()],
            tax: String::new(),
            delivery: String::new(),
            discount: String::new(),
            goods: true,
            through: String::new(),
            deliver_to: DeliverTo::default(),
            button: PayButton::default(),
            footer: String::new(),
        }
    }

    /// The words of the field `at`, by the name its mistakes have.
    pub fn words(&mut self, at: &str) -> Option<&mut String> {
        let to = &mut self.deliver_to;
        Some(match at {
            "order" => &mut self.order,
            "text" => &mut self.text,
            "footer" => &mut self.footer,
            "extra.tax" => &mut self.tax,
            "extra.delivery" => &mut self.delivery,
            "extra.discount" => &mut self.discount,
            "deliver_to.name" => &mut to.name,
            "deliver_to.address" => &mut to.address,
            "deliver_to.city" => &mut to.city,
            "deliver_to.state" => &mut to.state,
            "deliver_to.pin" => &mut to.pin,
            _ => {
                let (place, what) = at.strip_prefix("items.")?.split_once('.')?;
                let item = self.items.get_mut(place.parse::<usize>().ok()?)?;
                match what {
                    "name" => &mut item.name,
                    "quantity" => &mut item.quantity,
                    "price" => &mut item.price,
                    _ => return None,
                }
            }
        })
    }

    /// What goes to the function, for the chat with this id.
    pub fn filled(&self, chat: &str) -> AskForPayment {
        let items = self.items.iter().map(|item| AskedItem {
            name: item.name.trim().to_string(),
            quantity: quantity(&item.quantity),
            price: amount(&item.price),
            code: None,
        });
        let to = &self.deliver_to;
        let to = DeliverTo {
            name: to.name.trim().to_string(),
            address: to.address.trim().to_string(),
            city: to.city.trim().to_string(),
            state: to.state.trim().to_string(),
            pin: to.pin.trim().to_string(),
        };
        AskForPayment {
            to: chat.to_string(),
            text: self.text.trim().to_string(),
            order: self.order.trim().to_string(),
            items: items.collect(),
            extra: Some(Extra {
                tax: amount(&self.tax),
                delivery: amount(&self.delivery),
                discount: amount(&self.discount),
            }),
            pay_within: Some(self.pay_within.clone()),
            through: Some(self.through.clone()),
            deliver_to: self.goods.then_some(Delivery::Parts(to)),
            footer: self.footer.trim().to_string(),
            button: Some(self.button),
        }
    }

    /// What it comes to. Nothing while something in it is no amount.
    pub fn total(&self) -> Option<Money> {
        let sums = self.filled("").sums(CURRENCY)?;
        Some(rupees(sums.total))
    }

    /// Everything wrong with it. `to_upi` says that the money goes to a UPI ID.
    pub fn mistakes(&self, to_upi: bool) -> Vec<Refusal> {
        let mut wrong = check_payment(&self.filled(""), CURRENCY);
        let total = self.total().map_or(0, |total| total.amount);
        if to_upi && total > MOST_BY_UPI {
            wrong.push(above_upi());
        }
        wrong
    }

    /// Something that has to be there is still empty.
    pub fn lacks_something(&self) -> bool {
        let empty = |words: &str| words.trim().is_empty();
        let in_items = |item: &Item| empty(&item.quantity) || empty(&item.price);
        empty(&self.text) || empty(&self.through) || self.items.iter().any(in_items)
    }

    /// The message as the phone shows it, for somebody who asks at the moment `now`.
    pub fn payment(&self, now: i64) -> Payment {
        let filled = self.filled("");
        let none_wrong = |units: f64| if units.is_nan() { 0.0 } else { units };
        let price = |units: f64| Money::near(none_wrong(units), CURRENCY);
        let items = filled.items.iter().map(|filled| OrderItem {
            code: None,
            name: filled.name.clone(),
            quantity: none_wrong(filled.quantity) as u32,
            price: price(filled.price).unwrap_or_else(|| rupees(0)),
            picture: None,
        });
        let sums = filled.sums(CURRENCY).unwrap_or_default();
        let limit = pay_within(&self.pay_within).ok().flatten();
        Payment {
            order: filled.order,
            text: filled.text,
            footer: filled.footer,
            items: items.collect(),
            tax: sums.tax,
            delivery: sums.delivery,
            discount: sums.discount,
            total: rupees(sums.total),
            pay_before: limit.map(|limit| now + limit),
            through: self.through.clone(),
            button: self.button,
            deliver_to: None,
        }
    }
}

fn rupees(amount: i64) -> Money {
    Money {
        amount,
        currency: CURRENCY.to_string(),
    }
}

/// How many, as the functions take it. Nothing typed is one.
fn quantity(typed: &str) -> f64 {
    match typed.trim() {
        "" => 1.0,
        typed => typed.parse().unwrap_or(f64::NAN),
    }
}

/// How many there are of a thing and what one costs share their mistakes. This says that the
/// one of the two known as `at` is right with these words in it.
pub fn is_right(at: &str, words: &str) -> bool {
    if at.ends_with(".price") {
        return !amount(words).is_nan();
    }
    let many = quantity(words);
    at.ends_with(".quantity") && many >= 1.0 && many.fract() == 0.0
}

/// An amount as the functions take it. Nothing typed is zero.
fn amount(typed: &str) -> f64 {
    match typed.trim() {
        "" => 0.0,
        typed => Money::read(typed, CURRENCY).map_or(f64::NAN, |read| units(&read)),
    }
}
