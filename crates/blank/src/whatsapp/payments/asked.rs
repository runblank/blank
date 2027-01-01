//! What somebody writes down to ask for a payment: the order, its sums and where it goes.

use blank_whatsapp::{AskForPayment, Money, PayButton, Payment};

use super::CURRENCY;

/// An order as it stands in the fields.
pub struct Asked {
    pub order: String,
    pub text: String,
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
            text: text.to_string(),
        }
    }

    /// What goes to the function, for the chat with this id.
    pub fn filled(&self, chat: &str) -> AskForPayment {
        AskForPayment {
            to: chat.to_string(),
            text: self.text.trim().to_string(),
            order: self.order.trim().to_string(),
            items: Vec::new(),
            extra: None,
            pay_within: None,
            through: None,
            deliver_to: None,
            footer: String::new(),
            button: None,
        }
    }

    /// The message as the phone shows it.
    pub fn payment(&self) -> Payment {
        let filled = self.filled("");
        let sums = filled.sums(CURRENCY).unwrap_or_default();
        Payment {
            order: filled.order,
            text: filled.text,
            footer: filled.footer,
            items: Vec::new(),
            tax: sums.tax,
            delivery: sums.delivery,
            discount: sums.discount,
            total: rupees(sums.total),
            pay_before: None,
            through: String::new(),
            button: PayButton::default(),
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
