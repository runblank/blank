//! What Meta counts of offers beside the messages themselves: how similar businesses do, and what
//! people did on the website after they tapped.

use serde_json::Value;

/// What the best quarter of similar businesses reach, in percent of the delivered messages.
#[derive(Clone, Debug, PartialEq)]
pub struct OthersReach {
    /// The day up to which Meta compared, as `YYYY-MM-DD`.
    pub day: String,
    pub read: f64,
    pub tapped: f64,
}

/// What people did on the website on one day of UTC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebsiteDay {
    /// As `YYYY-MM-DD`.
    pub day: String,
    pub added_to_cart: i32,
    pub purchases: i32,
    /// What they bought for, in ten-thousandths of the account's currency.
    pub sales: i64,
}

/// Meta writes its figures as texts here.
fn figure(value: &Value) -> Option<f64> {
    let known = value.as_str().and_then(|text| text.parse().ok());
    known.or_else(|| value.as_f64()).filter(|n| *n >= 0.0)
}

fn rows(said: &Value) -> impl Iterator<Item = &Value> {
    said["data"].as_array().into_iter().flatten()
}

impl OthersReach {
    /// The figures Meta has to be asked for.
    pub const ASKED: &'static str =
        "marketing_messages_read_rate_benchmark,marketing_messages_click_rate_benchmark";

    /// Nothing when Meta doesn't compare, for example because too few messages went out.
    pub fn read(said: &Value) -> Option<OthersReach> {
        let row = rows(said).next()?;
        Some(OthersReach {
            day: row["date_stop"].as_str()?.to_string(),
            read: figure(&row["marketing_messages_read_rate_benchmark"])?,
            tapped: figure(&row["marketing_messages_click_rate_benchmark"])?,
        })
    }
}

impl WebsiteDay {
    /// The figures Meta has to be asked for.
    pub const ASKED: &'static str = "marketing_messages_website_add_to_cart,\
        marketing_messages_website_purchase,marketing_messages_website_purchase_values";

    /// Reads every day on which somebody did something.
    pub fn read_all(said: &Value) -> Vec<WebsiteDay> {
        let count = |value: &Value| figure(value).unwrap_or_default() as i32;
        let days = rows(said).filter_map(|row| {
            let sales = figure(&row["marketing_messages_website_purchase_values"]);
            Some(WebsiteDay {
                day: row["date_start"].as_str()?.to_string(),
                added_to_cart: count(&row["marketing_messages_website_add_to_cart"]),
                purchases: count(&row["marketing_messages_website_purchase"]),
                sales: (sales.unwrap_or_default() * 10_000.0).round() as i64,
            })
        });
        let nothing = |day: &WebsiteDay| day.added_to_cart == 0 && day.purchases == 0;
        days.filter(|day| !nothing(day)).collect()
    }
}
