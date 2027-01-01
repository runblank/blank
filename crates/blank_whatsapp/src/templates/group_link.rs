//! The link to a group as a message: the words around it, and the template that carries it.

use std::collections::BTreeMap;

use crate::{Template, rules::text::replace_brackets};

/// What a ready template takes that carries the link to a group.
pub const TAKES_GROUP: &str = "GROUP_ID";

/// The words around the link when there is no template to take them from.
const WORDS: &str = "Hi {{1}}, here is the link to our group.\n\n{{2}}";

/// Somebody whose name isn't known.
const NO_NAME: &str = "there";

/// The first name of somebody, to call them by.
fn first_name(person: &str) -> &str {
    // Somebody without a name can stand here with their username or phone number.
    let named = person.split_whitespace().next();
    named
        .filter(|name| !name.starts_with(['@', '+']))
        .unwrap_or(NO_NAME)
}

impl Template {
    /// What goes in for each variable of a template that carries the link to a group. `group` is
    /// Meta's id of it, or the link itself.
    pub fn group_values(&self, person: &str, group: &str) -> BTreeMap<String, String> {
        let value = |takes: &str| match takes {
            TAKES_GROUP => group,
            _ => first_name(person),
        };
        let all = self.ready_types.iter();
        all.map(|(name, takes)| (name.clone(), value(takes).to_string()))
            .collect()
    }
}

/// The words with which the link goes to somebody, as the template has them.
pub fn group_link_text(template: Option<&Template>, person: &str, link: &str) -> String {
    let (words, values) = match template {
        Some(template) => (&*template.body, template.group_values(person, link)),
        None => {
            let values = [("1", first_name(person)), ("2", link)];
            let values = values.map(|(name, value)| (name.to_string(), value.to_string()));
            (WORDS, values.into())
        }
    };
    replace_brackets(words, |name| values.get(name).cloned().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_goes_with_the_words_of_its_template() {
        let template = Template {
            body: "{{2}} is for you, {{1}}".to_string(),
            ready_types: [("1", "TEXT"), ("2", TAKES_GROUP)]
                .map(|(name, takes)| (name.to_string(), takes.to_string()))
                .into(),
            ..Template::default()
        };
        let text = group_link_text(Some(&template), "Ella Moore", "link");
        assert_eq!(text, "link is for you, Ella");
        let text = group_link_text(None, "+919000000031", "link");
        assert_eq!(text, "Hi there, here is the link to our group.\n\nlink");
    }
}
