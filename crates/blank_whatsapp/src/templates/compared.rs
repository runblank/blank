//! What Meta says when two templates are held against each other.

use std::collections::BTreeMap;

use serde_json::Value;

/// The fewest times both were sent before Meta compares them.
pub const FEWEST_COMPARED: u64 = 1_000;

/// How many days back Meta compares.
pub const COMPARED_DAYS: [u32; 4] = [7, 30, 60, 90];

/// Two templates by Meta's ids.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ComparedAtMeta {
    /// The one that fewer people blocked.
    pub fewer_blocked: Option<String>,
    pub sent: BTreeMap<String, u64>,
    /// Why people blocked each of them most often, in words.
    pub reasons: BTreeMap<String, &'static str>,
}

impl ComparedAtMeta {
    pub fn read(said: &Value) -> ComparedAtMeta {
        let mut compared = ComparedAtMeta::default();
        for metric in said["data"].as_array().into_iter().flatten() {
            let values = |name: &str| -> Vec<(String, Value)> {
                let values = metric[name].as_array().into_iter().flatten();
                let values = values.filter_map(|one| {
                    Some((one["key"].as_str()?.to_string(), one["value"].clone()))
                });
                values.collect()
            };
            match metric["metric"].as_str() {
                Some("BLOCK_RATE") => {
                    let first = metric["order_by_relative_metric"][0].as_str();
                    compared.fewer_blocked = first.map(str::to_string);
                }
                Some("MESSAGE_SENDS") => {
                    let sent = values("number_values").into_iter();
                    compared.sent = sent
                        .filter_map(|(id, value)| Some((id, value.as_u64()?)))
                        .collect();
                }
                Some("TOP_BLOCK_REASON") => {
                    let reasons = values("string_values").into_iter();
                    compared.reasons = reasons
                        .filter_map(|(id, value)| Some((id, reason(value.as_str()?))))
                        .collect();
                }
                _ => {}
            }
        }
        compared
    }
}

fn reason(name: &str) -> &'static str {
    match name {
        "NO_LONGER_NEEDED" => "No longer needed",
        "SPAM" => "Spam",
        "NO_SIGN_UP" => "Did not sign up",
        "OFFENSIVE_MESSAGES" => "Offensive messages",
        "NO_REASON" | "NO_REASON_GIVEN" | "UNKNOWN_BLOCK_REASON" => "No reason given",
        _ => "Other",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn metas_own_example_is_read() {
        let [first, second] = ["5289179717853347", "1533406637136032"];
        let compared = ComparedAtMeta::read(&json!({ "data": [
            { "metric": "BLOCK_RATE", "type": "RELATIVE",
              "order_by_relative_metric": [second, first] },
            { "metric": "MESSAGE_SENDS", "type": "NUMBER_VALUES", "number_values": [
                { "key": first, "value": 1273 }, { "key": second, "value": 1042 }] },
            { "metric": "TOP_BLOCK_REASON", "type": "STRING_VALUES", "string_values": [
                { "key": first, "value": "UNKNOWN_BLOCK_REASON" },
                { "key": second, "value": "UNKNOWN_BLOCK_REASON" }] },
        ]}));
        assert_eq!(compared.fewer_blocked.as_deref(), Some(second));
        assert_eq!(compared.sent[first], 1273);
        assert_eq!(compared.reasons[second], "No reason given");
    }
}
