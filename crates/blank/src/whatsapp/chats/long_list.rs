//! Which part of a long chat is here, and how it keeps its place when more comes in: older
//! messages above while somebody scrolls up, new ones below.

use std::ops::Range;

/// What changed in the rows, for the list on screen: these rows were replaced by that many.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub rows: Range<usize>,
    pub count: usize,
}

/// The messages of one chat that are here, oldest first. Each has an id that stays the same
/// when the message changes.
#[derive(Clone, Debug)]
pub struct Loaded<M> {
    rows: Vec<M>,
    /// How many older ones the chat has before the first one here.
    before: u64,
    /// The chat has newer ones after the last one here.
    newer: bool,
}

impl<M> Default for Loaded<M> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            before: 0,
            newer: false,
        }
    }
}

impl<M> Loaded<M> {
    pub fn rows(&self) -> &[M] {
        &self.rows
    }

    /// Whether the chat has older messages than the first one here.
    pub fn has_older(&self) -> bool {
        self.before > 0
    }

    /// Whether the chat has newer messages than the last one here.
    pub fn has_newer(&self) -> bool {
        self.newer
    }

    pub fn set_newer(&mut self, newer: bool) {
        self.newer = newer;
    }
}

impl<M: PartialEq> Loaded<M> {
    /// Puts older messages above the first one. `before` is how many are older still. What is
    /// here already is left out, in case the same part was asked for twice.
    pub fn add_older<K: PartialEq>(
        &mut self,
        mut older: Vec<M>,
        before: u64,
        id: impl Fn(&M) -> K,
    ) -> Change {
        let touching = older.len();
        older.retain(|new| {
            !self
                .rows
                .iter()
                .take(touching)
                .any(|row| id(row) == id(new))
        });
        self.before = before;
        let count = older.len();
        self.rows.splice(0..0, older);
        Change { rows: 0..0, count }
    }

    /// Puts newer messages below the last one. What is here already is left out.
    pub fn add_newer<K: PartialEq>(
        &mut self,
        mut newer: Vec<M>,
        more: bool,
        id: impl Fn(&M) -> K,
    ) -> Change {
        let touching = self.rows.len().saturating_sub(newer.len());
        newer.retain(|new| !self.rows[touching..].iter().any(|row| id(row) == id(new)));
        let (end, count) = (self.rows.len(), newer.len());
        self.rows.extend(newer);
        self.newer = more;
        Change {
            rows: end..end,
            count,
        }
    }

    /// Takes the last part of what is here as it is now. Messages that are here stay where they
    /// are and change in place; new ones follow at the end. When the part no longer touches
    /// what is here, because too much came in between, it takes the place of everything.
    pub fn read_again<K: PartialEq>(
        &mut self,
        newest: Vec<M>,
        before: u64,
        id: impl Fn(&M) -> K,
    ) -> Vec<Change> {
        let start = newest
            .first()
            .and_then(|first| self.rows.iter().position(|row| id(row) == id(first)));
        let Some(start) = start else {
            let change = Change {
                rows: 0..self.rows.len(),
                count: newest.len(),
            };
            self.rows = newest;
            self.before = before;
            return vec![change];
        };
        let old = self.rows.split_off(start);
        let same = old
            .iter()
            .zip(&newest)
            .take_while(|(old, new)| id(old) == id(new))
            .count();
        let end = old[same..]
            .iter()
            .rev()
            .zip(newest[same..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        let mut changes: Vec<Change> = old
            .iter()
            .zip(&newest)
            .take(same)
            .enumerate()
            .filter(|(_, (old, new))| old != new)
            .map(|(index, _)| Change {
                rows: start + index..start + index + 1,
                count: 1,
            })
            .collect();
        if same + end < old.len() || same + end < newest.len() {
            changes.push(Change {
                rows: start + same..start + old.len() - end,
                count: newest.len() - same - end,
            });
        }
        self.rows.extend(newest);
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (u32, &'static str);

    fn loaded(rows: &[Row], before: u64) -> Loaded<Row> {
        Loaded {
            rows: rows.to_vec(),
            before,
            newer: false,
        }
    }

    #[test]
    fn older_ones_go_above_and_only_once() {
        let mut chat = loaded(&[(3, "c"), (4, "d")], 2);
        let change = chat.add_older(vec![(1, "a"), (2, "b"), (3, "c")], 0, |row| row.0);
        assert_eq!(
            change,
            Change {
                rows: 0..0,
                count: 2
            }
        );
        assert_eq!(chat.rows(), [(1, "a"), (2, "b"), (3, "c"), (4, "d")]);
        assert!(!chat.has_older());
    }

    #[test]
    fn newer_ones_go_below_and_only_once() {
        let mut chat = loaded(&[(1, "a"), (2, "b")], 0);
        let change = chat.add_newer(vec![(2, "b"), (3, "c")], true, |row| row.0);
        assert_eq!(
            change,
            Change {
                rows: 2..2,
                count: 1
            }
        );
        assert_eq!(chat.rows(), [(1, "a"), (2, "b"), (3, "c")]);
        assert!(chat.has_newer());
    }

    #[test]
    fn a_tick_changes_one_row_and_a_new_one_comes_last() {
        let mut chat = loaded(&[(1, "a"), (2, "b"), (3, "c")], 7);
        let changes = chat.read_again(vec![(2, "b"), (3, "read"), (4, "d")], 8, |row| row.0);
        assert_eq!(
            changes,
            [
                Change {
                    rows: 2..3,
                    count: 1
                },
                Change {
                    rows: 3..3,
                    count: 1
                },
            ]
        );
        assert_eq!(chat.rows(), [(1, "a"), (2, "b"), (3, "read"), (4, "d")]);
        assert!(chat.has_older());
        assert!(
            chat.read_again(vec![(3, "read"), (4, "d")], 9, |row| row.0)
                .is_empty()
        );
    }

    #[test]
    fn a_message_that_arrives_late_stands_in_its_place() {
        let mut chat = loaded(&[(1, "a"), (3, "c")], 0);
        let changes = chat.read_again(vec![(1, "a"), (2, "b"), (3, "c")], 0, |row| row.0);
        assert_eq!(
            changes,
            [Change {
                rows: 1..1,
                count: 1
            }]
        );
        assert_eq!(chat.rows(), [(1, "a"), (2, "b"), (3, "c")]);
    }

    #[test]
    fn after_a_long_gap_the_newest_part_replaces_everything() {
        let mut chat = loaded(&[(1, "a"), (2, "b")], 0);
        let changes = chat.read_again(vec![(90, "x"), (91, "y")], 89, |row| row.0);
        assert_eq!(
            changes,
            [Change {
                rows: 0..2,
                count: 2
            }]
        );
        assert_eq!(chat.rows(), [(90, "x"), (91, "y")]);
        assert!(chat.has_older());
    }
}
