//! What can be wrong with a way to take payments.

use crate::{Refusal, rules::text::too_long};

pub const LONGEST_ACCOUNT: usize = 60;

/// What a person fills in to add a way to take payments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewAccount<'a> {
    pub name: &'a str,
    /// The UPI ID, when the money goes to one and not through a payment company.
    pub upi_id: Option<&'a str>,
    /// Two codes that say what is sold and what the payments are for.
    pub merchant_code: &'a str,
    pub purpose_code: &'a str,
}

/// Everything wrong with it. Whoever asks knows whether the name is taken.
pub fn check_account(account: &NewAccount, name_taken: bool) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if account.name.trim().is_empty() {
        let why = "Enter a name. You'll see it when you ask for a payment.";
        wrong.push(Refusal::empty("name", why));
    } else if name_taken {
        wrong.push(Refusal::at("name", "You already have one with this name."));
    }
    wrong.extend(too_long("name", account.name, LONGEST_ACCOUNT));
    if let Some(upi_id) = account.upi_id.map(str::trim)
        && !is_upi_id(upi_id)
    {
        wrong.push(Refusal {
            empty: upi_id.is_empty(),
            ..Refusal::at("upi_id", "A UPI ID looks like name@bank.")
        });
    }
    for (field, code, digits) in [
        ("merchant_code", account.merchant_code, 4),
        ("purpose_code", account.purpose_code, 2),
    ] {
        if code.len() != digits || !code.bytes().all(|byte| byte.is_ascii_digit()) {
            wrong.push(Refusal::empty(
                field,
                format!("The code has {digits} digits."),
            ));
        }
    }
    wrong
}

fn is_upi_id(upi_id: &str) -> bool {
    let fits = |letter: char| letter.is_ascii_alphanumeric() || matches!(letter, '_' | '.' | '-');
    upi_id.split_once('@').is_some_and(|(name, bank)| {
        name.len() >= 2
            && name.chars().all(fits)
            && bank.len() >= 2
            && bank.chars().all(|letter| letter.is_ascii_alphabetic())
    })
}
