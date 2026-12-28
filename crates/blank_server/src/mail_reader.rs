//! Reading one thread as one person's own mailbox has it. The worker hands this part the
//! whole thread; it answers what became of the reading.

use std::sync::Arc;

use blank_db::Now;

use crate::shared::Shared;

/// How much of the newest email is kept, in characters.
const NEWEST_MOST: usize = 40_000;

/// How much of the whole thread's text is kept, in characters.
const THREAD_MOST: usize = 80_000;

/// The weekdays in words, Monday first.
const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// The months in words, January first.
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// One reading handed to the reader: the reading's id, the person whose mailbox is read,
/// their thread's id, the fingerprints of the thread's emails, and an address to add when
/// the button asked for one.
pub(crate) struct ReadingWork {
    pub id: i64,
    pub person: String,
    pub thread_id: i64,
    pub fingerprints: Vec<String>,
    pub add: Option<String>,
}

/// How a reading ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadingEnd {
    /// A row was suggested, with this id.
    Suggested(i64),
    /// The thread was read and no change was needed.
    Nothing,
    /// No AI is ready now; try again later.
    Later,
    /// The reading could not be made.
    Failed,
}

/// The day, the time and the time zone of the workspace database, as requests get it.
fn when_line(now: &Now) -> String {
    let weekday = WEEKDAYS[(now.weekday - 1) as usize];
    let month = MONTHS[(now.month - 1) as usize];
    format!(
        "It is {weekday}, {} {month} {}, {:02}:{:02} in {}.",
        now.day, now.year, now.hour, now.minute, now.zone
    )
}

/// The first `most` characters of a text.
fn first_chars(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// Keeps the newest email whole up to 40,000 characters and the older ones whole from the
/// oldest on until the thread has 80,000 characters in all, saying where anything was left
/// out. `texts` is oldest first.
fn fit_thread_texts(texts: &[String]) -> Vec<String> {
    let mut kept = texts.to_vec();
    let Some(last) = kept.len().checked_sub(1) else {
        return kept;
    };
    let newest_chars = kept[last].chars().count();
    if newest_chars > NEWEST_MOST {
        let mut cut = first_chars(&kept[last], NEWEST_MOST);
        cut.push_str(&format!(
            "\n[{} characters were left out here: the email is too long.]",
            newest_chars - NEWEST_MOST
        ));
        kept[last] = cut;
    }
    let mut remaining = THREAD_MOST.saturating_sub(kept[last].chars().count());
    for index in (0..last).rev() {
        let count = kept[index].chars().count();
        if count <= remaining {
            remaining -= count;
        } else if remaining > 0 {
            let mut cut = first_chars(&kept[index], remaining);
            cut.push_str(&format!(
                "\n[{} characters were left out here: the thread is too long.]",
                count - remaining
            ));
            kept[index] = cut;
            remaining = 0;
        } else {
            kept[index] = format!(
                "[{} characters were left out here: the thread is too long.]",
                count
            );
        }
    }
    kept
}

/// Reads one thread for the AI.
pub(crate) async fn read(shared: &Arc<Shared>, work: ReadingWork) -> ReadingEnd {
    let _ = (shared, work);
    ReadingEnd::Later
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_thread_is_clipped_from_the_oldest_and_says_where() {
        let mut texts = vec![
            "a".repeat(30_000),
            "b".repeat(30_000),
            "c".repeat(30_000),
            "d".repeat(10_000),
        ];
        let cut = fit_thread_texts(&texts);
        assert!(cut[0].starts_with(&"a".repeat(10_000)));
        assert!(!cut[0].starts_with(&"a".repeat(10_001)));
        assert!(cut[0].contains("left out"));
        assert_eq!(cut[1], texts[1]);
        assert_eq!(cut[2], texts[2]);
        assert_eq!(cut[3], texts[3]);

        texts[3] = "z".repeat(50_000);
        let cut = fit_thread_texts(&texts);
        assert!(cut[3].starts_with(&"z".repeat(NEWEST_MOST)));
        assert!(!cut[3].starts_with(&"z".repeat(NEWEST_MOST + 1)));
        assert!(cut[3].contains("left out"));
        assert_eq!(cut[2], texts[2]);
        assert!(cut[1].contains("left out"));
        assert!(cut[0].contains("left out"));
    }
}
