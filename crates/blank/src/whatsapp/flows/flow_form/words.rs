//! Where the words of each field stand in a flow. A field is known by the name that the rules
//! have for it, such as `name`.

use blank_whatsapp::Flow;

/// What the flow says in the field `at`. `None` when it has no such field.
pub fn read(flow: &Flow, at: &str) -> Option<String> {
    (at == "name").then(|| flow.name.clone())
}

/// Puts `words` into the field `at`. Does nothing when the flow has no such field.
pub fn write(flow: &mut Flow, at: &str, words: String) {
    if at == "name" {
        flow.name = words;
    }
}
