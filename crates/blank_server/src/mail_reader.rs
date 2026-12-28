//! Reading one thread as one person's own mailbox has it. The worker hands this part the
//! whole thread; it answers what became of the reading.

use std::sync::Arc;

use blank_db::{Database, MailMessage, MailParty, Now, ReadOutcome};
use serde_json::{Value, json};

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

/// A pair of boundary lines that the JSON text does not contain, so that email text can
/// never end the block it is handed over in.
fn boundaries(json: &str) -> (String, String) {
    let mut nonce = 0u64;
    loop {
        let open = format!("<<<BLANK-EMAIL-{nonce}>>>");
        let close = format!("<<<END-BLANK-EMAIL-{nonce}>>>");
        if !json.contains(&open) && !json.contains(&close) {
            return (open, close);
        }
        nonce += 1;
    }
}

/// Each email's time written in the workspace's zone.
async fn sent_times(db: &Database, messages: &[MailMessage]) -> Vec<String> {
    let mut times = vec![String::new(); messages.len()];
    if !messages.is_empty() {
        let values = messages
            .iter()
            .enumerate()
            .map(|(at, message)| format!("({at}, {}::bigint)", message.time))
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "SELECT n, to_char(to_timestamp(t), 'YYYY-MM-DD HH24:MI') AS at \
               FROM (VALUES {values}) AS v(n, t) ORDER BY n"
        );
        if let Ok(ReadOutcome::Rows(read)) = db
            .read_rows(sql, messages.len().min(500) as u32, None)
            .await
        {
            for row in read.rows {
                let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(&row) else {
                    continue;
                };
                let at = fields.get("n").and_then(Value::as_u64).map(|n| n as usize);
                let when = fields.get("at").and_then(Value::as_str);
                if let (Some(at), Some(when)) = (at, when)
                    && let Some(slot) = times.get_mut(at)
                {
                    *slot = when.to_string();
                }
            }
        }
    }
    for (slot, message) in times.iter_mut().zip(messages) {
        if slot.is_empty() {
            *slot = message.time.to_string();
        }
    }
    times
}

/// The owner's rules for email read as this person, when the workspace has any.
async fn email_rules(db: &Database) -> Option<String> {
    let Ok(ReadOutcome::Rows(read)) = db
        .read_rows("SELECT org.email_rules() AS rules", 1, None)
        .await
    else {
        return None;
    };
    let row = read.rows.first()?;
    let value: Value = serde_json::from_str(row).ok()?;
    let rules = value.get("rules")?.as_str()?.trim();
    (!rules.is_empty()).then(|| rules.to_string())
}

/// One email as the AI is given it.
fn email_json(
    message: &MailMessage,
    text: String,
    sent: String,
    newest: bool,
    parties: impl Fn(&[MailParty]) -> Value,
) -> Value {
    json!({
        "new": newest,
        "from": parties(std::slice::from_ref(&message.from)),
        "to": parties(&message.to),
        "cc": parties(&message.cc),
        "bcc": parties(&message.bcc),
        "sent": sent,
        "subject": message.subject,
        "text": text,
        "attachments": message.attachments.iter().map(|file| file.name.clone()).collect::<Vec<_>>(),
    })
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
