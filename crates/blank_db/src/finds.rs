//! Finding a list's rows by sort, search and filters, and a column's values.

use anyhow::Context;
use blank_core::{Filter, Json, JsonMap, ListPage, SortBy, ValueCount};
use sqlx::postgres::PgDatabaseError;

use crate::Database;

type FoundRow = (
    Option<Vec<Option<String>>>,
    Option<Vec<Option<String>>>,
    Option<String>,
    i64,
);

/// Why a find or values call was refused; one plain sentence for the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindError {
    sentence: &'static str,
}

impl FindError {
    /// The sentence the person reads.
    pub fn sentence(&self) -> &'static str {
        self.sentence
    }
}

impl std::fmt::Display for FindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.sentence)
    }
}

impl std::error::Error for FindError {}

/// A list's values with their counts, and whether there were more than were asked for.
pub struct ColumnValues {
    pub values: Vec<ValueCount>,
    pub more: bool,
}

/// Which rows of a list to find. It has no `Debug`, so that a search text or a filter's
/// values are never printed by accident.
pub struct ListFind {
    /// The list's id.
    pub list: String,
    /// The process whose rows to read, when only one.
    pub scope: Option<String>,
    /// How many rows to read at most.
    pub limit: u32,
    /// How many rows to skip first.
    pub offset: u32,
    /// How to order the rows.
    pub sort: Option<SortBy>,
    /// Words every matching row must show.
    pub search: Option<String>,
    /// The conditions every matching row must hold.
    pub filters: Vec<Filter>,
}

impl Database {
    /// Reads `limit` rows of a list, skipping the first `offset`, with a sort, a search and
    /// filters. `matching` says how many rows match in all. With a `scope`, only the rows of
    /// that process.
    pub fn find_list_page(
        &self,
        asked: ListFind,
    ) -> impl Future<Output = anyhow::Result<ListPage>> + Send + 'static {
        let id = asked.list;
        let scope = asked.scope;
        let limit = i32::try_from(asked.limit).unwrap_or(i32::MAX);
        let offset = i32::try_from(asked.offset).unwrap_or(i32::MAX);
        let sort = asked.sort;
        let search = asked.search;
        let filters = asked.filters;
        let words = search_words(search.as_deref());
        let filters_json = filters_to_json(&filters).to_string();
        let sort_column = sort.as_ref().map(|sort| sort.column.clone());
        let sort_descending = sort.as_ref().is_some_and(|sort| sort.descending);
        let db = self.clone();
        self.run(async move {
            crate::lists::read_only(&db, async |conn| {
                let read_columns = crate::lists::list_columns_and_edit(&mut *conn, &id).await?;
                let read: Vec<FoundRow> = sqlx::query_as(
                    "SELECT cells, keys, row_key::text, matching \
                       FROM blank.find_list_rows($1, $2, $3, $4, $5, $6, $7::text[], $8::jsonb)",
                )
                .bind(&id)
                .bind(limit)
                .bind(offset)
                .bind(scope.as_deref())
                .bind(sort_column.as_deref())
                .bind(sort_descending)
                .bind(&words)
                .bind(&filters_json)
                .fetch_all(&mut *conn)
                .await
                .map_err(map_find_error)?;
                let mut rows = Vec::with_capacity(read.len());
                let mut keys = Vec::with_capacity(read.len());
                let mut row_keys = Vec::with_capacity(read.len());
                let mut phones = Vec::with_capacity(read.len());
                let mut matching = None;
                for (cells, cell_keys, key, matched) in read {
                    if matching.is_none() {
                        matching = u64::try_from(matched).ok();
                    }
                    let Some(cells) = cells else {
                        continue;
                    };
                    phones.push(read_columns.phone(&cells));
                    rows.push(crate::looks::ordered_cells(&read_columns.places, &cells));
                    let cell_keys = cell_keys.unwrap_or_default();
                    keys.push(crate::looks::ordered_cells(
                        &read_columns.places,
                        &cell_keys,
                    ));
                    if let Some(key) = crate::edits::parse_row_key(key.as_deref())? {
                        row_keys.push(key);
                    }
                }
                if row_keys.len() != rows.len() {
                    row_keys.clear();
                }
                Ok(ListPage {
                    whatsapp: read_columns.whatsapp(phones),
                    columns: read_columns.columns,
                    rows,
                    keys,
                    edit: read_columns.edit,
                    row_keys,
                    matching,
                    look: read_columns.look,
                    views: Box::new(read_columns.views),
                })
            })
            .await
            .context("read the list")
        })
    }

    /// Reads the different values of one shown column of a list, or its scope column, with
    /// their counts. At most `limit` values and never more than 100.
    pub fn column_values(
        &self,
        list: String,
        column: String,
        scope: Option<String>,
        limit: u32,
    ) -> impl Future<Output = anyhow::Result<ColumnValues>> + Send + 'static {
        let effective = limit.min(100);
        let fetch = i32::try_from(effective).unwrap_or(100).saturating_add(1);
        let db = self.clone();
        self.run(async move {
            crate::lists::read_only(&db, async |conn| {
                let rows: Vec<(String, i64)> = sqlx::query_as(
                    "SELECT value, row_count FROM blank.list_column_values($1, $2, $3, $4)",
                )
                .bind(&list)
                .bind(&column)
                .bind(scope.as_deref())
                .bind(fetch)
                .fetch_all(&mut *conn)
                .await
                .map_err(map_find_error)?;
                let take = usize::try_from(effective).unwrap_or(0);
                let more = rows.len() > take;
                let values = rows
                    .into_iter()
                    .take(take)
                    .map(|(value, count)| ValueCount {
                        value,
                        count: u64::try_from(count).unwrap_or(0),
                    })
                    .collect();
                Ok(ColumnValues { values, more })
            })
            .await
            .context("read the column's values")
        })
    }
}

/// Splits a person's search text into the words every matching row must show. Only the
/// first 200 characters count.
pub(crate) fn search_words(search: Option<&str>) -> Vec<String> {
    search
        .map(|text| {
            text.chars()
                .take(200)
                .collect::<String>()
                .split_whitespace()
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Turns filters into the JSON the database reads, with every value bound.
pub(crate) fn filters_to_json(filters: &[Filter]) -> Json {
    let items: Vec<Json> = filters
        .iter()
        .map(|filter| {
            let mut object = JsonMap::new();
            object.insert("column".to_string(), Json::String(filter.column.clone()));
            object.insert(
                "keep".to_string(),
                Json::Array(
                    filter
                        .keep
                        .iter()
                        .map(|value| Json::String(value.clone()))
                        .collect(),
                ),
            );
            if let Some(from) = &filter.from {
                object.insert("from".to_string(), Json::String(from.clone()));
            }
            if let Some(to) = &filter.to {
                object.insert("to".to_string(), Json::String(to.clone()));
            }
            Json::Object(object)
        })
        .collect();
    Json::Array(items)
}

/// Reads a find call's database refusal into one of the plain sentences, or keeps the
/// database error as it is.
pub(crate) fn map_find_error(error: sqlx::Error) -> anyhow::Error {
    if let sqlx::Error::Database(database) = &error
        && let Some(pg) = database.try_downcast_ref::<PgDatabaseError>()
    {
        let sentence = match pg.code() {
            "BK201" => Some("This list has no such column."),
            "BK202" => Some("That column cannot be filtered from one value to another."),
            "BK203" => Some("That is not a value this column can be filtered by."),
            _ => None,
        };
        if let Some(sentence) = sentence {
            return FindError { sentence }.into();
        }
    }
    error.into()
}
