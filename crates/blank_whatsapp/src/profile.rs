//! What customers see of a business in WhatsApp, as Meta keeps it.

use serde_json::{Map, Value, json};

/// The kinds of business: Meta's own word for each and its name on the screen.
const CATEGORIES: [(&str, &str); 17] = [
    ("AUTO", "Automotive"),
    ("BEAUTY", "Beauty, spa and salon"),
    ("APPAREL", "Clothing and apparel"),
    ("EDU", "Education"),
    ("ENTERTAIN", "Entertainment"),
    ("EVENT_PLAN", "Event planning and service"),
    ("FINANCE", "Finance and banking"),
    ("GROCERY", "Food and grocery"),
    ("HOTEL", "Hotel and lodging"),
    ("HEALTH", "Medical and health"),
    ("NONPROFIT", "Nonprofit"),
    ("PROF_SERVICES", "Professional services"),
    ("GOVT", "Public service"),
    ("RESTAURANT", "Restaurant"),
    ("RETAIL", "Shopping and retail"),
    ("TRAVEL", "Travel and transportation"),
    ("OTHER", "Other"),
];

/// The names of the kinds of business, in the order they are chosen from.
pub fn business_categories() -> impl Iterator<Item = &'static str> {
    CATEGORIES.iter().map(|(_, name)| *name)
}

/// The profile of a number. It has no `Debug`, because the address and the email address of
/// a business stand in it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ProfileAtMeta {
    /// By its name on the screen. Empty when Meta has none.
    pub category: String,
    pub about: String,
    pub description: String,
    pub address: String,
    pub email: String,
    pub websites: Vec<String>,
    /// Where the photo can be fetched.
    pub photo: Option<String>,
}

impl ProfileAtMeta {
    /// What Meta has to be asked for, so that a profile can be read.
    pub const FIELDS: &'static str =
        "about,address,description,email,profile_picture_url,websites,vertical";

    pub fn read(said: &Value) -> Option<ProfileAtMeta> {
        let said = said["data"].get(0)?;
        let text = |name: &str| said[name].as_str().unwrap_or_default().to_string();
        let kind = text("vertical");
        let category = match CATEGORIES.iter().find(|(word, _)| *word == kind) {
            Some((_, name)) => name,
            None if kind.is_empty() => "",
            // Meta has a few more, such as for alcohol, which nobody can choose here.
            None => "Other",
        };
        let websites = said["websites"].as_array().into_iter().flatten();
        Some(ProfileAtMeta {
            category: category.to_string(),
            about: text("about"),
            description: text("description"),
            address: text("address"),
            email: text("email"),
            websites: websites
                .filter_map(|website| website.as_str())
                .filter(|website| !website.is_empty())
                .map(str::to_string)
                .collect(),
            photo: Some(text("profile_picture_url")).filter(|photo| !photo.is_empty()),
        })
    }

    /// What Meta has to be told, so that this becomes `new`. Empty when nothing changes.
    pub fn changes(&self, new: &ProfileAtMeta) -> Map<String, Value> {
        let mut changes = Map::new();
        let texts = [
            ("about", &self.about, &new.about),
            ("description", &self.description, &new.description),
            ("address", &self.address, &new.address),
            ("email", &self.email, &new.email),
        ];
        for (name, old, new) in texts {
            if old != new {
                changes.insert(name.to_string(), json!(new));
            }
        }
        if self.websites != new.websites {
            changes.insert("websites".to_string(), json!(new.websites));
        }
        let kind = CATEGORIES.iter().find(|(_, name)| *name == new.category);
        if self.category != new.category
            && let Some((word, _)) = kind
        {
            changes.insert("vertical".to_string(), json!(word));
        }
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changes_is_told() {
        let said = json!({ "data": [{
            "about": "Open Monday to Saturday", "vertical": "ALCOHOL",
            "websites": ["https://example.com"],
        }] });
        let Some(now) = ProfileAtMeta::read(&said) else {
            panic!("the profile was not read");
        };
        assert!(now.changes(&now).is_empty());
        let new = ProfileAtMeta {
            category: "Restaurant".to_string(),
            email: "hello@example.com".to_string(),
            ..now.clone()
        };
        let told = json!({ "vertical": "RESTAURANT", "email": "hello@example.com" });
        assert_eq!(Value::from(now.changes(&new)), told);
    }
}
