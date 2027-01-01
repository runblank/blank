//! The ways a business takes payments, as Meta has them.

use serde_json::{Value, json};

use crate::account::moment;

/// The kind of change that is about one of them.
pub const PAYMENT_FIELD: &str = "payment_configuration_update";

/// The word for a UPI ID, where the others have a payment company.
pub const BY_UPI: &str = "upi";

/// Meta's number for an account whose terms for payments nobody has accepted.
pub const PAYMENT_TERMS: i64 = 131_005;

/// The payment companies, by Meta's word and by their own name.
const COMPANIES: [(&str, &str); 4] = [
    ("razorpay", "Razorpay"),
    ("payu", "PayU"),
    ("billdesk", "BillDesk"),
    ("zaakpay", "Zaakpay"),
];

/// A payment company by its own name. One that Blank doesn't know keeps Meta's word.
pub fn payment_company(word: &str) -> &str {
    let mut all = COMPANIES.iter();
    all.find(|(known, _)| *known == word)
        .map_or(word, |(_, name)| name)
}

/// Every payment company that Meta works with, by its own name.
pub fn payment_companies() -> impl Iterator<Item = &'static str> {
    COMPANIES.iter().map(|(_, name)| *name)
}

/// Whether Meta works with this company.
pub fn is_payment_company(word: &str) -> bool {
    COMPANIES.iter().any(|(known, _)| *known == word)
}

/// Whether a way to take payments can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountStands {
    Active,
    /// Somebody has to sign in to the payment company first.
    NeedsConnecting,
    /// The payment company wants a test payment first.
    NeedsTesting,
}

impl AccountStands {
    /// The state as it is kept.
    pub fn name(self) -> &'static str {
        match self {
            AccountStands::Active => "active",
            AccountStands::NeedsConnecting => "needs connecting",
            AccountStands::NeedsTesting => "needs testing",
        }
    }

    /// Reads Meta's word for it, which has a space in news and an underscore in the list.
    fn read(word: &str) -> Option<AccountStands> {
        match word.to_ascii_lowercase().replace('_', " ").as_str() {
            "active" => Some(AccountStands::Active),
            "needs connecting" => Some(AccountStands::NeedsConnecting),
            "needs testing" => Some(AccountStands::NeedsTesting),
            _ => None,
        }
    }
}

/// One way to take payments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentAccountAtMeta {
    pub name: String,
    /// Meta's word for the payment company, or [`BY_UPI`].
    pub through: String,
    pub upi_id: Option<String>,
    pub stands: AccountStands,
    /// What is sold, and what the payments are for.
    pub merchant_code: Option<String>,
    pub purpose_code: Option<String>,
}

impl PaymentAccountAtMeta {
    /// Reads all of them. Gives nothing when it is no such answer.
    pub fn all(answer: &Value) -> Option<Vec<PaymentAccountAtMeta>> {
        let parts = answer["data"].as_array()?.iter();
        let all = parts.filter_map(|part| part["payment_configurations"].as_array());
        Some(all.flatten().filter_map(Self::read).collect())
    }

    fn read(account: &Value) -> Option<PaymentAccountAtMeta> {
        let word = |value: &Value| {
            let word = value.as_str().filter(|word| !word.is_empty());
            word.map(str::to_string)
        };
        let upi_id = word(&account["merchant_vpa"]);
        let company = word(&account["provider_name"]).map(|name| name.to_ascii_lowercase());
        let company = company.filter(|_| upi_id.is_none());
        Some(PaymentAccountAtMeta {
            name: word(&account["configuration_name"])?,
            through: company.unwrap_or_else(|| BY_UPI.to_string()),
            upi_id,
            stands: AccountStands::read(account["status"].as_str()?)?,
            merchant_code: word(&account["merchant_category_code"]["code"]),
            purpose_code: word(&account["purpose_code"]["code"]),
        })
    }

    /// What Meta is asked with to add it.
    pub fn to_add(&self) -> Value {
        let mut all = json!({
            "configuration_name": self.name,
            "merchant_category_code": self.merchant_code,
            "purpose_code": self.purpose_code,
        });
        match &self.upi_id {
            Some(upi_id) => {
                all["provider_name"] = "upi_vpa".into();
                all["merchant_vpa"] = upi_id.as_str().into();
            }
            None => all["provider_name"] = self.through.as_str().into(),
        }
        all
    }
}

/// Meta told by itself that one of them stands differently now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaymentAccountNews {
    /// Meta's id of the account the numbers are in.
    pub account: String,
    /// In seconds since 1970 (UTC).
    pub at: i64,
}

impl PaymentAccountNews {
    /// Reads one change out of an entry of Meta's event.
    pub fn read(entry: &Value, change: &Value) -> Option<PaymentAccountNews> {
        (change["field"] == PAYMENT_FIELD).then_some(())?;
        Some(PaymentAccountNews {
            account: entry["id"].as_str()?.to_string(),
            at: moment(&entry["time"]).unwrap_or_default(),
        })
    }
}

/// Where somebody accepts Meta's terms for payments, as it stands in Meta's words about them.
pub fn payment_terms_at(words: &str) -> Option<String> {
    let begins = words.find("https://")?;
    let address = words[begins..].split_whitespace().next()?;
    let address = address.trim_end_matches(['.', ',', ')', '"']);
    let host = address.strip_prefix("https://")?.split('/').next()?;
    let of_meta = ["fb.me", "facebook.com", "whatsapp.com", "meta.com"];
    let of_meta = of_meta.iter().any(|own| {
        let before = host.strip_suffix(own);
        before.is_some_and(|before| before.is_empty() || before.ends_with('.'))
    });
    of_meta.then(|| address.to_string())
}
