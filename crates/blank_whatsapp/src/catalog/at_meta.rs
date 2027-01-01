//! A product as Meta has it, and what Meta says about it.

use serde_json::Value;

use super::price_in;
use crate::Money;

/// A product of a catalog at Meta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductAtMeta {
    /// Meta's id of it.
    pub id: String,
    pub code: String,
    pub name: String,
    pub about: String,
    pub price: Option<Money>,
    pub in_stock: bool,
    /// Where its picture can be fetched.
    pub picture: Option<String>,
    /// Missing when Meta doesn't say, also as long as it hasn't begun to check.
    pub stands: Option<ProductStands>,
    /// Why Meta rejected it, in Meta's words.
    pub why: Option<String>,
    /// Meta couldn't fetch the picture it was told of.
    pub no_picture: bool,
}

/// What Meta's review says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductStands {
    Shown,
    InReview,
    Rejected,
}

impl ProductAtMeta {
    /// What Meta has to be asked for, so that a product can be read.
    pub const FIELDS: &'static str = "id,retailer_id,name,description,price,currency,\
         availability,image_url,review_status,review_rejection_reasons,\
         capability_to_review_status,image_fetch_status";

    pub fn read(said: &Value) -> Option<ProductAtMeta> {
        let text = |name: &str| said[name].as_str().unwrap_or_default().to_string();
        let given = |name: &str| Some(text(name)).filter(|text| !text.is_empty());
        let stands = ProductStands::read(said);
        let reasons = said["review_rejection_reasons"].as_array();
        let reasons = reasons.into_iter().flatten().filter_map(Value::as_str);
        // A reason that is only one of Meta's words for programs says nothing to a person.
        let reasons: Vec<&str> = reasons.filter(|reason| reason.contains(' ')).collect();
        Some(ProductAtMeta {
            id: given("id")?,
            code: given("retailer_id")?,
            name: text("name"),
            about: text("description"),
            price: given("currency").and_then(|currency| price_in(&text("price"), &currency)),
            in_stock: text("availability") != "out of stock",
            picture: given("image_url"),
            stands,
            why: (stands == Some(ProductStands::Rejected) && !reasons.is_empty())
                .then(|| reasons.join(" ")),
            no_picture: text("image_fetch_status") == "FETCH_FAILED",
        })
    }
}

impl ProductStands {
    /// What is said for WhatsApp counts before what is said for everything at Meta.
    fn read(said: &Value) -> Option<ProductStands> {
        let all = said["capability_to_review_status"].as_array();
        let mut all = all.into_iter().flatten();
        let for_whatsapp = all.find(|one| {
            let key = one["key"].as_str().unwrap_or_default();
            key.to_ascii_lowercase().contains("whatsapp")
        });
        let for_whatsapp = for_whatsapp.and_then(|one| ProductStands::of(&one["value"]));
        for_whatsapp.or_else(|| ProductStands::of(&said["review_status"]))
    }

    fn of(word: &Value) -> Option<ProductStands> {
        match word.as_str()?.to_ascii_lowercase().as_str() {
            "approved" => Some(ProductStands::Shown),
            // Somebody changed it since Meta looked at it.
            "pending" | "outdated" => Some(ProductStands::InReview),
            "rejected" => Some(ProductStands::Rejected),
            _ => None,
        }
    }

    /// As it stands in Blank's tables.
    pub fn name(self) -> &'static str {
        match self {
            ProductStands::Shown => "shown",
            ProductStands::InReview => "in review",
            ProductStands::Rejected => "rejected",
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn whatsapp_has_the_last_word_about_a_product() {
        let read = |said: Value| ProductAtMeta::read(&said).unwrap();
        let mut said = json!({
            "id": "8", "retailer_id": "a", "name": "Shelf", "price": "₹3,200.00",
            "currency": "INR", "review_status": "rejected",
            "review_rejection_reasons": ["POLICY", "It can't be sold."],
        });
        let product = read(said.clone());
        assert_eq!(product.price, Money::of(3200., "INR"));
        assert_eq!(product.stands, Some(ProductStands::Rejected));
        assert_eq!(product.why.as_deref(), Some("It can't be sold."));

        said["capability_to_review_status"] = json!([{ "key": "SHOPS", "value": "REJECTED" }, { "key": "WHATSAPP", "value": "APPROVED" }]);
        let product = read(said);
        assert_eq!(
            (product.stands, product.why),
            (Some(ProductStands::Shown), None)
        );
    }
}
