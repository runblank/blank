//! An order that was asked to be paid in a chat.

use blank_whatsapp::{Content, Payment, SentSpecial};

/// The order that a message asks to be paid, when it is such a message.
pub fn order_in(content: &Content) -> Option<&Payment> {
    match content {
        Content::Payment(payment) => Some(payment),
        Content::Template(sent) => match &sent.special {
            Some(SentSpecial::Payment(payment)) => Some(payment),
            _ => None,
        },
        _ => None,
    }
}
