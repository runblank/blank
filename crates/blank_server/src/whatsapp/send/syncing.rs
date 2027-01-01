//! Templates that Meta makes ready for offers. It takes about 10 minutes: after the review, and
//! again from the first message on when nobody used one for a week.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

/// How long Meta may take, in seconds.
const READY_IN: i64 = 15 * 60;

/// How long a template that never got ready fails right away, until it is tried anew.
const GIVEN_UP_FOR: i64 = 60 * 60;

/// When Meta first said of a template that it isn't ready, by its name and language.
#[derive(Default)]
pub(in crate::whatsapp) struct Syncing(Mutex<HashMap<[String; 2], i64>>);

impl Syncing {
    /// Meta says that this template isn't ready. Gives whether it is worth waiting for.
    pub(super) fn is_awaited(&self, template: (&String, &String), now: i64) -> bool {
        let mut since = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        since.retain(|_, since| now - *since < READY_IN + GIVEN_UP_FOR);
        let since = since.entry(key(template)).or_insert(now);
        now - *since < READY_IN
    }

    /// Meta took a message with this template.
    pub(super) fn is_ready(&self, template: (&String, &String)) {
        let mut since = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        since.remove(&key(template));
    }
}

fn key((name, language): (&String, &String)) -> [String; 2] {
    [name.clone(), language.clone()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_is_awaited_from_when_meta_first_says_so() {
        let syncing = Syncing::default();
        let [name, language, other] = ["offer", "en", "hi"].map(String::from);
        let (offer, other) = ((&name, &language), (&name, &other));
        assert!(syncing.is_awaited(offer, 1_000));
        assert!(syncing.is_awaited(offer, 1_000 + READY_IN - 1));
        assert!(!syncing.is_awaited(offer, 1_000 + READY_IN));
        assert!(syncing.is_awaited(other, 1_000 + READY_IN));
        let later = 1_000 + READY_IN + GIVEN_UP_FOR;
        assert!(syncing.is_awaited(offer, later));
        syncing.is_ready(offer);
        assert!(syncing.is_awaited(offer, later + READY_IN));
    }
}
