use crate::Database;
use crate::sheets::sheet_kinds;
use anyhow::Context;
use blank_core::{
    ColumnKind, EditDecl, Json, JsonMap, ListColumn, ListEdit, ListLook, ListPage, ListScope,
    ListSummary, ListViews, RowsWhatsApp, parse_json,
};
use sqlx::PgConnection;

type PageRow = (Vec<Option<String>>, Vec<Option<String>>, Option<String>);
type ListRow = (
    String,
    String,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<i64>,
);

/// Reads the tiles of a list or of one of its scopes inside a savepoint, so a failed read
/// leaves the transaction usable. `None` when they cannot be read, including when the
/// statement is cancelled. Only the list's id is logged.
async fn tiles_of(
    conn: &mut PgConnection,
    list_id: &str,
    scope: Option<&str>,
) -> anyhow::Result<Option<String>> {
    sqlx::query("SAVEPOINT blank_list_tiles")
        .execute(&mut *conn)
        .await?;
    let read = sqlx::query_scalar::<_, Option<String>>("SELECT blank.list_tiles($1, $2)::text")
        .bind(list_id)
        .bind(scope)
        .fetch_one(&mut *conn)
        .await;
    match read {
        Ok(tiles) => {
            sqlx::query("RELEASE SAVEPOINT blank_list_tiles")
                .execute(&mut *conn)
                .await?;
            Ok(tiles)
        }
        Err(_) => {
            sqlx::query("ROLLBACK TO SAVEPOINT blank_list_tiles")
                .execute(&mut *conn)
                .await?;
            sqlx::query("RELEASE SAVEPOINT blank_list_tiles")
                .execute(&mut *conn)
                .await?;
            tracing::warn!(list = %list_id, "the tiles of a list could not be read");
            Ok(None)
        }
    }
}

pub(crate) fn column_kind(text: &str) -> anyhow::Result<ColumnKind> {
    match text {
        "text" => Ok(ColumnKind::Text),
        "number" => Ok(ColumnKind::Number),
        "date" => Ok(ColumnKind::Date),
        "flag" => Ok(ColumnKind::Flag),
        other => anyhow::bail!("unknown column kind: {other}"),
    }
}

/// Runs `work` on an org connection inside a read-only transaction with a statement
/// timeout and no just-in-time compiling, then closes the connection instead of
/// returning it to the pool.
pub(crate) async fn read_only<T>(
    db: &Database,
    work: impl AsyncFnOnce(&mut PgConnection) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let mut conn = db.org().acquire().await.context("take an org connection")?;
    let result: anyhow::Result<T> = async {
        let mut tx = sqlx::Connection::begin(&mut *conn)
            .await
            .context("begin the read transaction")?;
        sqlx::query("SET TRANSACTION READ ONLY")
            .execute(&mut *tx)
            .await
            .context("make the read transaction read only")?;
        sqlx::query("SET LOCAL statement_timeout = '10s'")
            .execute(&mut *tx)
            .await
            .context("set the read statement timeout")?;
        sqlx::query("SET LOCAL jit = off")
            .execute(&mut *tx)
            .await
            .context("turn just-in-time compiling off")?;
        let value = work(&mut tx).await?;
        tx.rollback()
            .await
            .context("roll back the read transaction")?;
        Ok(value)
    }
    .await;
    crate::close_quietly(conn).await;
    result
}

/// Reads a list's settings as its comment wrote them, when it is a list.
pub(crate) async fn list_settings(
    conn: &mut PgConnection,
    id: &str,
) -> anyhow::Result<Option<Json>> {
    let settings: Option<String> = sqlx::query_scalar(
        "SELECT blank.list_settings(obj_description(c.oid, 'pg_class'))::text \
           FROM pg_class c \
          WHERE c.relnamespace = 'org'::regnamespace AND c.relname = $1 \
            AND c.relkind IN ('r', 'p', 'v', 'm') \
          LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .context("read the list's settings")?
    .flatten();
    Ok(settings.as_deref().and_then(parse_json))
}

/// Reads the views a list's comment declares, or none when it is not a list.
pub(crate) async fn list_views(conn: &mut PgConnection, id: &str) -> anyhow::Result<ListViews> {
    let settings = list_settings(&mut *conn, id).await?;
    list_views_with(conn, id, settings.as_ref()).await
}

/// Reads the views a list's comment declares, keeping only each view whose named
/// columns the list's view has and whose day column holds a date or a day with a time.
pub(crate) async fn list_views_with(
    conn: &mut PgConnection,
    id: &str,
    settings: Option<&Json>,
) -> anyhow::Result<ListViews> {
    let views = ListViews::read(settings.and_then(|settings| settings.get("show_as")));
    if views.board.is_none() && views.calendar.is_none() && views.timeline.is_none() {
        return Ok(views);
    }
    let shape: Vec<(String, String)> = sqlx::query_as(
        "SELECT s.name, t.typname::text \
           FROM blank.list_shape($1) s JOIN pg_type t ON t.oid = s.type_id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
    .context("read the list's columns for its views")?;
    let columns: Vec<(String, bool)> = shape
        .into_iter()
        .map(|(name, type_name)| {
            let day = matches!(type_name.as_str(), "date" | "timestamp" | "timestamptz");
            (name, day)
        })
        .collect();
    let mut views = views.on_columns(&columns);
    if views
        .timeline
        .as_ref()
        .is_some_and(|timeline| timeline.after.is_some())
    {
        // `after` only works for a list whose `"rows"` key has one column.
        let single: bool = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM jsonb_object_keys(blank.list_row_key_map($1))) = 1",
        )
        .bind(id)
        .fetch_one(&mut *conn)
        .await
        .context("check the list's row key for its timeline")?;
        if !single && let Some(timeline) = views.timeline.as_mut() {
            timeline.after = None;
        }
    }
    Ok(views)
}

/// A positive number the AI wrote, or `None` when the value is not one.
fn positive(value: Option<&Json>) -> Option<f32> {
    match value? {
        Json::Number(number) => number
            .as_f64()
            .map(|value| value as f32)
            .filter(|value| value.is_finite() && *value > 0.0),
        _ => None,
    }
}

/// Where the AI said a column's content sits, when it is one of the three places.
fn valid_align(value: Option<&Json>) -> Option<String> {
    match value? {
        Json::String(align) if matches!(align.as_str(), "left" | "right" | "center") => {
            Some(align.clone())
        }
        _ => None,
    }
}

/// The width, share and alignment the AI gave one column in the list's layout.
fn column_layout(
    settings: Option<&Json>,
    name: &str,
) -> (Option<f32>, Option<f32>, Option<String>) {
    let Some(Json::Object(settings)) = settings else {
        return (None, None, None);
    };
    let Some(Json::Object(layout)) = settings.get("layout") else {
        return (None, None, None);
    };
    let Some(Json::Object(columns)) = layout.get("columns") else {
        return (None, None, None);
    };
    let Some(Json::Object(column)) = columns.get(name) else {
        return (None, None, None);
    };
    (
        positive(column.get("width")),
        positive(column.get("grow")),
        valid_align(column.get("align")),
    )
}

/// The new-row form layout the AI wrote, when the list's comment holds one.
fn form_layout(settings: Option<&Json>) -> Option<Json> {
    let Some(Json::Object(settings)) = settings else {
        return None;
    };
    let Some(Json::Object(layout)) = settings.get("layout") else {
        return None;
    };
    layout.get("form").filter(|form| form.is_array()).cloned()
}

/// A list's columns and what its window is told about changing rows by hand, as the person
/// arranged them.
pub(crate) struct ListColumns {
    /// The columns shown, in the person's order and under their names.
    pub columns: Vec<ListColumn>,
    /// What a person may change by hand, lined up with `columns`.
    pub edit: Option<ListEdit>,
    /// The person's look, cleaned to the columns the view has now.
    pub look: ListLook,
    /// For each column shown, its place among the view's own shown columns.
    pub places: Vec<usize>,
    /// The views the list's comment declares besides its columns.
    pub views: ListViews,
    /// The button of the rows that writes on WhatsApp.
    pub whatsapp: Option<RowsButton>,
}

/// The button that writes on WhatsApp from a row, and where the row has what it needs. Places
/// are those among the view's own shown columns.
pub(crate) struct RowsButton {
    button: Json,
    phone: usize,
    /// The variables of the template whose value is a column of the row.
    columns: Vec<(String, usize)>,
}

impl RowsButton {
    /// What a row with these cells puts into it: the phone number and the values.
    fn row(&self, cells: &[Option<String>]) -> Option<JsonMap<String, Json>> {
        let cell = |at: usize| cells.get(at).cloned().flatten();
        let values = self.button.get("values").and_then(Json::as_object);
        let mut values = values.cloned().unwrap_or_default();
        for (variable, at) in &self.columns {
            values.insert(variable.clone(), cell(*at).unwrap_or_default().into());
        }
        let mut row = JsonMap::new();
        row.insert("to".to_string(), cell(self.phone)?.into());
        row.insert("values".to_string(), values.into());
        Some(row)
    }
}

impl ListColumns {
    /// What a row with these cells puts into its button.
    pub(crate) fn whom(&self, cells: &[Option<String>]) -> Option<JsonMap<String, Json>> {
        self.whatsapp.as_ref()?.row(cells)
    }

    /// What the rows offer on WhatsApp, with what each puts into its button.
    pub(crate) fn whatsapp(
        &self,
        rows: Vec<Option<JsonMap<String, Json>>>,
    ) -> Option<RowsWhatsApp> {
        RowsWhatsApp::new(&self.whatsapp.as_ref()?.button, rows)
    }
}

/// The button that a list's settings give its rows, when one of its columns holds phone
/// numbers.
fn whatsapp_button(settings: Option<&Json>, shown: &[String]) -> Option<RowsButton> {
    let place = |name: &str| shown.iter().position(|column| column == name);
    let button = settings?.get("whatsapp")?.get("button")?;
    let mut declared = settings?.get("edit")?.as_object()?.iter();
    let phone = declared.find_map(|(name, edit)| {
        let kind = EditDecl::read(Some(edit))?.as_kind?;
        let place = place(name)?;
        (kind == "phone").then_some(place)
    });
    let values = button.get("values").and_then(Json::as_object);
    let values = values.into_iter().flatten();
    let columns = values.filter_map(|(variable, value)| {
        let column = value.get("column")?.as_str()?;
        Some((variable.clone(), place(column)?))
    });
    Some(RowsButton {
        button: button.clone(),
        phone: phone?,
        columns: columns.collect(),
    })
}

/// A list's shown columns and what its window is told about changing rows by hand.
pub(crate) async fn list_columns_and_edit(
    conn: &mut PgConnection,
    id: &str,
) -> anyhow::Result<ListColumns> {
    let kinds = sheet_kinds(&mut *conn).await?;
    let settings = list_settings(&mut *conn, id).await?;
    let views = list_views_with(&mut *conn, id, settings.as_ref()).await?;
    let shape: Vec<(String, String, Option<String>)> =
        sqlx::query_as("SELECT name, kind, sheet FROM blank.list_columns($1)")
            .bind(id)
            .fetch_all(&mut *conn)
            .await?;
    let names: Vec<String> = shape.iter().map(|(name, _, _)| name.clone()).collect();
    let look = crate::looks::read_look(&mut *conn, id).await?;
    let look = look.clean(&names).clean_views(&views);
    let places = crate::looks::places(&look, &names);
    let all_columns = shape
        .into_iter()
        .map(|(name, kind, sheet)| {
            let (width, grow, align) = column_layout(settings.as_ref(), &name);
            Ok(ListColumn {
                label: name.clone(),
                name,
                kind: column_kind(&kind)?,
                sheet: sheet.filter(|sheet| kinds.contains(sheet)),
                width,
                grow,
                align,
                ..Default::default()
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut columns: Vec<ListColumn> = places
        .iter()
        .map(|&place| {
            let mut column = all_columns[place].clone();
            column.label = look.label_of(&column.name);
            column
        })
        .collect();
    if let Some(form) = form_layout(settings.as_ref())
        && let Some(first) = columns.first_mut()
    {
        first.form = Some(form);
    }
    let edit =
        crate::edits::list_edit_with(&mut *conn, id, settings.as_ref(), &names, &views, &columns)
            .await?;
    Ok(ListColumns {
        columns,
        edit,
        look,
        places,
        views,
        whatsapp: whatsapp_button(settings.as_ref(), &names),
    })
}

/// Reads every list and its processes, with their names, counts and asides, on `conn`.
pub(crate) async fn read_list_summaries(
    conn: &mut PgConnection,
) -> anyhow::Result<Vec<ListSummary>> {
    // One row for each list and process. A list that is not split has one row.
    // What a list says about all of it is worked out once, not once for each
    // of its processes.
    let rows: Vec<ListRow> = sqlx::query_as(
        "WITH l AS MATERIALIZED ( \
                 SELECT f.id, f.name, f.row_count, f.place, blank.list_aside(f.id) AS aside, \
                        b.in_group, b.place AS number \
                   FROM blank.lists() WITH ORDINALITY AS f(id, name, row_count, place) \
                   LEFT JOIN blank.sidebar() b ON b.id = f.id AND NOT b.page) \
             SELECT l.id, l.name, l.row_count, l.aside, s.name, s.row_count, \
                    CASE WHEN s.name IS NOT NULL THEN blank.list_aside(l.id, s.name) END, \
                    l.in_group, l.number \
               FROM l \
               LEFT JOIN LATERAL blank.list_scopes(l.id) WITH ORDINALITY \
                    AS s(name, row_count, place) ON true \
              ORDER BY l.place, s.place",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut lists: Vec<ListSummary> = Vec::new();
    for (id, name, count, aside, scope, scope_count, scope_aside, group, order) in rows {
        if lists.last().is_none_or(|list| list.id != id) {
            lists.push(ListSummary {
                id,
                name,
                count: count.and_then(|count| u64::try_from(count).ok()),
                aside,
                scopes: Vec::new(),
                tiles: Vec::new(),
                views: Vec::new(),
                group,
                order,
            });
        }
        if let (Some(name), Some(list)) = (scope, lists.last_mut()) {
            list.scopes.push(ListScope {
                name,
                count: scope_count
                    .and_then(|count| u64::try_from(count).ok())
                    .unwrap_or(0),
                aside: scope_aside,
                tiles: Vec::new(),
            });
        }
    }
    Ok(lists)
}

/// Reads the workspace's lists, in the order the top bar shows them, on `conn`.
pub(crate) async fn read_lists(conn: &mut PgConnection) -> anyhow::Result<Vec<ListSummary>> {
    let mut lists = read_list_summaries(conn).await?;
    add_list_details(conn, &mut lists).await?;
    Ok(lists)
}

/// Adds each list's figures and saved views, and keeps only the links its lists and the
/// workspace's sheets still have.
async fn add_list_details(
    conn: &mut PgConnection,
    lists: &mut [ListSummary],
) -> anyhow::Result<()> {
    let kinds = sheet_kinds(&mut *conn).await?;
    for list in lists.iter_mut() {
        let id = list.id.clone();
        if let Some(whole) = tiles_of(&mut *conn, &id, None).await? {
            list.tiles = blank_core::Block::tiles_from_json(Some(&whole));
        }
        let shown: Vec<String> = sqlx::query_scalar("SELECT name FROM blank.list_columns($1)")
            .bind(&id)
            .fetch_all(&mut *conn)
            .await?;
        let views: Option<String> = sqlx::query_scalar("SELECT blank.list_views($1)::text")
            .bind(&id)
            .fetch_one(&mut *conn)
            .await?;
        let views = views.as_deref().and_then(blank_core::parse_json);
        list.views = blank_core::SavedView::read_all(views.as_ref(), &shown);
        let scopes: Vec<String> = list.scopes.iter().map(|scope| scope.name.clone()).collect();
        for scope in scopes {
            if let Some(scope_tiles) = tiles_of(&mut *conn, &id, Some(&scope)).await?
                && let Some(part) = list.scopes.iter_mut().find(|part| part.name == scope)
            {
                part.tiles = blank_core::Block::tiles_from_json(Some(&scope_tiles));
            }
        }
    }
    let list_ids: Vec<String> = lists.iter().map(|list| list.id.clone()).collect();
    for list in lists.iter_mut() {
        for tile in &mut list.tiles {
            tile.keep_links_to(&kinds, &list_ids);
        }
        for part in &mut list.scopes {
            for tile in &mut part.tiles {
                tile.keep_links_to(&kinds, &list_ids);
            }
        }
    }
    Ok(())
}

impl Database {
    /// The workspace's lists, in the order the top bar shows them.
    pub fn lists(&self) -> impl Future<Output = anyhow::Result<Vec<ListSummary>>> + Send + 'static {
        let db = self.clone();
        self.run(async move {
            read_only(&db, async |conn| read_lists(&mut *conn).await)
                .await
                .context("read the lists")
        })
    }
}

/// Reads `limit` rows of a list, skipping the first `offset`, on `conn`. With a `scope`,
/// only the rows of that process.
pub(crate) async fn read_list_page(
    conn: &mut PgConnection,
    id: &str,
    scope: Option<&str>,
    limit: u32,
    offset: u32,
) -> anyhow::Result<ListPage> {
    let limit = i32::try_from(limit).unwrap_or(i32::MAX);
    let offset = i32::try_from(offset).unwrap_or(i32::MAX);
    let read_columns = list_columns_and_edit(&mut *conn, id).await?;
    let read: Vec<PageRow> =
        sqlx::query_as("SELECT cells, keys, row_key::text FROM blank.list_rows($1, $2, $3, $4)")
            .bind(id)
            .bind(limit)
            .bind(offset)
            .bind(scope)
            .fetch_all(&mut *conn)
            .await?;
    let mut rows = Vec::with_capacity(read.len());
    let mut keys = Vec::with_capacity(read.len());
    let mut row_keys = Vec::with_capacity(read.len());
    let mut whom = Vec::with_capacity(read.len());
    for (cells, cell_keys, key) in read {
        whom.push(read_columns.whom(&cells));
        rows.push(crate::looks::ordered_cells(&read_columns.places, &cells));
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
        whatsapp: read_columns.whatsapp(whom),
        columns: read_columns.columns,
        rows,
        keys,
        edit: read_columns.edit,
        row_keys,
        matching: None,
        look: read_columns.look,
        views: Box::new(read_columns.views),
    })
}

impl Database {
    /// Reads `limit` rows of a list, skipping the first `offset`, and how many rows match in
    /// all. With a `scope`, only the rows of that process.
    pub fn list_page(
        &self,
        id: impl Into<String>,
        scope: Option<String>,
        limit: u32,
        offset: u32,
    ) -> impl Future<Output = anyhow::Result<ListPage>> + Send + 'static {
        self.find_list_page(crate::ListFind {
            list: id.into(),
            scope,
            limit,
            offset,
            sort: None,
            search: None,
            filters: Vec::new(),
        })
    }
}
