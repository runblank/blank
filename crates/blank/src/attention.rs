//! What tells the person what happened and what needs them, outside the view itself.

use blank_core::{ListLook, TodayItem};

use crate::store_scheduled::ActionStep;

/// The words of a toast that says a change made by hand was saved.
pub const SAVED: &str = "Saved.";
/// The words of a toast that says a row was added by hand.
pub const ADDED: &str = "Added.";
/// The words of a toast that says a row was deleted by hand.
pub const DELETED: &str = "Deleted.";
/// The words of a toast that says a change was taken back.
pub const TAKEN_BACK: &str = "Taken back.";
/// The words of a toast that says a hand change could not be taken back.
pub const UNDO_FAILED: &str = "This could not be taken back.";
/// The label of a toast's action that takes a change back.
pub const UNDO: &str = "Undo";
/// The label of a toast's action that shows a row on Today.
pub const SHOW: &str = "Show";

/// The words of a plain toast that says how many rows a turn prepared wait on Today.
pub fn waiting_words(count: usize) -> String {
    if count == 1 {
        "1 thing waits on Today.".to_string()
    } else {
        format!("{count} things wait on Today.")
    }
}

/// The tag every notification carries, so that a newer one takes an older one's place.
pub const NOTIFICATION_TAG: &str = "blank-ai-turn";
/// The title of every notification Blank posts.
pub const NOTIFICATION_TITLE: &str = "Blank";
/// The body of the notification when a turn failed.
pub const FAILED_BODY: &str = "Your AI could not finish.";

/// The body of the notification when a turn completed and prepared `prepared` rows.
pub fn completed_body(prepared: usize) -> String {
    if prepared == 0 {
        "Your AI is done.".to_string()
    } else {
        format!("Your AI is done. {}", waiting_words(prepared))
    }
}

/// What a toast's action does when it is clicked. It has no `Debug`, so that a person's
/// labels in a look are never printed by accident.
#[derive(Clone, PartialEq, Eq)]
pub enum ToastAction {
    /// Take back the hand change with this id.
    Undo(i64),
    /// Go to Today and mark the row with this id.
    Show(i64),
    /// Put back this list's columns as they were before an arrangement.
    PutBack { list: String, look: ListLook },
    /// Take back what was done with the action that has this id and a time.
    Step { id: i64, back: ActionStep },
    /// Open the computer's page where somebody lets Blank use the microphone.
    MicrophoneSettings,
}

/// The ids of the rows on Today that ask a person to decide, in order.
pub fn asking_ids(today: &[TodayItem]) -> Vec<i64> {
    let mut ids: Vec<i64> = today
        .iter()
        .filter(|item| item.asks())
        .map(|item| item.id)
        .collect();
    ids.sort_unstable();
    ids
}

/// The rows a turn prepared: the rows that ask now and did not ask before the request was
/// sent, in order.
pub fn prepared_ids(before: &[i64], today: &[TodayItem]) -> Vec<i64> {
    asking_ids(today)
        .into_iter()
        .filter(|id| !before.contains(id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use blank_core::{ItemState, TodayItem};

    /// A Today row in a state.
    fn row(id: i64, state: ItemState) -> TodayItem {
        TodayItem {
            id,
            state,
            name: String::new(),
            about: None,
            meta: String::new(),
            plan: String::new(),
            done: None,
            amount: None,
            count: None,
            approved: None,
            refused: None,
            proof: None,
            step: None,
            for_good: false,
            at: None,
            again: false,
            tour: Vec::new(),
            email: None,
            lines: Vec::new(),
        }
    }

    /// A turn prepares the rows that ask now and did not ask before it was sent.
    #[test]
    fn prepared_rows_are_the_ones_that_started_to_ask() {
        let before_rows = [row(1, ItemState::Waiting), row(2, ItemState::Held)];
        let before = asking_ids(&before_rows);
        assert_eq!(before, vec![1]);

        let after = [
            row(1, ItemState::Approved),
            row(2, ItemState::Waiting),
            row(4, ItemState::NeedsLook),
            row(5, ItemState::Held),
            row(3, ItemState::Waiting),
        ];
        assert_eq!(prepared_ids(&before, &after), vec![2, 3, 4]);
        assert_eq!(prepared_ids(&before, &before_rows), Vec::<i64>::new());
    }
}
