//! Which rows of a long list are here. They are read part by part, and a part is read again
//! only when it shows.

use std::{collections::BTreeSet, ops::Range};

/// How many rows are read at once.
pub const PART: usize = 100;
/// A part is asked for when this many rows are left before it.
const AHEAD: usize = 12;

/// The rows that are here, without a gap from the first one on.
pub struct Kept<R> {
    rows: Vec<R>,
    /// How many rows there are in all, once it is known.
    total: Option<u64>,
    /// The parts that are as they are now, and those on their way.
    fresh: BTreeSet<usize>,
    asked: BTreeSet<usize>,
    /// Other rows are wanted. Those here stay in sight until the first of the others come.
    others: bool,
}

impl<R> Default for Kept<R> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            total: None,
            fresh: BTreeSet::new(),
            asked: BTreeSet::new(),
            others: false,
        }
    }
}

impl<R> Kept<R> {
    pub fn rows(&self) -> &[R] {
        &self.rows
    }

    pub fn total(&self) -> Option<u64> {
        self.total
    }

    /// Something in the list changed: what is here may be old.
    pub fn grow_old(&mut self) {
        self.fresh.clear();
        self.asked.clear();
    }

    /// Other rows are wanted, such as those with the words searched for.
    pub fn want_others(&mut self) {
        self.grow_old();
        self.others = true;
    }

    /// The first rows of the parts that have to be read while the rows `shown` are in sight.
    /// Each is named once until it came or failed.
    pub fn missing(&mut self, shown: Range<usize>) -> Vec<usize> {
        let total = self
            .total
            .map_or(0, |total| usize::try_from(total).unwrap_or(usize::MAX));
        let end = (shown.end + AHEAD).min(total).max(1);
        let parts = shown.start.min(end - 1) / PART..=(end - 1) / PART;
        parts
            .filter(|part| !self.fresh.contains(part) && self.asked.insert(*part))
            .map(|part| part * PART)
            .collect()
    }

    /// The part from the row `from` on could not be read. It is asked for again when it shows.
    pub fn failed(&mut self, from: usize) {
        self.asked.remove(&(from / PART));
    }

    /// Takes the part from the row `from` on, and how many rows there are in all.
    pub fn take(&mut self, from: usize, rows: Vec<R>, total: u64) {
        self.failed(from);
        if self.others && from == 0 {
            self.rows.clear();
            self.others = false;
        }
        if self.others || from > self.rows.len() {
            return;
        }
        self.fresh.insert(from / PART);
        let (count, old) = (rows.len(), self.rows.len());
        self.rows.splice(from..(from + count).min(old), rows);
        if count < PART {
            self.rows.truncate(from + count);
        }
        self.rows
            .truncate(usize::try_from(total).unwrap_or(usize::MAX));
        self.total = Some(total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_asked_for_once_and_read_again_in_its_place() {
        let mut list = Kept::default();
        assert_eq!(list.missing(0..0), [0]);
        assert!(list.missing(0..0).is_empty());
        list.take(0, vec!["old"; PART], 250);
        assert!(list.missing(0..20).is_empty());
        assert_eq!(list.missing(80..100), [PART]);
        list.take(PART, vec!["old"; PART], 250);
        list.grow_old();
        assert_eq!(list.missing(120..140), [PART]);
        list.take(PART, vec!["new"; PART], 251);
        assert_eq!(list.rows().len(), 2 * PART);
        assert_eq!((list.rows()[99], list.rows()[100]), ("old", "new"));
    }

    #[test]
    fn a_late_part_does_not_mix_with_other_rows() {
        let mut list = Kept::default();
        list.take(0, vec!["all"; PART], 150);
        list.want_others();
        list.take(PART, vec!["all"; 50], 150);
        assert_eq!(list.rows().len(), PART);
        list.take(0, vec!["found"; 2], 2);
        assert_eq!(list.rows(), ["found", "found"]);
        list.want_others();
        list.take(0, Vec::new(), 0);
        assert_eq!((list.rows().len(), list.total()), (0, Some(0)));
    }
}
