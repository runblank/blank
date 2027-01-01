//! The door Meta's news comes in by: a port of its own on a machine, which answers one
//! address with a secret in it, gives the pictures of products, and nothing else. What comes
//! in is kept before Meta hears that it arrived. It is worked off afterwards, in `events`.

use std::{net::SocketAddr, path::Path, sync::Arc, time::Duration};

use axum::{
    Router,
    body::{self, Body},
    extract::{Request, State},
    http::{HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use rand::{RngExt, distr::Alphanumeric};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use super::catalog::pictures;
use crate::{limits::Limited, private_file, shared::Shared};

/// The file with the secret, in the folder of the keys.
const FILE: &str = "whatsapp/door";

const SECRET_LETTERS: usize = 48;

/// The most bytes one event may have. Meta sends up to 3 MB.
const MOST_BYTES: usize = 4 * 1024 * 1024;

/// How many events are read at the same moment. Others wait for their turn.
const AT_ONCE: usize = 16;

/// How long an event may take to come in.
const COMES_WITHIN: Duration = Duration::from_secs(20);

/// The longest question Meta asks before it uses an address.
const MOST_ASKED: usize = 200;

/// How long until a port is tried again that something else holds.
const AGAIN: Duration = Duration::from_secs(10);

struct Door {
    shared: Arc<Shared>,
    /// What the right path comes to. Two of these are compared, so that the time it takes
    /// says nothing about the secret.
    path: [u8; 32],
    room: Semaphore,
}

/// Opens the door next to the machine's own one, on the port after it.
pub(super) fn open(shared: &Arc<Shared>, folder: &Path, listen: SocketAddr) {
    let Some(port) = listen.port().checked_add(1) else {
        tracing::warn!("there is no port for what Meta sends");
        return;
    };
    let secret = match secret(folder) {
        Ok(secret) => secret,
        Err(error) => {
            tracing::warn!(reason = %error, "the secret for Meta's address could not be kept");
            return;
        }
    };
    let path = format!("/{secret}/whatsapp");
    let door = Door {
        shared: shared.clone(),
        path: Sha256::digest(&path).into(),
        room: Semaphore::new(AT_ONCE),
    };
    if shared.whatsapp.door.set((port, path)).is_ok() {
        let listen = SocketAddr::new(listen.ip(), port);
        tokio::spawn(serve(Arc::new(door), listen));
    }
}

/// The secret in the address. It stays the same, because Meta was told of it.
fn secret(folder: &Path) -> std::io::Result<String> {
    let path = folder.join(FILE);
    match std::fs::read_to_string(&path) {
        Ok(known) if known.len() == SECRET_LETTERS => return Ok(known),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let letters = rand::rng().sample_iter(Alphanumeric).take(SECRET_LETTERS);
    let secret: String = letters.map(char::from).collect();
    private_file::write(&path, secret.as_bytes())?;
    Ok(secret)
}

async fn serve(door: Arc<Door>, listen: SocketAddr) {
    let mut told = false;
    let listener = loop {
        match tokio::net::TcpListener::bind(listen).await {
            Ok(listener) => break Limited::new(listener),
            Err(error) if !told => {
                tracing::warn!(?listen, reason = %error, "the door for Meta can't be opened yet");
                told = true;
            }
            Err(_) => {}
        }
        tokio::time::sleep(AGAIN).await;
    };
    tracing::info!(?listen, "the door for Meta is open");
    let router = Router::new().fallback(answer).with_state(door);
    if let Err(error) = axum::serve(listener, router).await {
        tracing::error!(reason = %error, "the door for Meta closed");
    }
}

/// Answers Meta, and everybody else as if nothing were here.
async fn answer(State(door): State<Arc<Door>>, request: Request) -> Response {
    let (asked, body) = request.into_parts();
    let nothing = || StatusCode::NOT_FOUND.into_response();
    if !door.is_right(asked.uri.path()) {
        return match asked.method {
            Method::GET | Method::HEAD => door.picture(asked.uri.path()).await,
            _ => None,
        }
        .unwrap_or_else(nothing);
    }
    match asked.method {
        Method::GET => match challenge(asked.uri.query().unwrap_or_default()) {
            Some(challenge) => {
                let plain = HeaderValue::from_static("text/plain");
                ([(header::CONTENT_TYPE, plain)], challenge).into_response()
            }
            None => nothing(),
        },
        Method::POST => door.take(body).await.into_response(),
        _ => nothing(),
    }
}

/// What Meta wants to read back before it sends anything to an address.
fn challenge(query: &str) -> Option<String> {
    let value = |name: &str| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then_some(value)
        })
    };
    let challenge = value("hub.challenge").filter(|_| value("hub.mode") == Some("subscribe"))?;
    let plain = challenge
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    (plain && (1..=MOST_ASKED).contains(&challenge.len())).then(|| challenge.to_string())
}

impl Door {
    fn is_right(&self, path: &str) -> bool {
        let given: [u8; 32] = Sha256::digest(path).into();
        let differs = given
            .iter()
            .zip(&self.path)
            .fold(0, |d, (a, b)| d | (a ^ b));
        std::hint::black_box(differs) == 0
    }

    /// A picture of a product, which Meta fetches by itself.
    async fn picture(&self, path: &str) -> Option<Response> {
        let picture = pictures::at_door(&self.shared, path).await?;
        let kind = HeaderValue::from_static("image/jpeg");
        Some(([(header::CONTENT_TYPE, kind)], picture).into_response())
    }

    /// Keeps one event, and only then says that it came. Otherwise Meta sends it again.
    async fn take(&self, body: Body) -> StatusCode {
        let Ok(_place) = self.room.acquire().await else {
            return StatusCode::SERVICE_UNAVAILABLE;
        };
        let read = body::to_bytes(body, MOST_BYTES);
        let bytes = match tokio::time::timeout(COMES_WITHIN, read).await {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(_)) => return StatusCode::PAYLOAD_TOO_LARGE,
            Err(_) => return StatusCode::REQUEST_TIMEOUT,
        };
        let db = self.shared.database();
        let Some(db) = db.filter(|_| !self.shared.is_moving()) else {
            return StatusCode::SERVICE_UNAVAILABLE;
        };
        match db.whatsapp_event_came(event(&bytes)).await {
            Ok(_) => {
                self.shared.whatsapp.came.notify_one();
                self.shared.whatsapp.calls.came.notify_one();
                StatusCode::OK
            }
            Err(error) => {
                tracing::warn!(reason = %error.root_cause(), "an event of Meta could not be kept");
                StatusCode::SERVICE_UNAVAILABLE
            }
        }
    }
}

/// An event as the database can keep it. One that isn't JSON is kept as the text it is.
fn event(bytes: &[u8]) -> Value {
    let mut event = serde_json::from_slice(bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(bytes).into_owned()));
    if bytes.contains(&0) || bytes.windows(6).any(|part| part == b"\\u0000") {
        without_nul(&mut event);
    }
    event
}

/// Takes out the one letter that Postgres can't keep.
fn without_nul(value: &mut Value) {
    match value {
        Value::String(text) => text.retain(|letter| letter != '\0'),
        Value::Array(all) => all.iter_mut().for_each(without_nul),
        Value::Object(all) => {
            all.retain(|name, _| !name.contains('\0'));
            all.values_mut().for_each(without_nul);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_metas_question_is_answered() {
        let asked = "hub.mode=subscribe&hub.challenge=1158201444&hub.verify_token=blank";
        assert_eq!(challenge(asked).as_deref(), Some("1158201444"));
        assert!(challenge("hub.challenge=1158201444").is_none());
        assert!(challenge("hub.mode=subscribe&hub.challenge=<script>").is_none());
        assert!(challenge("").is_none());
    }

    #[test]
    fn everything_can_be_kept() {
        assert_eq!(event(br#"{"a":["b\u0000c"]}"#), json!({ "a": ["bc"] }));
        assert_eq!(event(b"no \0event"), json!("no event"));
        let lone = br#"{"a":"\ud800"}"#;
        assert_eq!(event(lone), json!(r#"{"a":"\ud800"}"#));
    }
}
