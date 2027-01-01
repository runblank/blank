//! A campaign that changed in two places: in the form and in the workspace.

use std::mem;

use blank_whatsapp::MetaChooses;

use super::{
    chosen::Chosen,
    written::{Written, template_of},
};

/// Takes over what somebody else changed since the campaign was `known`, and leaves alone what
/// was changed here.
pub fn merge(mine: &mut Written, known: &Written, theirs: &Written) {
    take(&mut mine.name, &known.name, &theirs.name);
    take(&mut mine.from, &known.from, &theirs.from);
    take(&mut mine.at, &known.at, &theirs.at);
    take(
        &mut mine.highest_price,
        &known.highest_price,
        &theirs.highest_price,
    );
    // The columns of its list may have been read at another time.
    let people = |written: &Written| written.audience.as_ref().map(Chosen::saved);
    if people(mine) == people(known) {
        mine.audience.clone_from(&theirs.audience);
    }
    let template = |written: &Written| written.template.as_ref().map(template_of);
    if template(mine) == template(known) {
        mine.template.clone_from(&theirs.template);
    }
    // The values belong to the variables of one template.
    if template(mine) == template(theirs) {
        let here = mem::replace(&mut mine.values, theirs.values.clone());
        for (key, value) in here {
            if known.values.get(&key) != Some(&value) && mine.values.contains_key(&key) {
                mine.values.insert(key, value);
            }
        }
    }
    match (
        &mut mine.meta_chooses,
        &known.meta_chooses,
        &theirs.meta_chooses,
    ) {
        (Some(mine), Some(known), Some(theirs)) => merge_choice(mine, known, theirs),
        (mine, known, theirs) => take(mine, known, theirs),
    }
}

fn merge_choice(mine: &mut MetaChooses, known: &MetaChooses, theirs: &MetaChooses) {
    take(&mut mine.looks_for, &known.looks_for, &theirs.looks_for);
    take(&mut mine.budget, &known.budget, &theirs.budget);
    take(&mut mine.budget_is, &known.budget_is, &theirs.budget_is);
    take(&mut mine.ends, &known.ends, &theirs.ends);
    take(
        &mut mine.leave_out_campaign,
        &known.leave_out_campaign,
        &theirs.leave_out_campaign,
    );
    take(&mut mine.starts, &known.starts, &theirs.starts);
}

fn take<T: Clone + PartialEq>(mine: &mut T, known: &T, theirs: &T) {
    if mine == known {
        mine.clone_from(theirs);
    }
}

#[cfg(test)]
mod tests {
    use blank_whatsapp::ValueFrom;

    use super::*;

    #[test]
    fn each_value_that_was_not_touched_here_comes_in() {
        let value = |words: &str| ValueFrom::Column(words.to_string());
        let written = |name: &str, values: [&str; 2]| Written {
            name: name.to_string(),
            values: ["1", "2"]
                .map(String::from)
                .into_iter()
                .zip(values.map(value))
                .collect(),
            ..Written::default()
        };
        let known = written("Diwali", ["First name", "Area"]);
        let mut mine = written("Diwali offer", ["First name", "Wants"]);
        let theirs = written("Diwali", ["Name", "Phone"]);
        merge(&mut mine, &known, &theirs);
        assert!(mine == written("Diwali offer", ["Name", "Wants"]));
    }
}
