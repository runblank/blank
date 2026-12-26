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
    pass::Claims,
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
                        return StatusCode::SERVICE_UNAVAILABLE.into_response();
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

struct Line {
    claims: Option<Claims>,
    person: Option<Arc<Person>>,
}
fn status_frame(shared: &Shared, person: Option<&Person>, claims: Option<&Claims>) -> Frame {
    Frame::notice(&Notice::Status(Box::new(shared.status_for(person, claims))))
}
async fn talk(
    mut socket: WebSocket,
    shared: Arc<Shared>,
    claims: Option<Claims>,
    person: Option<Arc<Person>>,
) {
    let mut line = Line { claims, person };
    let mut notices = line.person.as_ref().map(|person| person.notices());
    let mut waking = shared.workspace_watch();
    let (answers, mut answered) = mpsc::unbounded_channel::<Frame>();
    let close = loop {
        let exp = line.claims.as_ref().map(|claims| claims.exp);
        let sub = line.claims.as_ref().map(|claims| claims.sub.clone());
        let person = line.person.clone();
        let waiting = line.person.is_none() && line.claims.is_some();
        let ready_now = waiting && shared.database().is_some();
        let frames = tokio::select! {
            heard = socket.recv() => match heard {
                Some(Ok(WsMessage::Text(text))) => {
                    if let Some(frame) = renew(text.as_str(), &shared, &mut line) {
                        vec![frame]
                    } else {
                        let caller = Caller {
                            person: line.person.clone(),
                            claims: line.claims.clone(),
                        };
                        hear(text.as_str(), &shared, caller, &answers);
                        continue;
                    }
                }
                Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break None,
                Some(Ok(_)) => continue,
            },
            Some(frame) = answered.recv() => vec![frame],
            notice = async { notices.as_mut().unwrap().recv().await }, if notices.is_some() => match notice {
                Ok(notice) => vec![Frame::notice(&notice)],
                Err(RecvError::Lagged(_)) => vec![
                    status_frame(&shared, line.person.as_deref(), line.claims.as_ref()),
                    Frame::notice(&Notice::Changed),
                ],
                Err(RecvError::Closed) => break None,
            },
            _ = async {
                if !ready_now {
                    let _ = waking.changed().await;
                }
            }, if waiting => {
                let Some(claims) = line.claims.clone() else {
                    continue;
                };
                if shared.database().is_none() {
                    vec![status_frame(&shared, None, Some(&claims))]
                } else {
                    let visitor = match crate::door::seat(&shared, claims.clone()).await {
                        Ok(visitor) => visitor,
                        Err(status) if status == StatusCode::FORBIDDEN => break Some(4403),
                        Err(_) => break None,
                    };
                    let Some(db) = visitor.db else {
                        break None;
                    };
                    let login = db.person().to_string();
                    let account = shared::standing_of_claims(&claims);
                    match shared.person_for(&login, Some(account), Some(db)).await {
                        Ok(person) => {
                            notices = Some(person.notices());
                            line.person = Some(person.clone());
                            vec![status_frame(&shared, Some(&person), None)]
                        }
                        Err(_) => break None,
                    }
                }
            }
            code = line_ends(&shared, exp, sub, person) => break Some(code),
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
async fn line_ends(
    shared: &Shared,
    exp: Option<i64>,
    sub: Option<String>,
    person: Option<Arc<Person>>,
) -> u16 {
    let Some(exp) = exp else {
        return std::future::pending().await;
    };
    loop {
        if person.as_ref().is_some_and(|person| person.revoked())
            || sub.as_deref().is_some_and(|sub| shared.machine_denied(sub))
        {
            return 4403;
        }
        if shared::unix_secs() as i64 >= exp {
            return 4401;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}
fn renew(text: &str, shared: &Shared, line: &mut Line) -> Option<Frame> {
    line.claims.as_ref()?;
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
    let current = line.claims.as_ref()?;
    if next.sub != current.sub || next.role != current.role {
        return Some(refused());
    }
    line.claims = Some(next.clone());
    if let Some(person) = &line.person
        && person.set_account(shared::standing_of_claims(&next))
    {
        shared.tell_person(person);
    }
    Some(Frame::answer(id, Ok(serde_json::json!({}))))
}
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
