//! The messages of a chat as the AI is given them that reads what customers write, and which
//! of them are new to it.

use blank_db::{Database, ReadOutcome};
use serde::{Deserialize, Serialize};

/// How many of a chat's newest messages the AI is given. It can read the others itself.
const MOST_MESSAGES: u32 = 30;

/// One message of a chat, as the AI is given it.
#[derive(Deserialize, Serialize)]
pub(super) struct Line {
    id: String,
    at: String,
    from_customer: bool,
    /// Whether the AI is to do something about it.
    #[serde(default)]
    pub(super) new: bool,
    /// Who wrote it, in a group or of the team.
    #[serde(skip_serializing_if = "Option::is_none")]
    sent_by: Option<String>,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    has_file: bool,
    /// The message it answers.
    #[serde(skip_serializing_if = "Option::is_none")]
    answers: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<String>,
    #[serde(skip_serializing)]
    pub(super) place: i64,
    #[serde(skip_serializing)]
    by_agent: bool,
    /// Whether it came while the number was connected, and not with the old chats.
    #[serde(skip_serializing)]
    fresh: bool,
}

impl Line {
    /// Whether the customer wrote it. Lines about them or their group stand on their side too.
    fn is_written(&self) -> bool {
        self.from_customer && !matches!(self.kind.as_str(), "system" | "group_news")
    }
}

/// The newest messages of a chat, the newest first.
pub(super) async fn lines(db: &Database, chat: &str) -> anyhow::Result<Vec<Line>> {
    let sql = format!(
        "SELECT m.id, to_char(m.at, 'YYYY-MM-DD HH24:MI') AS at, m.from_customer, m.sent_by, \
                m.kind, left(coalesce(nullif(m.text, ''), m.transcript), 4096) AS text, \
                m.file IS NOT NULL AS has_file, m.answers, m.state, m.place, m.by_agent, \
                m.at > n.connected_at AS fresh \
           FROM whatsapp.messages m JOIN whatsapp.numbers n ON n.name = m.number \
          WHERE m.chat = '{}' AND m.deleted_at IS NULL \
          ORDER BY m.at DESC, m.place DESC",
        chat.replace('\'', "''")
    );
    match db.read_rows(sql, MOST_MESSAGES, None).await? {
        ReadOutcome::Rows(read) => {
            let lines = read.rows.iter().map(|row| serde_json::from_str(row));
            Ok(lines.collect::<Result<_, _>>()?)
        }
        ReadOutcome::Refused(why) => anyhow::bail!("the messages can't be read: {why}"),
    }
}

/// Marks what the customer wrote and nobody has answered, in lines with the newest first. When
/// an earlier reading was given messages up to the place `before`, what came after them is new
/// although that reading's own answer went out later.
pub(super) fn mark_new(lines: &mut [Line], before: Option<i64>) {
    let (mut answered, mut by_person) = (false, false);
    for line in lines {
        if line.is_written() {
            line.new = line.fresh
                && match before {
                    Some(before) => !by_person && line.place > before,
                    None => !answered,
                };
        } else if !line.from_customer {
            answered = true;
            by_person |= !line.by_agent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Messages in the order they came: `c` from the customer, `o` from before the number was
    /// connected, `s` a line about them, `a` by the AI and `p` by a person. Gives the places of
    /// the new ones.
    fn new(came: &str, before: Option<i64>) -> Vec<i64> {
        let line = |(place, who): (usize, char)| Line {
            id: String::new(),
            at: String::new(),
            from_customer: matches!(who, 'c' | 'o' | 's'),
            new: false,
            sent_by: None,
            kind: if who == 's' { "system" } else { "text" }.to_string(),
            text: None,
            has_file: false,
            answers: None,
            state: None,
            place: place as i64,
            by_agent: who == 'a',
            fresh: who != 'o',
        };
        let mut lines: Vec<Line> = came.chars().enumerate().map(line).collect();
        lines.reverse();
        mark_new(&mut lines, before);
        lines.reverse();
        let new = lines.iter().filter(|line| line.new);
        new.map(|line| line.place).collect()
    }

    #[test]
    fn what_came_while_the_ai_answered_is_still_new() {
        assert_eq!(new("cpcc", None), [2, 3]);
        assert!(new("oocp", None).is_empty());
        assert_eq!(new("ooc", None), [2]);
        assert_eq!(new("pscs", None), [2]);
        assert!(new("cps", None).is_empty());
        // It was given 0, and 1 came before its answer went out.
        assert_eq!(new("cca", Some(0)), [1]);
        assert!(new("cca", Some(1)).is_empty());
        // A person has answered meanwhile.
        assert!(new("ccap", Some(0)).is_empty());
        assert_eq!(new("capc", Some(0)), [3]);
    }
}
