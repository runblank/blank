//! New variables for the words of a template: `{{1}}` or `{{first_name}}`.

use blank_whatsapp::{
    VariableKind,
    rules::text::{variables, written},
};

/// The names offered for variables, in this order.
const NAMES: [&str; 10] = [
    "first_name",
    "discount",
    "last_day",
    "due_date",
    "amount",
    "item",
    "place",
    "visit_time",
    "order_number",
    "staff_name",
];

/// What the variable at `place`, counted from 0, is called when the form names it.
pub fn variable_name(place: usize, kind: VariableKind) -> String {
    match (kind, NAMES.get(place)) {
        (VariableKind::Number, _) => (place + 1).to_string(),
        (VariableKind::Name, Some(name)) => (*name).to_string(),
        (VariableKind::Name, None) => {
            format!("detail_{}", char::from(b'a' + (place % 26) as u8))
        }
    }
}

/// The variable that "Add variable" puts into `text`: the next number, or a name that isn't
/// used yet.
pub fn next_variable(text: &str, kind: VariableKind) -> String {
    let used = variables(text);
    let is_free = |name: &&&str| !used.iter().any(|used| used == **name);
    let free = match kind {
        VariableKind::Number => None,
        VariableKind::Name => NAMES.iter().find(is_free),
    };
    match free {
        Some(name) => written(name),
        None => written(&variable_name(used.len(), kind)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_variable_is_one_that_is_free() {
        assert_eq!(next_variable("Hi", VariableKind::Number), "{{1}}");
        assert_eq!(next_variable("Hi {{1}}", VariableKind::Number), "{{2}}");
        let named = |text| next_variable(text, VariableKind::Name);
        assert_eq!(named("Hi {{first_name}}"), "{{discount}}");
        let all: String = NAMES.iter().map(|name| written(name)).collect();
        assert_eq!(named(&all), "{{detail_k}}");
    }
}
