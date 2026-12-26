//! The connection the app makes to the server.

use std::{sync::Arc, time::Duration};

use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{CloseFrame, Message as WsMessage, WebSocket},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use blank_protocol::{
    Failure, Frame, Message, Method, Notice, PROTOCOL_VERSION, Renew, call, code,
};
use serde::Deserialize;
use tokio::sync::{broadcast::error::RecvError, mpsc};

use crate::{
    calls,
    pass::{Claims, Role},
    person::Person,
    shared::{self, Caller, Shared},
};

/// What the app says in the address it connects to.
#[derive(Deserialize)]
pub(crate) struct Asked {
    /// The version of the protocol it speaks.
    protocol: Option<u32>,
}

/// Lets the app in when it shows the secret and speaks this version of the protocol.
pub(crate) async fn upgrade(
    State(shared): State<Arc<Shared>>,
    Query(asked): Query<Asked>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Response {
    // A browser always says which page a request comes from, and the app never does. A
    // request that says so is a web page reaching for the workspace.
    if headers.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let shown = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    if shared.on_machine() {
        let visitor = match crate::door::let_in(&shared, &headers).await {
            Ok(visitor) => visitor,
            Err(status) => return status.into_response(),
        };
        if asked.protocol != Some(PROTOCOL_VERSION) {
            return speaks_another().into_response();
        }
        let claims = visitor.claims;
        let person = match visitor.db {
            Some(db) => {
                let login = db.person().to_string();
                let account = shared::standing_of_claims(&claims);
                match shared.person_for(&login, Some(account), Some(db)).await {
                    Ok(person) => Some(person),
                    Err(error) => {
                        tracing::warn!(reason = %format!("{error:#}"), "a person's part could not be made");
                        return StatusCode::FORBIDDEN.into_response();
                    }
                }
            }
            None => {
                shared.machine_signed_in(&claims);
                None
            }
        };
        return upgrade.on_upgrade(move |socket| talk(socket, shared, Some(claims), person));
    }
    if !shown.is_some_and(|shown| shared.lets_in(shown)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if asked.protocol != Some(PROTOCOL_VERSION) {
        return speaks_another().into_response();
    }
    let person = Some(shared.local.clone());
    upgrade.on_upgrade(move |socket| talk(socket, shared, None, person))
}

/// The refusal for an app that speaks another version of the protocol.
fn speaks_another() -> (StatusCode, String) {
    let speaks = format!("This server speaks version {PROTOCOL_VERSION} of the Blank protocol.");
    (StatusCode::UPGRADE_REQUIRED, speaks)
}

/// A line open on a machine: the account it belongs to and when its pass ends.
struct Line {
    sub: String,
    exp: i64,
}

/// Account, calls and notices for one line.
async fn talk(
    mut socket: WebSocket,
    shared: Arc<Shared>,
    claims: Option<Claims>,
    person: Option<Arc<Person>>,
) {
    let caller = Caller {
        person: person.clone(),
        claims: claims.clone(),
    };
    let mut line = claims.map(|claims| Line {
        sub: claims.sub,
        exp: claims.exp,
    });
    let mut notices = match &person {
        Some(person) => person.notices(),
        None => shared.notices(),
    };
    // Calls are worked on side by side. Each answer comes back here to be sent.
    let (answers, mut answered) = mpsc::unbounded_channel::<Frame>();
    let close = loop {
        let frames = tokio::select! {
            heard = socket.recv() => match heard {
                Some(Ok(WsMessage::Text(text))) => {
                    if let Some(frame) = line
                        .as_mut()
                        .and_then(|line| renew(text.as_str(), &shared, line))
                    {
                        vec![frame]
                    } else {
                        hear(text.as_str(), &shared, caller.clone(), &answers);
                        continue;
                    }
                }
                Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break None,
                // The socket answers pings itself, and the app sends nothing else.
                Some(Ok(_)) => continue,
            },
            Some(frame) = answered.recv() => vec![frame],
            notice = notices.recv() => match notice {
                Ok(notice) => vec![Frame::notice(&notice)],
                // The app fell behind and missed some. It is told where the server stands
                // and to read everything again.
                Err(RecvError::Lagged(_)) => vec![
                    Frame::notice(&Notice::Status(Box::new(shared.status()))),
                    Frame::notice(&Notice::Changed),
                ],
                Err(RecvError::Closed) => break None,
            },
            ending = line_ends(
                shared.clone(),
                line.as_ref().map(|line| (line.exp, line.sub.clone())),
            ) => break Some(match ending {
                Ending::Expired => 4401,
                Ending::Refused => 4403,
            }),
        };
        for frame in frames {
            if socket
                .send(WsMessage::Text(frame.to_text().into()))
                .await
                .is_err()
            {
                return;
            }
        }
    };
    if let Some(code) = close {
        let frame = WsMessage::Close(Some(CloseFrame {
            code,
            reason: "".into(),
        }));
        let _ = socket.send(frame).await;
    }
}

/// Why a machine's line has to close.
enum Ending {
    Expired,
    Refused,
}

/// Waits until a machine's line passes its end or its account is turned away. It judges by
/// the wall clock, and looks again at least once a second.
async fn line_ends(shared: Arc<Shared>, line: Option<(i64, String)>) -> Ending {
    let Some((exp, sub)) = line else {
        return std::future::pending().await;
    };
    loop {
        if shared.machine_denied(&sub) {
            return Ending::Refused;
        }
        if shared::unix_secs() as i64 >= exp {
            return Ending::Expired;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Answers a renew call on a machine's line, or `None` when the text is another call.
fn renew(text: &str, shared: &Shared, line: &mut Line) -> Option<Frame> {
    let Message::Call { id, method, params } = Frame::from_text(text).ok()?.into_message()? else {
        return None;
    };
    if method != call::Renew::NAME {
        return None;
    }
    let refused = || {
        Frame::answer(
            id,
            Err(Failure::new(code::FAILED, "The new pass was refused.")),
        )
    };
    let Ok(asked) = serde_json::from_value::<Renew>(params) else {
        return Some(Frame::answer(
            id,
            Err(Failure::new(
                code::INVALID_PARAMS,
                "The renew call needs a pass.",
            )),
        ));
    };
    let now = shared::unix_secs() as i64;
    let Some(next) = shared.machine_pass(&asked.pass, now) else {
        return Some(refused());
    };
    if next.sub != line.sub || next.role != Role::Admin {
        return Some(refused());
    }
    line.exp = next.exp;
    shared.machine_signed_in(&next);
    Some(Frame::answer(id, Ok(serde_json::json!({}))))
}

/// Works on one message from the app, and has the answer sent when it is a call.
fn hear(text: &str, shared: &Arc<Shared>, caller: Caller, answers: &mpsc::UnboundedSender<Frame>) {
    let call = Frame::from_text(text).ok().and_then(Frame::into_message);
    let Some(Message::Call { id, method, params }) = call else {
        tracing::warn!("the app sent something that is not a call");
        return;
    };
    let shared = shared.clone();
    let answers = answers.clone();
    tokio::spawn(async move {
        let result = calls::answer(&shared, caller, &method, params).await;
        // The app may have left while this was worked out.
        let _ = answers.send(Frame::answer(id, result));
    });
}
