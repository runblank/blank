//! A product of the owner's list, in the form Meta takes it in.

use serde_json::{Value, json};

use crate::Money;

/// The most characters Meta takes.
const LONGEST_TITLE: usize = 100;
const LONGEST_DESCRIPTION: usize = 5_000;
pub const LONGEST_CODE: usize = 100;

/// How the address of a picture on the web begins.
const ON_THE_WEB: &str = "https://";

/// Words that say there are some left, or none, in a column without a number.
const LEFT: [&str; 5] = ["yes", "true", "t", "in stock", "available"];
const NONE_LEFT: [&str; 8] = [
    "no",
    "false",
    "f",
    "sold out",
    "out of stock",
    "unavailable",
    "not available",
    "none",
];

/// A product as the owner's list has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListedProduct {
    pub code: String,
    pub name: String,
    pub price: Option<Money>,
    /// How many there are. Missing when the list doesn't say.
    pub left: Option<i32>,
    pub about: String,
    /// The name its picture has for Meta, or an address on the web.
    pub picture: Option<String>,
}

/// What is the same for every product of a business.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shop {
    /// What customers know the business as.
    pub name: String,
    /// Where the catalog can be opened.
    pub address: String,
}

impl ListedProduct {
    /// What keeps it from going to Meta.
    pub fn lacks(&self) -> Option<&'static str> {
        let has_price = self.price.as_ref().is_some_and(|price| price.amount > 0);
        match (self.name.is_empty(), self.picture.is_some(), has_price) {
            (true, ..) => Some("no name"),
            (_, false, false) => Some("no picture and no price"),
            (_, false, true) => Some("no picture"),
            (_, true, false) => Some("no price"),
            (_, true, true) => None,
        }
    }

    /// What Meta should have of it. Its picture stands in there by its name. Nothing when
    /// something is missing that Meta needs.
    pub fn wanted(&self, shop: &Shop) -> Option<Value> {
        let price = self.price.as_ref().filter(|_| self.lacks().is_none())?;
        let about = match self.about.is_empty() {
            true => &self.name,
            false => &self.about,
        };
        Some(json!({
            "id": self.code,
            "title": shortened(&self.name, LONGEST_TITLE),
            "description": shortened(about, LONGEST_DESCRIPTION),
            "availability": match self.left {
                Some(..=0) => "out of stock",
                _ => "in stock",
            },
            "condition": "new",
            "price": format!("{} {}", price.plain(), price.currency),
            "link": shop.address,
            "brand": shortened(&shop.name, LONGEST_TITLE),
            "picture": self.picture,
        }))
    }
}

/// One change of a product as it goes to Meta in a package. Without `wanted`, the product is
/// taken out. Under `pictures` lie the pictures that Meta fetches from here.
pub fn change_at_meta(code: &str, wanted: Option<&Value>, pictures: &str) -> Value {
    let Some(mut data) = wanted.cloned() else {
        return json!({ "method": "DELETE", "data": { "id": code } });
    };
    let picture = data.as_object_mut().and_then(|data| data.remove("picture"));
    if let Some(picture) = picture.as_ref().and_then(Value::as_str) {
        let address = match is_on_the_web(picture) {
            true => picture.to_string(),
            false => format!("{pictures}/{picture}.jpg"),
        };
        data["image"] = json!([{ "url": address }]);
    }
    // Also adds a product that Meta doesn't have yet.
    json!({ "method": "UPDATE", "data": data })
}

/// Whether the picture of a row is an address Meta can fetch by itself.
pub fn is_on_the_web(picture: &str) -> bool {
    picture.starts_with(ON_THE_WEB)
}

fn shortened(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let start: String = text.chars().take(most - 1).collect();
    format!("{}…", start.trim_end())
}

/// Reads the price of a row, which can be a number or written out, such as `₹2,400`. A price
/// of 0 is none.
pub fn price_in(written: &str, currency: &str) -> Option<Money> {
    let (before, from) = written.split_at(written.find(|letter: char| letter.is_ascii_digit())?);
    let of_number = |letter: char| {
        letter.is_ascii_digit() || letter.is_whitespace() || matches!(letter, '.' | ',')
    };
    let end = from.find(|letter| !of_number(letter));
    let (number, behind) = from.split_at(end.unwrap_or(from.len()));
    // Two numbers, such as `100-200`, are no price.
    if before.contains('-') || behind.contains(|letter: char| letter.is_ascii_digit()) {
        return None;
    }
    let number = number.replace(char::is_whitespace, "");
    let number = number.trim_end_matches(['.', ',']);
    let last = number.rfind(['.', ',']);
    let is_part = |place: usize| {
        let (sign, behind) = (&number[place..=place], number.len() - place - 1);
        let others = if sign == "." { "," } else { "." };
        let once = number.matches(sign).count() == 1;
        // Three digits behind a comma are thousands, as in `2,400`.
        once && (sign == "." || behind < 3 || number.contains(others))
    };
    let (whole, part) = match last.filter(|place| is_part(*place)) {
        Some(place) => (&number[..place], &number[place + 1..]),
        None => (number, ""),
    };
    let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
    let units: f64 = format!("{whole}.{part}0").parse().ok()?;
    Money::near(units, currency).filter(|price| price.amount > 0)
}

/// Reads how many there are, which can be a number or a word. Nothing when it doesn't say how
/// many.
pub fn left_in(written: &str) -> Option<i32> {
    let written = written.trim().to_lowercase();
    if LEFT.contains(&written.as_str()) || written.is_empty() {
        return None;
    }
    if NONE_LEFT.contains(&written.as_str()) {
        return Some(0);
    }
    let number: f64 = written.replace([',', ' '], "").parse().ok()?;
    number
        .is_finite()
        .then(|| number.floor().clamp(0., f64::from(i32::MAX)) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_are_read_as_people_write_them() {
        let read = |written: &str| price_in(written, "INR").map(|price| price.amount);
        for (written, amount) in [
            ("2400", 240_000),
            ("2400.5", 240_050),
            ("2 400 INR", 240_000),
            ("₹2,400", 240_000),
            ("Rs. 1,23,456.50", 12_345_650),
            ("2.400,50 €", 240_050),
            ("1.234.567", 123_456_700),
            ("12,5", 1_250),
            ("3200.000", 320_000),
        ] {
            assert_eq!(read(written), Some(amount), "{written}");
        }
        for none in ["", "0", "0.00", "on request", "-5", "100-200"] {
            assert_eq!(read(none), None, "{none}");
        }
    }

    #[test]
    fn a_word_says_as_much_as_a_number() {
        for (written, left) in [
            ("12", Some(12)),
            ("2.5", Some(2)),
            ("-1", Some(0)),
            ("Sold out", Some(0)),
            ("false", Some(0)),
            ("Yes", None),
            ("", None),
        ] {
            assert_eq!(left_in(written), left, "{written}");
        }
    }

    #[test]
    fn only_a_whole_product_goes_to_meta() {
        let shop = Shop::default();
        let mut product = ListedProduct {
            code: "a".to_string(),
            name: "Shelf".to_string(),
            price: price_in("3200", "INR"),
            left: Some(0),
            picture: Some("key".to_string()),
            ..ListedProduct::default()
        };
        let wanted = product.wanted(&shop);
        let change = change_at_meta("a", wanted.as_ref(), "https://here");
        let data = &change["data"];
        assert_eq!(change["method"], "UPDATE");
        assert_eq!(data["price"], "3200.00 INR");
        assert_eq!(data["description"], "Shelf");
        assert_eq!(data["availability"], "out of stock");
        assert_eq!(data["image"][0]["url"], "https://here/key.jpg");
        assert!(data["picture"].is_null());

        product.picture = None;
        assert_eq!(product.lacks(), Some("no picture"));
        let change = change_at_meta("a", product.wanted(&shop).as_ref(), "");
        assert_eq!(change["method"], "DELETE");
    }
}
