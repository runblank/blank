//! The rows of the three parts of the page, as far as they were read.

use std::{collections::HashSet, ops::Range};

use blank_protocol::{ScheduledPart, ScheduledPlace, ScheduledRow, ScheduledRows, ScheduledState};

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

/// How high the title over a part is.
pub const TITLE_HEIGHT: f32 = 35.0;
/// How high a row is, and one with a bar under it.
pub const ROW_HEIGHT: f32 = 51.0;
pub const BAR_ROW_HEIGHT: f32 = 60.0;

fn row_height(row: &ScheduledRow) -> f32 {
    match row.state == ScheduledState::Running && row.progress.is_some() {
        true => BAR_ROW_HEIGHT,
        false => ROW_HEIGHT,
    }
}

/// How high these rows are together.
fn height(rows: &[ScheduledRow], part: ScheduledPart) -> f32 {
    match part {
        ScheduledPart::Running => rows.iter().map(row_height).sum(),
        _ => rows.len() as f32 * ROW_HEIGHT,
    }
}

/// What is drawn of one part: a title, and of its rows only those near what is in sight.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub part: ScheduledPart,
    /// The rows to draw.
    pub rows: Range<usize>,
    /// Where the first of all its rows stands among the rows of every part.
    pub first: usize,
    /// How much room the rows before and after them take.
    pub before: f32,
    pub after: f32,
}

/// The three parts, one under the other in a list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts([PartRows; 3]);

impl Parts {
    pub fn part(&self, part: ScheduledPart) -> &PartRows {
        &self.0[index(part)]
    }

    pub fn part_mut(&mut self, part: ScheduledPart) -> &mut PartRows {
        &mut self.0[index(part)]
    }

    /// The parts that can be seen. One that isn't read to its end is the last of them, as
    /// the next one stands under all of its rows.
    fn shown(&self) -> impl Iterator<Item = (ScheduledPart, &[ScheduledRow])> {
        let whole = self.0.iter().take_while(|part| part.is_whole()).count();
        let parts = PARTS.into_iter().zip(&self.0).take(whole + 1);
        parts
            .filter(|(_, part)| !part.rows.is_empty())
            .map(|(part, rows)| (part, rows.rows.as_slice()))
    }

    /// The part to read on in when the end of the list comes near.
    pub fn unread(&self) -> Option<ScheduledPart> {
        let mut parts = PARTS.into_iter().zip(&self.0);
        parts
            .find(|(_, rows)| !rows.is_whole())
            .map(|(part, _)| part)
    }

    /// The rows that can be seen, from top to bottom.
    pub fn rows(&self) -> impl Iterator<Item = (ScheduledPart, &ScheduledRow)> {
        self.shown()
            .flat_map(|(part, rows)| rows.iter().map(move |row| (part, row)))
    }

    pub fn len(&self) -> usize {
        self.shown().map(|(_, rows)| rows.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, mut at: usize) -> Option<&ScheduledRow> {
        for (_, rows) in self.shown() {
            match rows.get(at) {
                Some(row) => return Some(row),
                None => at -= rows.len(),
            }
        }
        None
    }

    /// The row with `id`, also one of a part that can't be seen yet.
    pub fn find(&self, id: i64) -> Option<&ScheduledRow> {
        let mut rows = self.0.iter().flat_map(|part| &part.rows);
        rows.find(|row| row.id == id)
    }

    /// Where the row with `id` stands among those that can be seen.
    pub fn position(&self, id: i64) -> Option<usize> {
        self.rows().position(|(_, row)| row.id == id)
    }

    /// From where to where the row at `at` reaches in the list.
    pub fn reach(&self, mut at: usize) -> Option<Range<f32>> {
        let mut top = 0.0;
        for (part, rows) in self.shown() {
            top += TITLE_HEIGHT;
            if let Some(row) = rows.get(at) {
                let top = top + height(&rows[..at], part);
                return Some(top..top + row_height(row));
            }
            top += height(rows, part);
            at -= rows.len();
        }
        None
    }

    /// How high the whole list is.
    pub fn height(&self) -> f32 {
        let parts = self.shown();
        parts
            .map(|(part, rows)| TITLE_HEIGHT + height(rows, part))
            .sum()
    }

    /// The first row that reaches below `y`, or the last one of all.
    pub fn row_at(&self, y: f32) -> usize {
        let count = self.len();
        let (mut low, mut high) = (0, count.saturating_sub(1));
        while low < high {
            let middle = (low + high) / 2;
            match self.reach(middle) {
                Some(reach) if reach.end <= y => low = middle + 1,
                _ => high = middle,
            }
        }
        low
    }

    /// What to draw when the list shows `sight` of itself.
    pub fn drawn(&self, sight: Range<f32>) -> Vec<Drawn> {
        let near = self.row_at(sight.start)..self.row_at(sight.end) + 1;
        let mut first = 0;
        let drawn = self.shown().map(|(part, rows)| {
            let clamp = |at: usize| at.saturating_sub(first).min(rows.len());
            let near = clamp(near.start)..clamp(near.end);
            let drawn = Drawn {
                part,
                before: height(&rows[..near.start], part),
                after: height(&rows[near.end..], part),
                rows: near,
                first,
            };
            first += rows.len();
            drawn
        });
        drawn.collect()
    }
}

fn index(part: ScheduledPart) -> usize {
    match part {
        ScheduledPart::Running => 0,
        ScheduledPart::Scheduled => 1,
        ScheduledPart::Completed => 2,
    }
}

#[cfg(test)]
mod tests {
    use blank_protocol::Progress;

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

    #[test]
    fn only_the_rows_near_the_sight_are_drawn() {
        let mut parts = Parts::default();
        let mut running = row(1, ScheduledState::Running);
        running.progress = Some(Progress {
            done: 1,
            of: 2,
            what: String::new(),
        });
        let first = ScheduledRows {
            rows: vec![running],
            count: 1,
        };
        parts.part_mut(ScheduledPart::Running).add(first);
        *parts.part_mut(ScheduledPart::Completed) = read(10..1010, 5000);
        assert_eq!(parts.len(), 1001);
        assert_eq!(parts.unread(), Some(ScheduledPart::Completed));
        assert_eq!(parts.reach(0), Some(35.0..95.0));
        assert_eq!(parts.reach(1), Some(130.0..181.0));
        assert_eq!(parts.row_at(94.0), 0);
        assert_eq!(parts.row_at(96.0), 1);
        let drawn = parts.drawn(130.0 + 51.0 * 100.0..130.0 + 51.0 * 110.0 - 1.0);
        assert_eq!(drawn[0].rows, 1..1);
        assert_eq!(drawn[0].before, 60.0);
        assert_eq!(drawn[1].rows, 100..110);
        assert_eq!(drawn[1].before, 5100.0);
        assert_eq!(drawn[1].after, 890.0 * 51.0);
        // A part that isn't read to its end hides the one under it.
        *parts.part_mut(ScheduledPart::Scheduled) = read(2000..2050, 60);
        assert_eq!(parts.len(), 51);
    }
}
