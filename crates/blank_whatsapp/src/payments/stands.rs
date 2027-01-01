//! How the payment of one order stands at Meta. What Meta tells by itself only says that there
//! is something to ask, and the answer to that question is what counts.

use serde_json::Value;

use crate::{Money, account::moment};

/// Meta told by itself that something happened with the payment of an order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentTold {
    /// What Meta knows the order by.
    pub reference: String,
}

impl PaymentTold {
    /// Reads it out of one status of a change. Gives nothing when it is about something else.
    pub fn read(status: &Value) -> Option<PaymentTold> {
        let reference = status["payment"]["reference_id"].as_str()?;
        let is_payment = status["type"] == "payment" && !reference.is_empty();
        is_payment.then(|| PaymentTold {
            reference: reference.to_string(),
        })
    }
}

/// How the payment of an order stands, as Meta answers when it is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentAtMeta {
    /// The money is there.
    pub paid: bool,
    /// What the order costs.
    pub amount: Money,
    /// Every time the customer tried to pay, the oldest first.
    pub tried: Vec<TriedToPay>,
    pub refunds: Vec<RefundAtMeta>,
}

/// One time a customer tried to pay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriedToPay {
    /// The payment company's own id of it.
    pub id: Option<String>,
    pub went: Went,
    /// In seconds since 1970 (UTC).
    pub at: i64,
    /// Such as `upi` or `card`.
    pub with: Option<String>,
    /// Why it didn't work, as the payment company writes it, such as `incorrect_pin`.
    pub why: Option<String>,
}

/// How something with money went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Went {
    Through,
    NotYet,
    Wrong,
}

impl Went {
    /// Reads Meta's word for it. One that isn't known yet is not the end.
    fn read(word: &Value) -> Went {
        match word.as_str().unwrap_or_default() {
            "success" | "completed" => Went::Through,
            "failed" => Went::Wrong,
            _ => Went::NotYet,
        }
    }
}

/// Money that goes back, or went back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefundAtMeta {
    pub id: String,
    pub went: Went,
    /// Missing in the answer to a refund that was just asked for.
    pub amount: Option<i64>,
    /// It goes at once, and not within days.
    pub instant: bool,
    /// When it last changed.
    pub at: Option<i64>,
}

impl RefundAtMeta {
    /// Reads one, also out of the answer to a refund that was just asked for.
    pub fn read(refund: &Value) -> Option<RefundAtMeta> {
        Some(RefundAtMeta {
            id: refund["id"].as_str()?.to_string(),
            went: Went::read(&refund["status"]),
            amount: paise(&refund["amount"]),
            instant: refund["speed_processed"] == "instant",
            at: moment(&refund["updated_timestamp"])
                .or_else(|| moment(&refund["created_timestamp"])),
        })
    }
}

impl PaymentAtMeta {
    /// Reads the answer about one order. Gives nothing when it says nothing of this one.
    pub fn read(answer: &Value, reference: &str) -> Option<PaymentAtMeta> {
        let mut payments = answer["payments"].as_array()?.iter();
        let payment = payments.find(|payment| payment["reference_id"] == reference)?;
        let none = Vec::new();
        let tries = payment["transactions"].as_array().unwrap_or(&none);
        let mut tried: Vec<TriedToPay> = tries.iter().filter_map(TriedToPay::read).collect();
        tried.sort_by_key(|tried| tried.at);
        // They stand beside what was paid, and in some answers beside the order.
        let within = tries.iter().chain([payment]);
        let refunds = within.flat_map(|holds| holds["refunds"].as_array().unwrap_or(&none));
        let mut known: Vec<RefundAtMeta> = Vec::new();
        for refund in refunds.filter_map(RefundAtMeta::read) {
            if !known.iter().any(|known| known.id == refund.id) {
                known.push(refund);
            }
        }
        Some(PaymentAtMeta {
            paid: payment["status"] == "captured",
            amount: Money {
                amount: paise(&payment["amount"])?,
                currency: payment["currency"].as_str()?.to_string(),
            },
            tried,
            refunds: known,
        })
    }

    /// The time it worked, when it did.
    pub fn through(&self) -> Option<&TriedToPay> {
        let mut tried = self.tried.iter().rev();
        tried.find(|tried| tried.went == Went::Through)
    }
}

impl TriedToPay {
    fn read(tried: &Value) -> Option<TriedToPay> {
        let word = |value: &Value| value.as_str().map(str::to_string);
        let error = &tried["error"];
        Some(TriedToPay {
            id: word(&tried["pg_transaction_id"]).or_else(|| word(&tried["id"])),
            went: Went::read(&tried["status"]),
            at: moment(&tried["updated_timestamp"])
                .or_else(|| moment(&tried["created_timestamp"]))?,
            with: word(&tried["method"]["type"]),
            why: word(&error["reason"]).or_else(|| word(&error["code"])),
        })
    }
}

/// An amount in paise. Meta says how many of its units make a rupee, and it is always 100.
fn paise(amount: &Value) -> Option<i64> {
    let number = |value: &Value| value.as_i64().or_else(|| value.as_str()?.parse().ok());
    (number(&amount["offset"])? == 100)
        .then(|| number(&amount["value"]))
        .flatten()
}
