//! What somebody writes down to ask for a payment: the order, its sums and where it goes.

use blank_whatsapp::{
    AskForPayment, Money, PayButton, Payment, Refusal,
    rules::selling::{check_payment, pay_within},
};

use super::CURRENCY;

/// How long an order can be paid.
pub const PAY_WITHIN: [&str; 5] = ["No limit", "1 hour", "1 day", "3 days", "7 days"];

/// An order as it stands in the fields.
pub struct Asked {
    pub order: String,
    /// One of [`PAY_WITHIN`].
    pub pay_within: String,
    pub text: String,
    pub button: PayButton,
    pub footer: String,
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
            button: PayButton::default(),
            footer: String::new(),
        }
    }

    /// The words of the field `at`, by the name its mistakes have.
    pub fn words(&mut self, at: &str) -> Option<&mut String> {
        Some(match at {
            "order" => &mut self.order,
            "text" => &mut self.text,
            "footer" => &mut self.footer,
            _ => return None,
        })
    }

    /// What goes to the function, for the chat with this id.
    pub fn filled(&self, chat: &str) -> AskForPayment {
        AskForPayment {
            to: chat.to_string(),
            text: self.text.trim().to_string(),
            order: self.order.trim().to_string(),
            items: Vec::new(),
            extra: None,
            pay_within: Some(self.pay_within.clone()),
            through: None,
            deliver_to: None,
            footer: self.footer.trim().to_string(),
            button: Some(self.button),
        }
    }

    /// Everything wrong with it.
    pub fn mistakes(&self) -> Vec<Refusal> {
        check_payment(&self.filled(""), CURRENCY)
    }

    /// The message as the phone shows it, for somebody who asks at the moment `now`.
    pub fn payment(&self, now: i64) -> Payment {
        let filled = self.filled("");
        let sums = filled.sums(CURRENCY).unwrap_or_default();
        let limit = pay_within(&self.pay_within).ok().flatten();
        Payment {
            order: filled.order,
            text: filled.text,
            footer: filled.footer,
            items: Vec::new(),
            tax: sums.tax,
            delivery: sums.delivery,
            discount: sums.discount,
            total: rupees(sums.total),
            pay_before: limit.map(|limit| now + limit),
            through: String::new(),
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
