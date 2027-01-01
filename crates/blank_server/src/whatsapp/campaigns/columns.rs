//! The columns a campaign names, by the names its list shows them under.

use std::collections::BTreeMap;

use blank_core::Filter;
use blank_db::WhatsAppListColumns;
use blank_whatsapp::{
    CampaignAudience, Keeps, Refusal, Template, ValueFrom,
    refusals::campaigns::no_list_with_phones,
    rules::values::{Takes, slots},
};
use serde_json::Value;

/// Finds the list, by its name or its id.
pub(super) fn list<'l>(
    lists: &'l [WhatsAppListColumns],
    named: &str,
) -> Result<&'l WhatsAppListColumns, Refusal> {
    let found = lists
        .iter()
        .find(|list| list.id == named || list.name == named);
    found.ok_or_else(|| match lists {
        [] => no_list_with_phones(),
        lists => {
            let names: Vec<&str> = lists.iter().map(|list| list.name.as_str()).collect();
            Refusal::at("audience", format!("list is one of {}.", names.join(", ")))
        }
    })
}

/// A name without what people write in one way or another.
fn plain(name: &str) -> String {
    let letters = name.chars().filter(|letter| !matches!(letter, '_' | ' '));
    letters.flat_map(char::to_lowercase).collect()
}

/// What the list shows a column as. An agent can know it by its name in the table.
fn shown(list: &WhatsAppListColumns, named: &str) -> Option<String> {
    let mut columns = list.columns.iter();
    let exact = columns.find(|(shown, _)| shown == named);
    let alike = || {
        let mut columns = list.columns.iter();
        columns.find(|(shown, in_table)| {
            in_table.as_deref() == Some(named) || plain(shown) == plain(named)
        })
    };
    exact.or_else(alike).map(|(shown, _)| shown.clone())
}

fn no_column(at: String, list: &WhatsAppListColumns) -> Refusal {
    let names: Vec<&str> = list.columns.iter().map(|(name, _)| name.as_str()).collect();
    let why = format!("The columns of {} are {}.", list.name, names.join(", "));
    Refusal::at(at, why)
}

/// What narrows the list, and what is wrong with it.
pub(super) fn filters(
    list: &WhatsAppListColumns,
    audience: &CampaignAudience,
) -> (Vec<Filter>, Vec<Refusal>) {
    let (mut filters, mut wrong) = (Vec::new(), Vec::new());
    for (named, keeps) in &audience.filters {
        match shown(list, named) {
            Some(column) => filters.push(filter(column, keeps)),
            None => wrong.push(no_column(format!("audience.filters.{named}"), list)),
        }
    }
    (filters, wrong)
}

fn filter(column: String, keeps: &Keeps) -> Filter {
    let written = |value: &Value| match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    let (keep, from, to) = match keeps {
        Keeps::Values(values) => (values.iter().map(written).collect(), None, None),
        Keeps::Between(between) => {
            let end = |end: &Option<Value>| end.as_ref().map(written);
            (Vec::new(), end(&between.from), end(&between.to))
        }
    };
    Filter {
        column,
        keep,
        from,
        to,
    }
}

/// Puts the shown name of each column into the values, and gives what is wrong.
pub(super) fn values(
    list: &WhatsAppListColumns,
    template: &Template,
    values: &mut BTreeMap<String, ValueFrom>,
) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    for slot in slots(template) {
        let Some(ValueFrom::Column(named)) = values.get_mut(&slot.key) else {
            continue;
        };
        let at = format!("values.{}", slot.key);
        if same_for_everybody(slot.takes) {
            wrong.push(Refusal::at(at, format!("{} takes a text.", slot.key)));
            continue;
        }
        match shown(list, named) {
            Some(column) => *named = column,
            None => wrong.push(no_column(at, list)),
        }
    }
    wrong
}

/// Whether a value is picked once, such as a product.
fn same_for_everybody(takes: Takes) -> bool {
    use Takes::{Account, Product, Products, Sections, State};
    matches!(takes, Account | Product | Products | Sections | State)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_found_by_either_of_its_names() {
        let columns = [
            ("First name", Some("first_name")),
            ("Last order", Some("ordered_on")),
            ("Orders", None),
        ];
        let columns = columns.map(|(shown, in_table)| (shown.into(), in_table.map(String::from)));
        let list = WhatsAppListColumns {
            id: "customers".to_string(),
            name: "Customers".to_string(),
            columns: columns.to_vec(),
        };
        let shown = |named| super::shown(&list, named);
        assert_eq!(shown("First name").as_deref(), Some("First name"));
        assert_eq!(shown("first_name").as_deref(), Some("First name"));
        assert_eq!(shown("ordered_on").as_deref(), Some("Last order"));
        assert_eq!(shown("last_order").as_deref(), Some("Last order"));
        assert_eq!(shown("City"), None);
    }
}
