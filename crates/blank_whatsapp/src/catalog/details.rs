//! What a business that sells online in India says about itself, as Meta takes it.

use serde_json::{Map, Value, json};

use crate::{ReachedAt, SetBusinessDetails, rules::selling::BUSINESS_KINDS};

/// Meta's words for the kinds of business, in the order of their names.
const AT_META: [&str; BUSINESS_KINDS.len()] = [
    "PRIVATE_COMPANY",
    "PUBLIC_COMPANY",
    "LIMITED_LIABILITY_PARTNERSHIP",
    "PARTNERSHIP",
    "SOLE_PROPRIETORSHIP",
    OTHER,
];
const OTHER: &str = "OTHER";

impl SetBusinessDetails {
    /// What Meta is told about a number of this business.
    pub fn for_meta(&self) -> Value {
        let word = self.word();
        let mut told = json!({
            "messaging_product": "whatsapp",
            "entity_name": self.legal_name.trim(),
            "entity_type": word,
            "grievance_officer_details": self.grievance_officer.for_meta(),
            "customer_care_details": self.care.for_meta(),
        });
        if word == OTHER {
            told["entity_type_custom"] = self.kind.trim().into();
        }
        if self.may_be_unregistered() {
            told["is_registered"] = self.registered.unwrap_or(true).into();
        }
        told
    }

    /// Reads what Meta has about a number.
    pub fn from_meta(said: &Value) -> Option<SetBusinessDetails> {
        let said = said["data"].get(0)?;
        let text = |name: &str| said[name].as_str().unwrap_or_default().to_string();
        let word = text("entity_type");
        let kind = match AT_META.iter().position(|known| *known == word) {
            Some(place) if word != OTHER => BUSINESS_KINDS[place].to_string(),
            _ => text("entity_type_custom"),
        };
        Some(SetBusinessDetails {
            legal_name: Some(text("entity_name")).filter(|name| !name.is_empty())?,
            kind,
            registered: said["is_registered"].as_bool(),
            grievance_officer: ReachedAt::from_meta(&said["grievance_officer_details"]),
            care: ReachedAt::from_meta(&said["customer_care_details"]),
        })
    }

    /// The same, with what is known already in place of what isn't said.
    pub fn or(self, known: SetBusinessDetails) -> SetBusinessDetails {
        SetBusinessDetails {
            legal_name: or(self.legal_name, known.legal_name),
            kind: or(self.kind, known.kind),
            registered: self.registered.or(known.registered),
            grievance_officer: self.grievance_officer.or(known.grievance_officer),
            care: self.care.or(known.care),
        }
    }

    /// Its kind alone doesn't say that it is registered.
    pub fn may_be_unregistered(&self) -> bool {
        matches!(self.word(), "PARTNERSHIP" | OTHER)
    }

    fn word(&self) -> &'static str {
        let kind = self.kind.trim();
        let mut kinds = BUSINESS_KINDS.iter().zip(AT_META);
        let known = kinds.find(|(name, _)| name.eq_ignore_ascii_case(kind));
        known.map_or(OTHER, |(_, word)| word)
    }
}

impl ReachedAt {
    fn for_meta(&self) -> Value {
        let fields = [
            ("name", &self.name),
            ("email", &self.email),
            ("mobile_number", &self.phone),
            ("landline_number", &self.landline),
        ];
        let fields = fields
            .into_iter()
            .filter(|(_, value)| !value.trim().is_empty());
        let fields = fields.map(|(name, value)| (name.to_string(), value.trim().into()));
        Value::Object(fields.collect::<Map<String, Value>>())
    }

    fn from_meta(said: &Value) -> ReachedAt {
        let text = |name: &str| said[name].as_str().unwrap_or_default().to_string();
        ReachedAt {
            name: text("name"),
            email: text("email"),
            phone: text("mobile_number"),
            landline: text("landline_number"),
        }
    }

    fn or(self, known: ReachedAt) -> ReachedAt {
        ReachedAt {
            name: or(self.name, known.name),
            email: or(self.email, known.email),
            phone: or(self.phone, known.phone),
            landline: or(self.landline, known.landline),
        }
    }
}

fn or(said: String, known: String) -> String {
    match said.trim().is_empty() {
        true => known,
        false => said,
    }
}
