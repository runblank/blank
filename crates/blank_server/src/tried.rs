//! Changes that passed their trial, kept in the server's memory for half an hour, so that
//! proposing one does not need its scripts sent again.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// How many tried changes the server keeps at once. The oldest goes when one more arrives.
const MOST_KEPT: usize = 20;

/// How long a tried change is kept from its trial.
const KEPT_FOR: Duration = Duration::from_secs(30 * 60);

/// What a change that passed its trial was: its two scripts and the row changes that went
/// with it, if any. It is never written to a log.
pub(crate) struct Tried {
    /// The script that makes the change.
    pub(crate) up: String,
    /// The script that undoes it.
    pub(crate) down: String,
    /// The row changes that go with it, as JSON text, when it had any.
    pub(crate) rows: Option<String>,
    /// The waiting setup row's example rows, when this number stands for the setup.
    pub(crate) examples: Option<String>,
    /// The waiting setup row's own row changes, kept aside to carry over to a replacing
    /// proposal before any new rows.
    pub(crate) setup_rows: Option<String>,
}

impl Tried {
    /// The rows to apply when a screen or the workspace is read with this tried change in
    /// place: its row changes, or the kept setup's own row changes and example rows.
    pub(crate) fn rows_for_preview(&self) -> Option<String> {
        if let Some(rows) = &self.rows {
            return Some(rows.clone());
        }
        let mut all: Vec<serde_json::Value> = Vec::new();
        for part in [&self.setup_rows, &self.examples].into_iter().flatten() {
            let parsed: Vec<serde_json::Value> = serde_json::from_str(part).ok()?;
            all.extend(parsed);
        }
        if all.is_empty() {
            None
        } else {
            Some(serde_json::Value::Array(all).to_string())
        }
    }
}

/// One tried change, with the number it was given and when it was tried.
struct Kept {
    /// The number the trial answered with.
    number: i64,
    /// What was tried.
    tried: Arc<Tried>,
    /// When it was tried.
    at: Instant,
}

/// What the store holds now.
struct KeptNow {
    /// The number the next tried change gets. It counts up from 1 and is never given twice.
    next: i64,
    /// The tried changes that are still kept, oldest first.
    kept: Vec<Kept>,
}

/// The server's store of changes that passed their trial. There is one for the server, so
/// a change tried in one request may be proposed in the next.
pub(crate) struct TriedChanges {
    /// What is kept now.
    inner: Mutex<KeptNow>,
    /// Tells the time now. A test sets it, so that age can be checked without waiting.
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl TriedChanges {
    /// An empty store with a clock that reads the real time.
    pub(crate) fn new() -> TriedChanges {
        TriedChanges::with_clock(Box::new(Instant::now))
    }

    /// An empty store with `clock` telling the time now.
    fn with_clock(clock: Box<dyn Fn() -> Instant + Send + Sync>) -> TriedChanges {
        TriedChanges {
            inner: Mutex::new(KeptNow {
                next: 1,
                kept: Vec::new(),
            }),
            clock,
        }
    }

    /// Keeps what passed its trial, gives it the next number, and says that number. The
    /// oldest goes when one more arrives than the store holds.
    pub(crate) fn keep(&self, tried: Tried) -> i64 {
        let now = (self.clock)();
        let mut inner = self.inner.lock().unwrap();
        inner.forget_old(now);
        let number = inner.next;
        inner.next += 1;
        inner.kept.push(Kept {
            number,
            tried: Arc::new(tried),
            at: now,
        });
        while inner.kept.len() > MOST_KEPT {
            inner.kept.remove(0);
        }
        number
    }

    /// What was tried under `number`, when Blank still has it.
    pub(crate) fn get(&self, number: i64) -> Option<Arc<Tried>> {
        let now = (self.clock)();
        let mut inner = self.inner.lock().unwrap();
        inner.forget_old(now);
        inner
            .kept
            .iter()
            .find(|kept| kept.number == number)
            .map(|kept| Arc::clone(&kept.tried))
    }

    /// Lets go of what was tried under `number`, once it is put on Today.
    pub(crate) fn forget(&self, number: i64) {
        let mut inner = self.inner.lock().unwrap();
        inner.kept.retain(|kept| kept.number != number);
    }
}

impl KeptNow {
    /// Drops every tried change whose time is up.
    fn forget_old(&mut self, now: Instant) {
        self.kept
            .retain(|kept| now.saturating_duration_since(kept.at) < KEPT_FOR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A store whose clock `now` sets.
    fn store_at(now: Arc<Mutex<Instant>>) -> TriedChanges {
        TriedChanges::with_clock(Box::new(move || *now.lock().unwrap()))
    }

    /// What was tried, with `up` saying which one.
    fn tried(up: &str) -> Tried {
        Tried {
            up: up.to_string(),
            down: "down".to_string(),
            rows: None,
            examples: None,
            setup_rows: None,
        }
    }

    #[test]
    fn the_twenty_first_tried_change_pushes_out_the_first_and_an_old_one_is_gone() {
        let now = Arc::new(Mutex::new(Instant::now()));
        let store = store_at(Arc::clone(&now));
        let first = store.keep(tried("up 1"));
        assert_eq!(first, 1);
        for number in 2..=20 {
            assert_eq!(store.keep(tried(&format!("up {number}"))), number);
        }
        // The 21st pushes out the first.
        let last = store.keep(tried("up 21"));
        assert_eq!(last, 21);
        assert!(store.get(1).is_none());
        assert_eq!(
            store.get(2).map(|tried| tried.up.clone()),
            Some("up 2".to_string())
        );
        assert!(store.get(21).is_some());

        // A tried change is gone half an hour after its trial.
        *now.lock().unwrap() += KEPT_FOR;
        assert!(store.get(21).is_none());
    }
}
