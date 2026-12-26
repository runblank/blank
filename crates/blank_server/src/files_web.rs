//! The files of a business on a machine, answered over its public port.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::{
    Extension, Router,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use blank_core::FieldKind;
use blank_core::SheetRef;
use blank_core::file_field::{self, FILES_FOLDER};
use blank_db::Database;
use blank_protocol::PROTOCOL_VERSION;
use serde::Deserialize;
use serde_json::json;

use crate::{door::Visitor, pass::Role, shared::Shared};
/// The path of the files' address.
pub(crate) const PATH: &str = "/files";
#[derive(Deserialize)]
struct Asked {
    protocol: Option<u32>,
    sheet: Option<String>,
    key: Option<String>,
    value: Option<String>,
}
/// The routes for the files of a business on a machine.
pub(crate) fn routes(folder: Option<PathBuf>) -> Router<Arc<Shared>> {
    Router::new()
        .route(PATH, get(get_file))
        .layer(Extension(folder))
}
fn error(status: StatusCode, code: &str) -> Response {
    let body = json!({ "error": code }).to_string();
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}
fn refused(status: StatusCode) -> Response {
    let code = match status {
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        _ => "refused",
    };
    error(status, code)
}
async fn open(
    shared: &Arc<Shared>,
    headers: &HeaderMap,
    folder: Option<PathBuf>,
    protocol: Option<u32>,
) -> Result<(Visitor, Database, PathBuf), Response> {
    let visitor = crate::door::let_in(shared, headers)
        .await
        .map_err(refused)?;
    if protocol != Some(PROTOCOL_VERSION) {
        return Err(error(StatusCode::UPGRADE_REQUIRED, "wrong_protocol"));
    }
    let Some(db) = visitor.db.clone() else {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "opening"));
    };
    let Some(folder) = folder else {
        return Err(error(StatusCode::SERVICE_UNAVAILABLE, "opening"));
    };
    Ok((visitor, db, folder))
}
/// The path of the regular file that `value` names inside `workspace`, or `None` when the
/// value leaves the files folder or names a link or something that is not a regular file.
fn regular_file(workspace: &Path, value: &str) -> Option<PathBuf> {
    let parts = file_field::file_parts(value)?;
    let mut path = workspace.join(FILES_FOLDER);
    let meta = fs::symlink_metadata(&path).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return None;
    }
    for (index, part) in parts.iter().enumerate() {
        path.push(part);
        let meta = fs::symlink_metadata(&path).ok()?;
        let last = index + 1 == parts.len();
        if meta.file_type().is_symlink() {
            return None;
        }
        if last && !meta.is_file() {
            return None;
        }
        if !last && !meta.is_dir() {
            return None;
        }
    }
    Some(path)
}
/// A path from a file field of `at` that this person may see, or `None`.
async fn locate(
    db: &Database,
    workspace: &Path,
    at: &SheetRef,
    value: &str,
    admin: bool,
) -> Option<PathBuf> {
    let sheet = db
        .sheet(at.kind.clone(), at.key.clone())
        .await
        .ok()
        .flatten()?;
    let found = sheet.fields.iter().any(|field| {
        field.value == value
            && field
                .edit
                .as_ref()
                .is_some_and(|edit| edit.kind == FieldKind::File)
    });
    if !found || (!admin && !file_field::has_private_folder(value)) {
        return None;
    }
    regular_file(workspace, value)
}
async fn get_file(
    State(shared): State<Arc<Shared>>,
    Extension(folder): Extension<Option<PathBuf>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    let (visitor, db, workspace) = match open(&shared, &headers, folder, asked.protocol).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let (Some(sheet), Some(key), Some(value)) = (asked.sheet, asked.key, asked.value) else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let at = SheetRef { kind: sheet, key };
    let admin = visitor.claims.role == Role::Admin;
    let Some(path) = locate(&db, &workspace, &at, &value, admin).await else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return error(StatusCode::NOT_FOUND, "no_file");
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, bytes.len().to_string())
        .body(Body::from(bytes))
        .unwrap_or_else(|_| error(StatusCode::INTERNAL_SERVER_ERROR, "failed"))
}
