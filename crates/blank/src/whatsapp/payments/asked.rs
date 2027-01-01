//! What somebody writes down to ask for a payment: the order, its sums and where it goes.

use blank_protocol::whatsapp::ProductLine;
use blank_whatsapp::{
    AskForPayment, AskedItem, DeliverTo, Delivery, Extra, Money, OrderItem, PayButton, Payment,
    Product, Refusal,
    rules::selling::{MOST_BY_UPI, above_upi, check_payment, in_stock, pay_within, used_order},
};

use super::CURRENCY;
use crate::whatsapp::{
    catalog::read_products::{is_sold_out, shown},
    parts::amount::{in_field, units},
};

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
    /// The product of the catalog it is, when it is one.
    pub product: Option<Product>,
    /// How many of it are in stock, where the list says so.
    pub left: Option<i64>,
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

    /// One of a product.
    pub fn of(product: Product) -> Self {
        Self {
            name: product.name.clone(),
            price: product.price.as_ref().map(in_field).unwrap_or_default(),
            product: Some(product),
            ..Self::other()
        }
    }

    /// What somebody ordered, as much of it as is there. Nothing when it is sold out.
    fn ordered(item: &OrderItem, now: Option<&ProductLine>) -> Option<Self> {
        if now.is_some_and(is_sold_out) {
            return None;
        }
        let left = now.and_then(|now| now.in_stock);
        let wants = i64::from(item.quantity);
        Some(Self {
            product: now.map(shown),
            left,
            name: now.map_or(&item.name, |now| &now.name).clone(),
            quantity: left.map_or(wants, |left| left.min(wants)).to_string(),
            price: in_field(&item.price),
        })
    }

    fn code(&self) -> Option<&str> {
        self.product.as_ref().map(|product| product.code.as_str())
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

    /// Takes what was ordered, with the products as the catalog has them now.
    pub fn take_order(&mut self, ordered: &[OrderItem], now: &[ProductLine]) {
        let items = ordered.iter().filter_map(|item| {
            let now = now.iter().find(|now| Some(&now.code) == item.code.as_ref());
            Item::ordered(item, now)
        });
        let items: Vec<Item> = items.collect();
        if !items.is_empty() {
            self.items = items;
        }
    }

    /// The products in it.
    pub fn products(&self) -> impl Iterator<Item = &Product> {
        self.items.iter().filter_map(|item| item.product.as_ref())
    }

    /// Takes the chosen products. Those that were there stay as they are, and so does what
    /// isn't in the catalog.
    pub fn choose(&mut self, products: &[Product]) {
        let old = std::mem::take(&mut self.items);
        let same = |product: &Product| {
            let here = old.iter().find(|item| item.code() == Some(&product.code));
            here.cloned().unwrap_or_else(|| Item::of(product.clone()))
        };
        self.items = products.iter().map(same).collect();
        let others = old.into_iter();
        let others = others.filter(|item| item.product.is_none() && !item.name.trim().is_empty());
        self.items.extend(others);
    }

    /// Takes how many there are of each product.
    pub fn take_stock(&mut self, now: &[ProductLine]) {
        for item in &mut self.items {
            let now = now.iter().find(|now| item.code() == Some(&now.code));
            item.left = now.map_or(item.left, |now| now.in_stock);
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

    /// The words of this field come from the catalog, so nobody can write others.
    pub fn is_fixed(&self, at: &str) -> bool {
        let place = at.strip_prefix("items.");
        let place = place.and_then(|at| at.strip_suffix(".name")?.parse::<usize>().ok());
        let item = place.and_then(|place| self.items.get(place));
        item.is_some_and(|item| item.product.is_some())
    }

    /// What goes to the function, for the chat with this id.
    pub fn filled(&self, chat: &str) -> AskForPayment {
        let items = self.items.iter().map(|item| AskedItem {
            name: item.name.trim().to_string(),
            quantity: quantity(&item.quantity),
            price: amount(&item.price),
            code: item.code().map(str::to_string),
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

    /// Everything wrong with it. `used` says that there was an order with this number, and
    /// `to_upi` that the money goes to a UPI ID.
    pub fn mistakes(&self, used: bool, to_upi: bool) -> Vec<Refusal> {
        let mut wrong = check_payment(&self.filled(""), CURRENCY);
        if used {
            wrong.push(used_order(self.order.trim()));
        }
        for (place, item) in self.items.iter().enumerate() {
            let wants = item.quantity.trim().parse::<i64>().unwrap_or_default();
            if let Some(left) = item.left.filter(|left| wants > *left) {
                wrong.push(in_stock(place, left));
            }
        }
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
        let items = self.items.iter().zip(&filled.items);
        let items = items.map(|(item, filled)| OrderItem {
            code: filled.code.clone(),
            name: filled.name.clone(),
            quantity: none_wrong(filled.quantity) as u32,
            price: price(filled.price).unwrap_or_else(|| rupees(0)),
            picture: item.product.as_ref().and_then(|it| it.picture.clone()),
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

/// Where to deliver, from an address that somebody filled in line by line.
pub fn address_in(lines: &[(String, String)]) -> DeliverTo {
    let mut to = DeliverTo::default();
    let mut address: Vec<&str> = Vec::new();
    for (what, line) in lines {
        match what.as_str() {
            "Name" => to.name = line.clone(),
            "City" => to.city = line.clone(),
            "State" => to.state = line.clone(),
            "Pin code" => to.pin = line.clone(),
            "Phone number" => {}
            _ => address.push(line.trim()),
        }
    }
    to.address = address.join(", ").chars().take(LONGEST_ADDRESS).collect();
    to
}

/// The order number that comes after the ones in use, which are given with the newest first:
/// the digits at the end of the newest count on. Nothing when none of them ends with a digit.
pub fn number_after(used: &[String]) -> Option<String> {
    let is_digit = |letter: char| letter.is_ascii_digit();
    let newest = used.iter().find(|order| order.ends_with(is_digit))?;
    let (start, digits) = newest.split_at(newest.trim_end_matches(is_digit).len());
    let (mut number, width) = (digits.parse::<u64>().ok()?, digits.len());
    loop {
        number = number.checked_add(1)?;
        let next = format!("{start}{number:0width$}");
        if !used.contains(&next) {
            return Some(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_numbers_count_on_from_the_newest() {
        let after = |used: &[&str]| {
            let used: Vec<String> = used.iter().map(|order| order.to_string()).collect();
            number_after(&used)
        };
        assert_eq!(after(&["1080", "1079"]).as_deref(), Some("1081"));
        assert_eq!(after(&["HK-0099", "HK-0100"]).as_deref(), Some("HK-0101"));
        assert_eq!(after(&["spring", "7"]).as_deref(), Some("8"));
        assert_eq!(after(&["spring"]), None);
        assert_eq!(after(&[]), None);
    }
}
