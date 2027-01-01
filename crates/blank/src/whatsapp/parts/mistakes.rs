//! Which mistakes of a form are shown by now: not while somebody types, and not for what
//! they haven't reached yet.

use std::collections::BTreeSet;

use blank_whatsapp::Refusal;

/// The mistakes of a form, and which of them a person has to see.
///
/// A mistake shows once its field was left or the typing in it paused. What is still empty
/// shows only after the person wanted to go on. A mistake that is shown stays until it is put
/// right, also while they type.
#[derive(Debug, Default)]
pub struct Mistakes {
    all: Vec<Refusal>,
    shown: Vec<Refusal>,
    /// Somebody wanted to go on, so everything shows.
    tried: bool,
    reached: BTreeSet<String>,
    typing: BTreeSet<String>,
}

impl Mistakes {
    /// Takes what is wrong now, after every change.
    pub fn set(&mut self, all: Vec<Refusal>) {
        self.all = all;
        self.sort_out();
    }

    /// Somebody types in `field`. Call [`Mistakes::paused`] 700 ms after the last letter.
    pub fn typed(&mut self, field: &str) {
        self.typing.insert(field.to_string());
    }

    /// The typing has paused.
    pub fn paused(&mut self) {
        self.reached.append(&mut self.typing);
        self.sort_out();
    }

    /// Somebody left `field`, with something in it or not.
    pub fn left(&mut self, field: &str, filled: bool) {
        self.typing.remove(field);
        if filled {
            self.reached.insert(field.to_string());
        }
        self.sort_out();
    }

    /// Shows what is wrong with `field` from now on, such as after a choice in it.
    pub fn reached(&mut self, field: &str) {
        self.left(field, true);
    }

    /// Forgets that the fields whose names begin with `start` were reached, such as those of
    /// a button that was taken away.
    pub fn forget(&mut self, start: &str) {
        self.reached.retain(|field| !field.starts_with(start));
        self.sort_out();
    }

    /// Somebody wants to go on. Gives the first mistake that stops them: bring its field
    /// into sight.
    pub fn submit(&mut self) -> Option<&Refusal> {
        self.tried = true;
        self.typing.clear();
        self.sort_out();
        self.first()
    }

    /// The first mistake that stops.
    pub fn first(&self) -> Option<&Refusal> {
        self.all.iter().find(|mistake| !mistake.warns)
    }

    /// How many are left to fix, once somebody wanted to go on.
    pub fn to_fix(&self) -> usize {
        let stops = self.all.iter().filter(|mistake| !mistake.warns);
        if self.tried { stops.count() } else { 0 }
    }

    /// What is shown under `field`.
    pub fn at(&self, field: &str) -> Vec<&Refusal> {
        let here = |mistake: &&Refusal| mistake.at.as_deref() == Some(field);
        self.shown.iter().filter(here).collect()
    }

    /// Whether `field` is marked red.
    pub fn is_bad(&self, field: &str) -> bool {
        self.at(field).iter().any(|mistake| !mistake.warns)
    }

    /// Whether something is marked red in a field whose name begins with `start`, such as in
    /// one of several cards.
    pub fn is_bad_in(&self, start: &str) -> bool {
        let here = |mistake: &Refusal| {
            let at = mistake.at.as_deref().unwrap_or_default();
            !mistake.warns && at.starts_with(start)
        };
        self.shown.iter().any(here)
    }

    fn sort_out(&mut self) {
        let shows = |mistake: &&Refusal| {
            let field = mistake.at.as_deref().unwrap_or_default();
            let due = self.tried || (self.reached.contains(field) && !mistake.empty);
            due && (!self.typing.contains(field) || self.was_shown(mistake))
        };
        self.shown = self.all.iter().filter(shows).cloned().collect();
    }

    fn was_shown(&self, mistake: &Refusal) -> bool {
        let same = |shown: &Refusal| shown.at == mistake.at && shown.why == mistake.why;
        self.shown.iter().any(same)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(mistakes: &Mistakes) -> Vec<&str> {
        let fields = mistakes
            .shown
            .iter()
            .filter_map(|shown| shown.at.as_deref());
        fields.collect()
    }

    #[test]
    fn a_mistake_waits_until_the_typing_pauses() {
        let mut form = Mistakes::default();
        form.typed("name");
        form.set(vec![
            Refusal::at("name", "Wrong."),
            Refusal::empty("body", "Missing."),
        ]);
        assert!(shown(&form).is_empty());
        form.paused();
        assert_eq!(shown(&form), ["name"]);
        // It stays while they type on, and another one waits.
        form.typed("name");
        form.set(vec![
            Refusal::at("name", "Wrong."),
            Refusal::at("name", "Too long."),
        ]);
        assert_eq!(shown(&form), ["name"]);
    }

    #[test]
    fn what_is_empty_shows_once_somebody_wants_to_go_on() {
        let mut form = Mistakes::default();
        form.set(vec![
            Refusal::at("link", "Short.").warning(),
            Refusal::empty("body", "Missing."),
        ]);
        form.left("body", false);
        assert_eq!((shown(&form).len(), form.to_fix()), (0, 0));
        let first = form.submit().and_then(|first| first.at.clone());
        assert_eq!(first.as_deref(), Some("body"));
        assert_eq!((shown(&form).len(), form.to_fix()), (2, 1));
        assert!(!form.is_bad("link") && form.is_bad("body"));
    }
}
