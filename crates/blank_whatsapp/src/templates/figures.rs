//! What Meta counted for a template on one day.

use serde_json::Value;

/// One day of one template. The days are those of UTC.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TemplateDayAtMeta {
    /// Meta's id of the template.
    pub id: String,
    /// When the day began, in seconds since 1970 (UTC).
    pub day: i64,
    pub sent: i32,
    pub delivered: i32,
    pub read: i32,
    /// Every tap on a button, also when one person taps twice.
    pub tapped: i32,
    /// What Meta charged, in ten-thousandths of the account's currency.
    pub cost: i64,
}

impl TemplateDayAtMeta {
    /// The figures Meta has to be asked for.
    pub const METRICS: [&'static str; 5] = ["SENT", "DELIVERED", "READ", "CLICKED", "COST"];

    /// Reads all days of an answer.
    pub fn read_all(said: &Value) -> Vec<TemplateDayAtMeta> {
        let parts = said["data"].as_array().into_iter().flatten();
        let points = parts.flat_map(|part| part["data_points"].as_array().into_iter().flatten());
        points.filter_map(TemplateDayAtMeta::read).collect()
    }

    fn read(point: &Value) -> Option<TemplateDayAtMeta> {
        let count = |value: &Value| {
            let count = value.as_i64().unwrap_or_default();
            i32::try_from(count).unwrap_or_default().max(0)
        };
        let list = |name: &str| point[name].as_array().into_iter().flatten();
        // Each person once is a figure of its own beside all the taps.
        let taps = list("clicked").filter(|tap| tap["type"] != "unique_url_button");
        let spent = list("cost").find(|cost| cost["type"] == "amount_spent");
        let spent = spent.and_then(|cost| cost["value"].as_f64());
        let id = &point["template_id"];
        Some(TemplateDayAtMeta {
            id: id
                .as_str()
                .map(str::to_string)
                .or_else(|| Some(id.as_u64()?.to_string()))?,
            day: point["start"].as_i64()?,
            sent: count(&point["sent"]),
            delivered: count(&point["delivered"]),
            read: count(&point["read"]),
            tapped: taps.map(|tap| count(&tap["count"])).sum(),
            cost: (spent.unwrap_or_default() * 10_000.0).round() as i64,
        })
    }
}
