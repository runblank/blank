//! Who filled in a flow, in the owner's lists: what a new row says about them.

use blank_core::FieldKind;
use serde_json::{Map, Value};

use crate::edits::{HandColumn, HandDecl};

/// Who filled it in. It has no `Debug`, so that it is never printed by accident.
#[derive(Clone)]
pub struct WhatsAppAnswering {
    pub person: String,
    /// `+` and digits.
    pub phone: Option<String>,
}

impl HandColumn {
    /// Whether the list shows it under this name.
    pub(super) fn is(&self, label: &str) -> bool {
        self.view_column.as_deref() == Some(label)
    }

    /// As much of somebody's name as it is for, when its own name says that it holds one.
    fn name_of<'a>(&self, person: &'a str) -> Option<&'a str> {
        let shown = self.view_column.as_deref().unwrap_or_default();
        let whole = format!("{shown} {}", self.table_column).to_lowercase();
        let (first, last) = person.split_once(' ').unwrap_or((person, person));
        match whole.contains("name") {
            true if whole.contains("first") => Some(first),
            true if whole.contains("last") => Some(last.trim()),
            true => Some(person),
            false => None,
        }
    }
}

/// Writes who it was into the list's own columns for that: the phone number, and the name
/// into the column that names a row. What they answered themselves stays.
pub(super) fn fill_in(
    declared: &HandDecl,
    shown: &[String],
    who: &WhatsAppAnswering,
    row: &mut Map<String, Value>,
) {
    let phone = declared
        .columns
        .iter()
        .find(|column| column.spec.kind == FieldKind::Phone);
    let names = shown
        .iter()
        .find(|shown| !phone.is_some_and(|phone| phone.is(shown)));
    if let (Some(column), Some(phone)) = (phone, &who.phone) {
        row.entry(column.table_column.clone())
            .or_insert_with(|| phone.as_str().into());
    }
    let person = who.person.trim();
    if person.is_empty() {
        return;
    }
    for column in &declared.columns {
        if column.spec.kind != FieldKind::Text || row.contains_key(&column.table_column) {
            continue;
        }
        let names_it = names.is_some_and(|names| column.is(names));
        let name = match column.name_of(person) {
            Some(name) if names_it || column.spec.required => name,
            None if names_it => person,
            _ => continue,
        };
        row.insert(column.table_column.clone(), name.into());
    }
}
