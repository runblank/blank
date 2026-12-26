//! The newest export of a business, kept for an hour for the owner to download.

use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    body::{Body, Bytes},
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use blank_protocol::ExportReady;
use futures_util::stream;
use rand::{RngExt, distr::Alphanumeric};
use serde::Deserialize;

use crate::{door, pass::Role, shared};

/// How long an export is kept.
const KEPT_FOR: Duration = Duration::from_secs(60 * 60);

/// The export a machine keeps now, if any.
#[derive(Clone, Default)]
pub(crate) struct Exports(Arc<Inner>);

#[derive(Default)]
struct Inner {
    kept: Mutex<Option<Kept>>,
}

struct Kept {
    id: String,
    path: PathBuf,
    bytes: u64,
    expires: Instant,
}

impl Exports {
    /// Keeps the export at `path` in place of the older one, which is removed. A download
    /// that already opened the older file goes on to its end.
    pub(crate) fn publish(&self, path: PathBuf, bytes: u64, made_at: String) -> ExportReady {
        let id: String = rand::rng()
            .sample_iter(&Alphanumeric)
            .take(43)
            .map(char::from)
            .collect();
        let expires = Instant::now() + KEPT_FOR;
        let old = {
            let mut kept = self.0.kept.lock().unwrap();
            kept.replace(Kept {
                id: id.clone(),
                path: path.clone(),
                bytes,
                expires,
            })
        };
        if let Some(old) = old {
            let _ = fs::remove_file(old.path);
        }
        let inner = self.0.clone();
        let expiring = id.clone();
        if tokio::runtime::Handle::try_current().is_ok() {
            tokio::spawn(async move {
                tokio::time::sleep(KEPT_FOR).await;
                let removed = {
                    let mut kept = inner.kept.lock().unwrap();
                    match kept.as_ref() {
                        Some(current)
                            if current.id == expiring && Instant::now() >= current.expires =>
                        {
                            kept.take()
                        }
                        _ => None,
                    }
                };
                if let Some(removed) = removed {
                    let _ = fs::remove_file(removed.path);
                }
            });
        }
        ExportReady {
            export: id,
            bytes,
            made_at,
        }
    }

    /// The file an export id names, when it has not been replaced or kept too long.
    pub(crate) fn lookup(&self, id: &str) -> Option<(PathBuf, u64)> {
        let kept = self.0.kept.lock().unwrap();
        let kept = kept.as_ref()?;
        if !shared::same(id.as_bytes(), kept.id.as_bytes()) {
            return None;
        }
        if Instant::now() >= kept.expires {
            return None;
        }
        Some((kept.path.clone(), kept.bytes))
    }

    /// Forgets the kept export and removes its file.
    pub(crate) fn clear(&self) {
        let kept = self.0.kept.lock().unwrap().take();
        if let Some(kept) = kept {
            let _ = fs::remove_file(kept.path);
        }
    }

    /// Where the kept export is, while there is one.
    pub(crate) fn kept_path(&self) -> Option<PathBuf> {
        self.0
            .kept
            .lock()
            .unwrap()
            .as_ref()
            .map(|kept| kept.path.clone())
    }
}

/// What a download asks for in its query.
#[derive(Deserialize)]
pub(crate) struct Asked {
    protocol: Option<u32>,
    id: Option<String>,
}

/// Why a download asked for a range that cannot be given.
enum RangeAsk {
    Whole,
    From(u64, u64),
    Invalid,
}

fn parse_range(value: Option<&axum::http::HeaderValue>, total: u64) -> RangeAsk {
    let Some(value) = value else {
        return RangeAsk::Whole;
    };
    let Ok(text) = value.to_str() else {
        return RangeAsk::Invalid;
    };
    let Some(spec) = text.strip_prefix("bytes=") else {
        return RangeAsk::Invalid;
    };
    if spec.contains(',') {
        return RangeAsk::Invalid;
    }
    let Some((from, to)) = spec.split_once('-') else {
        return RangeAsk::Invalid;
    };
    if from.is_empty() || !from.bytes().all(|byte| byte.is_ascii_digit()) || total == 0 {
        return RangeAsk::Invalid;
    }
    let Ok(from) = from.parse::<u64>() else {
        return RangeAsk::Invalid;
    };
    if from >= total {
        return RangeAsk::Invalid;
    }
    let to = if to.is_empty() {
        total - 1
    } else {
        if !to.bytes().all(|byte| byte.is_ascii_digit()) {
            return RangeAsk::Invalid;
        }
        match to.parse::<u64>() {
            Ok(to) => to.min(total - 1),
            Err(_) => return RangeAsk::Invalid,
        }
    };
    if to < from {
        return RangeAsk::Invalid;
    }
    RangeAsk::From(from, to)
}

fn no_export() -> Response {
    let body = serde_json::json!({ "error": "no_export" }).to_string();
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn pieces(
    file: fs::File,
    length: u64,
) -> impl stream::Stream<Item = Result<Bytes, std::io::Error>> {
    let busy = crate::files_web::hold_file();
    stream::unfold(
        (file, busy, length),
        |(mut file, busy, remaining)| async move {
            if remaining == 0 {
                return None;
            }
            let mut buffer = vec![0u8; remaining.min(64 * 1024) as usize];
            match file.read_exact(&mut buffer) {
                Ok(()) => {
                    let next = remaining - buffer.len() as u64;
                    Some((Ok(Bytes::from(buffer)), (file, busy, next)))
                }
                Err(error) => Some((Err(error), (file, busy, 0))),
            }
        },
    )
}

/// Answers a download of the kept export, in whole or in one range.
pub(crate) async fn answer(
    State(shared): State<Arc<shared::Shared>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
) -> Response {
    let visitor = match door::let_in(&shared, &headers).await {
        Ok(visitor) => visitor,
        Err(status) => return status.into_response(),
    };
    if visitor.claims.role != Role::Admin {
        return StatusCode::FORBIDDEN.into_response();
    }
    if asked.protocol != Some(blank_protocol::PROTOCOL_VERSION) {
        return StatusCode::UPGRADE_REQUIRED.into_response();
    }
    let Some(backups) = shared.backups() else {
        return no_export();
    };
    let Some(id) = asked.id else {
        return no_export();
    };
    let Some((path, total)) = backups.exports().lookup(&id) else {
        return no_export();
    };
    let (from, to, partial) = match parse_range(headers.get(header::RANGE), total) {
        RangeAsk::Whole => {
            if total == 0 {
                let response = Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "application/octet-stream")
                    .header(header::CONTENT_LENGTH, 0)
                    .header(header::ACCEPT_RANGES, "bytes")
                    .body(Body::empty());
                return response
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
            }
            (0, total - 1, false)
        }
        RangeAsk::From(from, to) => (from, to, true),
        RangeAsk::Invalid => {
            let response = Response::builder()
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                .body(Body::empty());
            return response.unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    };
    let Ok(mut file) = fs::File::open(&path) else {
        return no_export();
    };
    if file.seek(SeekFrom::Start(from)).is_err() {
        return no_export();
    }
    let length = to - from + 1;
    let status = if partial {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, length)
        .header(header::ACCEPT_RANGES, "bytes");
    if partial {
        builder = builder.header(header::CONTENT_RANGE, format!("bytes {from}-{to}/{total}"));
    }
    builder
        .body(Body::from_stream(pieces(file, length)))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}
