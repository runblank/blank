//! The rows of the three parts of the page, as far as they were read.

use std::collections::HashSet;

use blank_protocol::{ScheduledPart, ScheduledPlace, ScheduledRow, ScheduledRows};

/// The parts in the order they stand.
pub const PARTS: [ScheduledPart; 3] = [
    ScheduledPart::Running,
    ScheduledPart::Scheduled,
    ScheduledPart::Completed,
];

/// How many rows are read at once.
pub const PAGE: u32 = 50;

/// The rows of one part from its first one on, and how many there are in all.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartRows {
    pub rows: Vec<ScheduledRow>,
    pub count: u64,
}

impl PartRows {
    /// Whether every row is here.
    pub fn is_whole(&self) -> bool {
        self.rows.len() as u64 >= self.count
    }

    /// The place after which the next page begins.
    pub fn end(&self) -> Option<ScheduledPlace> {
        self.rows.last().map(|row| ScheduledPlace {
            at: row.at,
            id: row.id,
        })
    }

    /// Adds the page that follows the last row.
    pub fn add(&mut self, page: ScheduledRows) {
        let known: HashSet<i64> = self.rows.iter().map(|row| row.id).collect();
        let before = self.rows.len();
        let new = page.rows.into_iter().filter(|row| !known.contains(&row.id));
        self.rows.extend(new);
        // A page with nothing new in it is the end, whatever the count says.
        self.count = match self.rows.len() == before {
            true => before as u64,
            false => page.count,
        };
    }

    /// Takes the first page, read again, and keeps the rows that follow it. `false` when
    /// something changed further down too, so that those have to be read again as well.
    pub fn take_first(&mut self, page: ScheduledRows) -> bool {
        let known = self.rows.len();
        let unread = self.count.saturating_sub(known as u64);
        let whole = page.rows.len() as u64 >= page.count;
        let last = page.rows.last().map(|row| row.id);
        let end = self.rows.iter().position(|row| Some(row.id) == last);
        let rest = match end {
            Some(end) if !whole => self.rows.split_off(end + 1),
            _ => Vec::new(),
        };
        let first: HashSet<i64> = page.rows.iter().map(|row| row.id).collect();
        self.rows = page.rows;
        let rest = rest.into_iter().filter(|row| !first.contains(&row.id));
        self.rows.extend(rest);
        self.count = page.count;
        let fits = end.is_some() && self.count.saturating_sub(self.rows.len() as u64) == unread;
        whole || known <= PAGE as usize || fits
    }
}

#[cfg(test)]
mod tests {
    use blank_protocol::ScheduledState;

    use super::*;

    fn row(id: i64, state: ScheduledState) -> ScheduledRow {
        ScheduledRow {
            id,
            name: String::new(),
            state,
            at: id,
            late: None,
            progress: None,
        }
    }

    fn page(ids: impl IntoIterator<Item = i64>, count: u64) -> ScheduledRows {
        let rows = ids.into_iter();
        let rows = rows.map(|id| row(id, ScheduledState::Completed)).collect();
        ScheduledRows { rows, count }
    }

    fn read(ids: impl IntoIterator<Item = i64>, count: u64) -> PartRows {
        let mut part = PartRows::default();
        part.add(page(ids, count));
        part
    }

    fn ids(part: &PartRows) -> Vec<i64> {
        part.rows.iter().map(|row| row.id).collect()
    }

    #[test]
    fn a_first_page_read_again_joins_the_rows_below_it() {
        // Two pages of 300 rows, newest first, and one more came.
        let mut part = read((201..=300).rev(), 300);
        assert!(part.take_first(page((252..=301).rev(), 301)));
        assert_eq!(ids(&part), (201..=301).rev().collect::<Vec<_>>());
        // One further down came back to the top: it stands there only.
        let first = std::iter::once(210).chain((253..=301).rev());
        assert!(part.take_first(page(first, 301)));
        assert_eq!(part.rows.len(), 101);
        assert_eq!(part.rows[0].id, 210);
        // That one is gone. Nothing changed under the first page.
        assert!(part.take_first(page((252..=301).rev(), 300)));
        assert_eq!(part.rows.len(), 100);
        // One further down is gone: only reading those again tells which.
        assert!(!part.take_first(page((252..=301).rev(), 299)));
        // So many came that the first page doesn't reach the known rows.
        let mut part = read((201..=300).rev(), 300);
        assert!(!part.take_first(page((351..=400).rev(), 400)));
        assert_eq!(ids(&part), (351..=400).rev().collect::<Vec<_>>());
    }

    #[test]
    fn a_page_without_news_is_the_end() {
        let mut part = read([3, 2], 5);
        assert!(!part.is_whole());
        part.add(page([2], 5));
        assert!(part.is_whole());
    }
}
