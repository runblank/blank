//! A template that changed in two places: in the form and in the workspace.

use blank_whatsapp::Template;

/// Takes over what somebody else changed since the template was `known`, and leaves alone what
/// was changed here.
pub fn merge(mine: &mut Template, known: &Template, theirs: &Template) {
    take(&mut mine.name, &known.name, &theirs.name);
    take(&mut mine.language, &known.language, &theirs.language);
    take(&mut mine.category, &known.category, &theirs.category);
    take(&mut mine.kind, &known.kind, &theirs.kind);
    take(&mut mine.header, &known.header, &theirs.header);
    take(&mut mine.body, &known.body, &theirs.body);
    take(&mut mine.footer, &known.footer, &theirs.footer);
    take(&mut mine.buttons, &known.buttons, &theirs.buttons);
    take(&mut mine.code, &known.code, &theirs.code);
    take(&mut mine.changes, &known.changes, &theirs.changes);
    take(&mut mine.variables, &known.variables, &theirs.variables);
    take(&mut mine.samples, &known.samples, &theirs.samples);
    take(
        &mut mine.header_samples,
        &known.header_samples,
        &theirs.header_samples,
    );
    take(
        &mut mine.deliver_within,
        &known.deliver_within,
        &theirs.deliver_within,
    );
    take(
        &mut mine.highest_price,
        &known.highest_price,
        &theirs.highest_price,
    );
    take(&mut mine.ready, &known.ready, &theirs.ready);
    take(
        &mut mine.ready_types,
        &known.ready_types,
        &theirs.ready_types,
    );
}

fn take<T: Clone + PartialEq>(mine: &mut T, known: &T, theirs: &T) {
    if mine == known {
        mine.clone_from(theirs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_typed_here_stays_when_the_rest_comes_in() {
        let known = Template {
            name: "unpaid".into(),
            ..Template::default()
        };
        let theirs = Template {
            body: "Hi {{1}}, it is due.".into(),
            footer: "Thank you".into(),
            ..known.clone()
        };
        let mut mine = Template {
            footer: "Thanks".into(),
            ..known.clone()
        };
        merge(&mut mine, &known, &theirs);
        assert_eq!(
            (mine.name.as_str(), mine.footer.as_str()),
            ("unpaid", "Thanks")
        );
        assert_eq!(mine.body, theirs.body);
    }
}
