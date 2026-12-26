//! A business moving into a machine: the bytes arrive in a private folder beside the
//! workspace until they are unpacked and put in its place.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::{
    Extension, Router,
    extract::{Path as AxumPath, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use blank_protocol::PROTOCOL_VERSION;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    door,
    pass::{Claims, Role},
    shared::Shared,
};

/// What a move is as this server keeps it between requests.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Meta {
    pub id: String,
    pub phase: String,
    pub error: Option<String>,
}

/// The folder beside the workspace where one move is kept.
pub(crate) struct Moving {
    pub(crate) moving_dir: PathBuf,
    pub(crate) control: Mutex<()>,
}

impl Moving {
    pub(crate) fn new(_shared: Arc<Shared>, state_dir: PathBuf, _install_dir: PathBuf) -> Moving {
        let mut raw = state_dir.as_os_str().to_os_string();
        raw.push(".moving");
        Moving {
            moving_dir: PathBuf::from(raw),
            control: Mutex::new(()),
        }
    }

    pub(crate) fn load(&self) -> std::io::Result<Option<Meta>> {
        match fs::read(self.moving_dir.join("state.json")) {
            Ok(bytes) => {
                let meta = serde_json::from_slice(&bytes).map_err(std::io::Error::other)?;
                Ok(Some(meta))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.control
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// What the address asks for in its query.
#[derive(Deserialize)]
pub(crate) struct Asked {
    pub protocol: Option<u32>,
}

/// The routes for a business moving in.
pub(crate) fn routes(moving: Arc<Moving>) -> Router<Arc<Shared>> {
    Router::new()
        .route("/move-in/{id}", get(status_of))
        .layer(Extension(moving))
}

fn error(status: StatusCode, code: &str) -> Response {
    let body = json!({ "error": code }).to_string();
    (status, [(header::CONTENT_TYPE, "application/json")], body).into_response()
}

fn json_ok(value: Value) -> Response {
    let body = value.to_string();
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        body,
    )
        .into_response()
}

/// Lets only the owner with this protocol version in.
async fn owner(
    shared: &Arc<Shared>,
    headers: &HeaderMap,
    protocol: Option<u32>,
) -> Result<Claims, Response> {
    let visitor = door::let_in(shared, headers).await.map_err(refusal)?;
    if visitor.claims.role != Role::Admin {
        return Err(error(StatusCode::FORBIDDEN, "forbidden"));
    }
    if protocol != Some(PROTOCOL_VERSION) {
        return Err(error(StatusCode::UPGRADE_REQUIRED, "wrong_protocol"));
    }
    Ok(visitor.claims)
}

fn refusal(status: StatusCode) -> Response {
    let code = match status {
        StatusCode::UNAUTHORIZED => "unauthorized",
        StatusCode::FORBIDDEN => "forbidden",
        _ => "refused",
    };
    error(status, code)
}

fn copy_length(path: &Path) -> u64 {
    fs::metadata(path).map(|meta| meta.len()).unwrap_or(0)
}

/// Says where a move stands.
async fn status_of(
    State(shared): State<Arc<Shared>>,
    Extension(moving): Extension<Arc<Moving>>,
    AxumPath(id): AxumPath<String>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    if let Err(response) = owner(&shared, &headers, asked.protocol).await {
        return response;
    }
    let _control = moving.lock();
    let meta = match moving.load() {
        Ok(Some(meta)) if meta.id == id => meta,
        Ok(_) => return error(StatusCode::NOT_FOUND, "no_move"),
        Err(_) => return error(StatusCode::INTERNAL_SERVER_ERROR, "failed"),
    };
    let body = match meta.phase.as_str() {
        "arriving" => json!({
            "step": "arriving",
            "have": copy_length(&moving.moving_dir.join("copy")),
        }),
        "unpacking" => json!({"step": "unpacking"}),
        "checking" | "ready" | "swapping" | "placed" | "rolling_back" => {
            json!({"step": "checking"})
        }
        "open" => json!({"step": "open"}),
        "failed" => json!({
            "step": "failed",
            "error": meta.error.as_deref().unwrap_or("failed"),
        }),
        _ => json!({"step": "failed", "error": "failed"}),
    };
    json_ok(body)
}
