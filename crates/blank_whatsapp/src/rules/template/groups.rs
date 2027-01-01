//! What can be wrong with a group of templates.

use crate::{Refusal, SaveTemplateGroup, refusals::name_taken, rules::text::too_long};

pub const LONGEST_GROUP_NAME: usize = 256;
pub const LONGEST_GROUP_NOTE: usize = 512;

/// `taken` is whether another group has this name.
pub fn check_group(group: &SaveTemplateGroup, taken: bool) -> Vec<Refusal> {
    let mut wrong = Vec::new();
    if group.name.trim().is_empty() {
        wrong.push(Refusal::empty("name", "Enter a name."));
    }
    wrong.extend(taken.then(|| name_taken("a group")));
    wrong.extend(too_long("name", &group.name, LONGEST_GROUP_NAME));
    wrong.extend(too_long("note", &group.note, LONGEST_GROUP_NOTE));
    if group.templates.is_empty() {
        wrong.push(Refusal::empty("templates", "Add at least one template."));
    }
    wrong
}
