//! What can be wrong with the catalog, an order, a payment and the details of a business.

use crate::{
    AskForPayment, CatalogColumns, DeliverTo, Delivery, Money, OrderState, Refusal,
    SetBusinessDetails,
    rules::{
        EMPTY,
        address::{NOT_AN_EMAIL, is_email, is_phone},
        message::{LONGEST_BODY, LONGEST_FOOTER},
        text::{length, too_long},
    },
};

/// As the owner writes it. What Meta gets for it is shorter.
pub const LONGEST_ORDER: usize = 100;
pub const LONGEST_ITEM: usize = 60;
pub const LONGEST_REASON: usize = 120;
/// Who gets the goods, and where.
pub const LONGEST_RECEIVER: usize = 200;
pub const LONGEST_ADDRESS: usize = 100;
pub const LONGEST_LEGAL_NAME: usize = 128;
pub const LONGEST_EMAIL: usize = 128;
/// The most one payment to a UPI ID may be, in paise.
pub const MOST_BY_UPI: i64 = 50_000_000;

/// The sums of an order, in the smallest unit of its currency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sums {
    pub items: i64,
    pub tax: i64,
    pub delivery: i64,
    pub discount: i64,
    pub total: i64,
}

impl AskForPayment {
    /// The sums, as far as its amounts are amounts.
    pub fn sums(&self, currency: &str) -> Option<Sums> {
        let amount = |units: f64| Some(Money::of(units, currency)?.amount);
        let extra = self.extra.unwrap_or_default();
        let mut sums = Sums {
            items: 0,
            tax: amount(extra.tax)?,
            delivery: amount(extra.delivery)?,
            discount: amount(extra.discount)?,
            total: 0,
        };
        for item in &self.items {
            let all = amount(item.price)?.checked_mul(whole(item.quantity)?)?;
            sums.items = sums.items.checked_add(all)?;
        }
        let more = sums.tax.checked_add(sums.delivery)?;
        let all = sums.items.checked_add(more)?;
        sums.total = all.checked_sub(sums.discount)?;
        Some(sums)
    }
}

/// A quantity: a whole number, 1 or more.
fn whole(quantity: f64) -> Option<i64> {
    let fits = quantity.fract() == 0.0 && (1.0..=9_999_999.0).contains(&quantity);
    fits.then_some(quantity as i64)
}

/// Everything wrong with an order that is to be paid in the chat, as far as it can be seen from
/// the order itself.
pub fn check_payment(asked: &AskForPayment, currency: &str) -> Vec<Refusal> {
    let mut wrong: Vec<Refusal> = wrong_order(&asked.order).into_iter().collect();
    wrong.extend(too_long("text", &asked.text, LONGEST_BODY));
    wrong.extend(too_long("footer", &asked.footer, LONGEST_FOOTER));
    if asked.items.is_empty() {
        wrong.push(Refusal::empty("items", EMPTY));
    }
    let is_amount = |units: f64| Money::of(units, currency).is_some_and(|sum| sum.amount >= 0);
    for (place, item) in asked.items.iter().enumerate() {
        let at = format!("items.{place}");
        if item.name.trim().is_empty() {
            wrong.push(Refusal::empty(format!("{at}.name"), "Enter a name."));
        }
        wrong.extend(too_long(&format!("{at}.name"), &item.name, LONGEST_ITEM));
        if whole(item.quantity).is_none() {
            let why = "The quantity has to be a whole number, 1 or more.";
            wrong.push(Refusal::at(at, why));
        } else if !is_amount(item.price) {
            wrong.push(Refusal::at(at, "Enter the price as a number, like 18,400."));
        }
    }
    let extra = asked.extra.unwrap_or_default();
    for (field, units, what) in [
        ("tax", extra.tax, "the tax"),
        ("delivery", extra.delivery, "the delivery"),
        ("discount", extra.discount, "the discount"),
    ] {
        if !is_amount(units) {
            let why = format!("Enter {what} as a number, like 18,400.");
            wrong.push(Refusal::at(format!("extra.{field}"), why));
        }
    }
    if let Some(sums) = asked.sums(currency) {
        if sums.discount > 0 && sums.discount >= sums.items {
            let why = "The discount has to be less than the price of the products.";
            wrong.push(Refusal::at("extra.discount", why));
        } else if sums.total <= 0 && !asked.items.is_empty() {
            wrong.push(Refusal::empty("items", "Enter an amount."));
        }
    }
    if let Some(Delivery::Parts(place)) = &asked.deliver_to {
        check_delivery(place, &mut wrong);
    }
    wrong
}

fn check_delivery(place: &DeliverTo, wrong: &mut Vec<Refusal>) {
    for (field, value) in [
        ("name", &place.name),
        ("address", &place.address),
        ("city", &place.city),
        ("state", &place.state),
        ("pin", &place.pin),
    ] {
        if value.trim().is_empty() {
            wrong.push(Refusal::empty(format!("deliver_to.{field}"), EMPTY));
        }
    }
    wrong.extend(too_long("deliver_to.name", &place.name, LONGEST_RECEIVER));
    wrong.extend(too_long(
        "deliver_to.address",
        &place.address,
        LONGEST_ADDRESS,
    ));
    let pin = place.pin.trim();
    if !pin.is_empty() && !(pin.len() == 6 && pin.bytes().all(|byte| byte.is_ascii_digit())) {
        wrong.push(Refusal::at("deliver_to.pin", "A pin code has 6 digits."));
    }
}

/// What is wrong with an order number. It can be written in any way: Meta gets one of its own
/// for it, with only the signs that Meta takes.
pub fn wrong_order(order: &str) -> Option<Refusal> {
    if order.trim().is_empty() {
        return Some(Refusal::empty("order", EMPTY));
    }
    too_long("order", order, LONGEST_ORDER)
}

/// An order with this number was there before.
pub fn used_order(order: &str) -> Refusal {
    let why = format!("You've already used {order}. Every order needs its own number.");
    Refusal::at("order", why)
}

/// Fewer are left than the order wants.
pub fn in_stock(item: usize, left: i64) -> Refusal {
    let why = format!("You only have {left} in stock.");
    Refusal::at(format!("items.{item}"), why).warning()
}

/// More than a UPI ID takes at once.
pub fn above_upi() -> Refusal {
    let most = Money {
        amount: MOST_BY_UPI,
        currency: "INR".to_string(),
    };
    let why = format!("UPI allows up to {most} per payment. Choose a payment company for more.");
    Refusal::at("through", why)
}

/// How long an order can be paid, in seconds, from words like `1 day` or `3 hours`. Nothing
/// inside means that there is no limit.
pub fn pay_within(words: &str) -> Result<Option<i64>, Refusal> {
    let words = words.trim().to_ascii_lowercase();
    if words == "no limit" {
        return Ok(None);
    }
    let seconds = words.split_once(' ').and_then(|(count, unit)| {
        let unit = match unit.trim().trim_end_matches('s') {
            "minute" => 60,
            "hour" => 3_600,
            "day" => 86_400,
            _ => return None,
        };
        let count: i64 = count
            .parse()
            .ok()
            .filter(|count| (1..=10_000).contains(count))?;
        Some(count * unit)
    });
    match seconds {
        // Meta takes nothing that ends in less than 5 minutes.
        Some(seconds) if seconds >= 300 => Ok(Some(seconds)),
        _ => Err(Refusal::at("pay_within", "Like 1 day or 3 hours.")),
    }
}

/// What is wrong with the amount that is given back, when only `left` of it is still there.
pub fn wrong_refund(amount: f64, paid: &Money, left: &Money) -> Option<Refusal> {
    match Money::of(amount, &paid.currency) {
        Some(sum) if sum.amount > left.amount => Some(more_than_left(paid, left)),
        Some(sum) if sum.amount > 0 => None,
        _ => Some(Refusal::at("amount", "Enter an amount.")),
    }
}

/// Somebody wants to give back more than is there.
pub fn more_than_left(paid: &Money, left: &Money) -> Refusal {
    let there = match paid == left {
        true => format!("They paid {paid}."),
        false => format!("{left} is left."),
    };
    Refusal::at(
        "amount",
        format!("{there} You can't refund more than that."),
    )
    .next("a smaller amount")
}

impl OrderState {
    /// Every state, in the order they follow one another.
    pub const ALL: [OrderState; 5] = [
        OrderState::Processing,
        OrderState::PartiallyShipped,
        OrderState::Shipped,
        OrderState::Completed,
        OrderState::Canceled,
    ];

    pub fn name(self) -> &'static str {
        match self {
            OrderState::Processing => "Processing",
            OrderState::PartiallyShipped => "Partially shipped",
            OrderState::Shipped => "Shipped",
            OrderState::Completed => "Completed",
            OrderState::Canceled => "Canceled",
        }
    }

    /// The state with this name, however its letters are written.
    pub fn of(name: &str) -> Option<OrderState> {
        let mut all = OrderState::ALL.into_iter();
        all.find(|state| state.name().eq_ignore_ascii_case(name))
    }

    /// Nothing comes after it.
    pub fn is_final(self) -> bool {
        matches!(self, OrderState::Completed | OrderState::Canceled)
    }

    /// The states an order can be put in next.
    pub fn next(self) -> Vec<OrderState> {
        let others = OrderState::ALL.into_iter().filter(|state| *state != self);
        if self.is_final() {
            Vec::new()
        } else {
            others.collect()
        }
    }

    /// What the customer reads when nobody writes something else.
    pub fn words(self, order: &str) -> String {
        match self {
            OrderState::Processing => format!("We're getting your order {order} ready."),
            OrderState::PartiallyShipped => {
                format!("Part of your order {order} is on its way. The rest will follow.")
            }
            OrderState::Shipped => format!("Your order {order} is on its way."),
            OrderState::Completed => format!("Your order {order} is complete. Thank you."),
            OrderState::Canceled => format!("We canceled your order {order}."),
        }
    }
}

/// The columns Meta needs. An agent doesn't name the one with the code: whoever runs the
/// function for it fills in the list's key first.
pub fn check_columns(columns: &CatalogColumns) -> Vec<Refusal> {
    [
        ("name", &columns.name),
        ("price", &columns.price),
        ("picture", &columns.picture),
        ("code", &columns.code),
    ]
    .into_iter()
    .filter(|(_, column)| column.trim().is_empty())
    .map(|(field, _)| {
        let why = format!("Choose the column with the {field}.");
        Refusal::at(format!("columns.{field}"), why).next("propose_change to add one")
    })
    .collect()
}

/// The kinds of business a form offers. With the last one, somebody writes down which.
pub const BUSINESS_KINDS: [&str; 6] = [
    "Private company",
    "Public company",
    "Limited liability partnership",
    "Partnership",
    "Sole proprietorship",
    "Other",
];

/// Everything wrong with what a business says about itself.
pub fn check_details(details: &SetBusinessDetails) -> Vec<Refusal> {
    let (officer, care) = (&details.grievance_officer, &details.care);
    let mut wrong: Vec<Refusal> = [
        (
            "legal_name",
            &details.legal_name,
            "Enter the name the business is registered under.",
        ),
        (
            "grievance_officer.name",
            &officer.name,
            "Enter the name of the person.",
        ),
        (
            "grievance_officer.email",
            &officer.email,
            "Enter their email address.",
        ),
        ("care.email", &care.email, "Enter the email address."),
        ("care.landline", &care.landline, "Enter the landline."),
        ("care.phone", &care.phone, "Enter the mobile number."),
    ]
    .into_iter()
    .filter(|(_, value, _)| value.trim().is_empty())
    .map(|(at, _, why)| Refusal::empty(at, why))
    .collect();
    if length(details.legal_name.trim()) == 1 {
        wrong.push(Refusal::at("legal_name", "Use at least 2 characters."));
    }
    wrong.extend(too_long(
        "legal_name",
        &details.legal_name,
        LONGEST_LEGAL_NAME,
    ));
    if matches!(details.kind.trim(), "" | "Other") {
        wrong.push(Refusal::empty("kind", "Enter what kind of business it is."));
    }
    for (who, reached) in [("grievance_officer", officer), ("care", care)] {
        if !reached.email.trim().is_empty() && !is_email(&reached.email) {
            wrong.push(Refusal::at(format!("{who}.email"), NOT_AN_EMAIL).next("the right one"));
        }
        wrong.extend(too_long(
            &format!("{who}.email"),
            &reached.email,
            LONGEST_EMAIL,
        ));
        for (field, phone) in [("landline", &reached.landline), ("phone", &reached.phone)] {
            if !phone.trim().is_empty() && !is_phone(phone) {
                let why = "Start with the country code, like +91.";
                wrong.push(Refusal::at(format!("{who}.{field}"), why));
            }
        }
    }
    wrong
}
