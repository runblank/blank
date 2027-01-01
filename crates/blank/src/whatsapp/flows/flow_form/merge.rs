//! A flow that changed in two places: in the form and in the workspace.

use blank_whatsapp::Flow;

/// Takes over what somebody else changed since the flow was `known`, and leaves alone what was
/// changed here. The screens are taken as a whole.
pub fn merge(mine: &mut Flow, known: &Flow, theirs: &Flow) {
    take(&mut mine.name, &known.name, &theirs.name);
    take(
        &mut mine.answers_go_to,
        &known.answers_go_to,
        &theirs.answers_go_to,
    );
    take(&mut mine.text, &known.text, &theirs.text);
    take(&mut mine.label, &known.label, &theirs.label);
    take(&mut mine.screens, &known.screens, &theirs.screens);
}

fn take<T: Clone + PartialEq>(mine: &mut T, known: &T, theirs: &T) {
    if mine == known {
        mine.clone_from(theirs);
    }
}
