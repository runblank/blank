//! The columns of one of the owner's lists, and what they are for in a campaign.

use blank_core::{ColumnKind, Filter, ListColumn, ListPage, ListQuery};
use blank_protocol::whatsapp::AudienceList;
use gpui::{App, Entity, SharedString, Task};

use crate::{
    store::Store,
    whatsapp::parts::{When, day_written, month::days_after},
};

/// How many rows are read to see what the columns hold.
const ROWS_TO_SEE: u32 = 50;
/// A column with more different values than this in those rows is no use as a filter.
const MOST_VALUES: usize = 20;

/// One column of a list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub name: String,
    /// What stands above it.
    pub title: SharedString,
    pub kind: ColumnKind,
    /// Something stands in it.
    pub filled: bool,
    /// The same few values stand in it again and again.
    pub repeats: bool,
    /// It holds days that are still to come.
    pub ahead: bool,
}

/// The columns of a list with phone numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Columns {
    pub all: Vec<Column>,
    /// The place of the column with the phone numbers.
    phone: Option<usize>,
    /// The place of the column that says who it is.
    name: usize,
    /// The place of a column that only repeats how the name begins, such as a first name.
    first: Option<usize>,
    /// The place of the column with the person the phone number belongs to, when that is
    /// somebody else: of `Parent` beside `Parent's phone`.
    owner: Option<usize>,
}

impl Columns {
    /// Reads them. Nothing when the list can't be read.
    pub fn read(store: &Entity<Store>, list: &AudienceList, cx: &App) -> Task<Option<Self>> {
        let (store, id, phone) = (store.clone(), list.list.clone(), list.phone.clone());
        cx.spawn(async move |cx| {
            let rows = |query: ListQuery, count: u32, cx: &App| {
                store.read(cx).list_find(&id, None, count, 0, query, cx)
            };
            let page = cx.update(|cx| rows(ListQuery::default(), ROWS_TO_SEE, cx))?;
            let mut columns = Self::of(&page.await.ok()?, &phone);
            for column in &mut columns.all {
                if column.kind != ColumnKind::Date {
                    continue;
                }
                let ahead = Filter {
                    column: column.name.clone(),
                    keep: Vec::new(),
                    from: Some(day_written(days_after(When::now().day(), 1))),
                    to: None,
                };
                let query = ListQuery {
                    filters: vec![ahead],
                    ..ListQuery::default()
                };
                let found = cx.update(|cx| rows(query, 1, cx))?.await;
                column.ahead = found.is_ok_and(|found| !found.rows.is_empty());
            }
            Some(columns)
        })
    }

    /// What `page` shows, whose phone numbers stand in the column `phone`.
    fn of(page: &ListPage, phone: &str) -> Self {
        let phone = page.columns.iter().position(|column| column.name == phone);
        let name = usize::from(phone == Some(0));
        let mut others = (0..page.columns.len()).filter(|at| *at != name && Some(*at) != phone);
        let all = page.columns.iter().enumerate();
        Self {
            all: all
                .map(|(at, column)| Column {
                    name: column.name.clone(),
                    title: title(column),
                    kind: column.kind,
                    filled: cells(&page.rows, at).next().is_some(),
                    repeats: repeats(&page.rows, at),
                    ahead: false,
                })
                .collect(),
            owner: owner(&page.columns, phone).filter(|at| *at != name),
            first: others.find(|at| repeats_name(&page.rows, name, *at)),
            phone,
            name,
        }
    }

    /// The column with the names of the people.
    pub fn name(&self) -> Option<&Column> {
        self.all.get(self.name)
    }

    /// What the columns are called that hold a name of the person.
    pub fn names(&self) -> Vec<String> {
        let names = [Some(self.name), self.first, self.owner].into_iter();
        let names = names.flatten().filter_map(|at| self.all.get(at));
        names.map(|column| column.name.clone()).collect()
    }

    pub fn phone(&self) -> Option<&Column> {
        self.all.get(self.phone?)
    }

    /// The columns beside the name and the phone number.
    pub fn others(&self) -> impl Iterator<Item = &Column> {
        let known = [Some(self.name), self.phone, self.first];
        let all = self.all.iter().enumerate();
        all.filter(move |(at, _)| !known.contains(&Some(*at)))
            .map(|(_, column)| column)
    }

    /// The columns a variable can come from: all but the phone number, the first name first.
    pub fn for_values(&self) -> impl Iterator<Item = &Column> {
        let first = self.first.into_iter();
        let rest = (0..self.all.len()).filter(|at| ![self.first, self.phone].contains(&Some(*at)));
        first.chain(rest).filter_map(|at| self.all.get(at))
    }

    /// The column that greets whoever reads the message: their first name, or else their name.
    pub fn greets(&self) -> Option<&Column> {
        self.all.get(self.owner.or(self.first).unwrap_or(self.name))
    }
}

/// The place of the column whose name begins the one at `phone`, as in `Parent's phone`.
fn owner(columns: &[ListColumn], phone: Option<usize>) -> Option<usize> {
    let phone = columns.get(phone?)?.name.to_lowercase();
    let begins = |column: &ListColumn| {
        let rest = phone.strip_prefix(&column.name.to_lowercase());
        rest.is_some_and(|rest| rest.starts_with([' ', '\'', '’']))
    };
    columns.iter().position(begins)
}

fn title(column: &ListColumn) -> SharedString {
    match column.label.is_empty() {
        true => column.name.clone().into(),
        false => column.label.clone().into(),
    }
}

/// What stands in the column at `at`, without the empty cells.
fn cells(rows: &[Vec<Option<String>>], at: usize) -> impl Iterator<Item = &str> {
    let cells = rows.iter().filter_map(move |row| row.get(at)?.as_deref());
    cells.filter(|cell| !cell.trim().is_empty())
}

/// Whether the same few values stand in the column at `at` again and again.
fn repeats(rows: &[Vec<Option<String>>], at: usize) -> bool {
    let mut values: Vec<&str> = cells(rows, at).collect();
    let filled = values.len();
    values.sort_unstable();
    values.dedup();
    values.len() < filled && values.len() <= MOST_VALUES
}

/// Whether the column at `at` holds the first word of the one at `name` in every row.
fn repeats_name(rows: &[Vec<Option<String>>], name: usize, at: usize) -> bool {
    let cell = |row: &[Option<String>], at: usize| row.get(at).cloned().flatten();
    let pairs = rows
        .iter()
        .filter_map(|row| cell(row, name).zip(cell(row, at)));
    let same = pairs.map(|(name, first)| name.split_whitespace().next() == Some(first.trim()));
    let same: Vec<bool> = same.collect();
    !same.is_empty() && !same.contains(&false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_name_is_known_by_what_it_repeats() {
        let column = |name: &str| ListColumn {
            name: name.to_string(),
            ..ListColumn::default()
        };
        let row = |cells: [&str; 5]| cells.map(|cell| Some(cell.to_string())).to_vec();
        let page = ListPage {
            columns: ["Student", "Called", "Phone", "Parent", "Class"]
                .map(column)
                .to_vec(),
            rows: vec![
                row(["Owen Park", "Owen", "+1", "Kate Park", "4"]),
                row(["Mia Ross", "Mia", "+2", "Mia Ross", "4"]),
            ],
            ..ListPage::default()
        };
        let columns = Columns::of(&page, "Phone");
        let names = |columns: Vec<&Column>| -> Vec<String> {
            let names = columns.iter().map(|column| column.name.clone());
            names.collect()
        };
        assert_eq!(columns.greets().map(|it| it.name.as_str()), Some("Called"));
        let from = names(columns.for_values().collect());
        assert_eq!(from, ["Called", "Student", "Parent", "Class"]);
        assert_eq!(names(columns.others().collect()), ["Parent", "Class"]);
        let repeats = columns.all.iter().map(|column| column.repeats);
        assert!(repeats.eq([false, false, false, false, true]));

        let mut of_parents = page;
        of_parents.columns[2] = column("Parent's phone");
        let columns = Columns::of(&of_parents, "Parent's phone");
        assert_eq!(columns.greets().map(|it| it.name.as_str()), Some("Parent"));
    }
}
