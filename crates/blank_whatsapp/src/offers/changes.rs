//! What Meta may change by itself in an offer, by the names its service has for it.

use serde_json::{Map, Value, json};

use crate::{MetaMay, OfferChanges};

/// One of the changes, and what Meta calls it. Filtering a picture is two things there. Meta has
/// no name for the links it makes in a message, so that stays a wish kept in Blank.
type Change = (fn(&mut OfferChanges) -> &mut bool, &'static [&'static str]);

const AT_META: [Change; 5] = [
    (
        |changes| &mut changes.image_filtering,
        &["image_touchups", "image_brightness_and_contrast"],
    ),
    (
        |changes| &mut changes.headline_extraction,
        &["text_extraction_for_headline"],
    ),
    (
        |changes| &mut changes.tap_target_title,
        &["text_extraction_for_tap_target"],
    ),
    (
        |changes| &mut changes.text_formatting,
        &["text_formatting_optimization"],
    ),
    (
        |changes| &mut changes.promotion_tag,
        &["auto_promotion_tag"],
    ),
];

const ON: &str = "OPT_IN";
const OFF: &str = "OPT_OUT";

impl OfferChanges {
    /// What these are called where an account or a template is changed.
    pub const AT_META: &'static str = "degrees_of_freedom_spec";

    /// All of them as Meta takes them, for an account or for one template.
    pub fn for_meta(mut self) -> Value {
        let mut all = Map::new();
        for (find, names) in AT_META {
            let status = if *find(&mut self) { ON } else { OFF };
            for name in names {
                all.insert(name.to_string(), json!({ "enroll_status": status }));
            }
        }
        json!({ "creative_features_spec": all })
    }

    /// Reads what Meta says of an account or of a template, over what was known. Nothing when it
    /// says nothing about any of them.
    pub fn read(self, said: &Value) -> Option<OfferChanges> {
        // An account has them inside a list.
        let of = match &said["data"][0] {
            Value::Null => said,
            first => first,
        };
        let listed = of["creative_features_spec"].as_array()?;
        // A template has one entry for each, and an account one entry with all of them.
        let status = |name: &str| {
            let same = |key: &str| key.eq_ignore_ascii_case(name);
            listed.iter().find_map(|entry| match entry["key"].as_str() {
                Some(key) => same(key).then(|| entry["value"]["enroll_status"].as_str())?,
                None => {
                    let mut all = entry.as_object()?.iter();
                    all.find(|(key, _)| same(key))?.1.as_str()
                }
            })
        };
        let (mut read, mut any) = (self, false);
        for (find, names) in AT_META {
            let mut said = names.iter().filter_map(|name| status(name)).peekable();
            if said.peek().is_some() {
                *find(&mut read) = said.any(|status| status == ON);
                any = true;
            }
        }
        any.then_some(read)
    }

    /// The same with what somebody chose. What they said nothing about stays.
    pub fn with(self, chosen: MetaMay) -> OfferChanges {
        OfferChanges {
            image_filtering: chosen.image_filtering.unwrap_or(self.image_filtering),
            headline_extraction: chosen
                .headline_extraction
                .unwrap_or(self.headline_extraction),
            tap_target_title: chosen.tap_target_title.unwrap_or(self.tap_target_title),
            text_formatting: chosen.text_formatting.unwrap_or(self.text_formatting),
            promotion_tag: chosen.promotion_tag.unwrap_or(self.promotion_tag),
            hyperlink_formatting: chosen
                .hyperlink_formatting
                .unwrap_or(self.hyperlink_formatting),
        }
    }
}

impl From<OfferChanges> for MetaMay {
    fn from(changes: OfferChanges) -> MetaMay {
        MetaMay {
            image_filtering: Some(changes.image_filtering),
            headline_extraction: Some(changes.headline_extraction),
            tap_target_title: Some(changes.tap_target_title),
            text_formatting: Some(changes.text_formatting),
            promotion_tag: Some(changes.promotion_tag),
            hyperlink_formatting: Some(changes.hyperlink_formatting),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_and_a_template_say_it_in_their_own_ways() {
        let wanted = OfferChanges {
            image_filtering: true,
            promotion_tag: true,
            hyperlink_formatting: true,
            ..OfferChanges::default()
        };
        let sent = wanted.for_meta();
        let all = sent["creative_features_spec"].as_object().expect("all");
        let status = |of: &Value| of["enroll_status"].clone();
        let account: Map<String, Value> = all
            .iter()
            .map(|(name, of)| (name.clone(), status(of)))
            .collect();
        let account = json!({ "data": [{ "creative_features_spec": [account] }] });
        let template: Vec<Value> = all
            .iter()
            .map(|(name, of)| json!({ "key": name.to_uppercase(), "value": of }))
            .collect();
        let template = json!({ "creative_features_spec": template });
        let known = OfferChanges {
            hyperlink_formatting: true,
            text_formatting: true,
            ..OfferChanges::default()
        };
        assert_eq!(known.read(&account), Some(wanted));
        assert_eq!(known.read(&template), Some(wanted));
        assert_eq!(known.read(&Value::Null), None);
    }
}
