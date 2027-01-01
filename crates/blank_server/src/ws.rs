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
use tokio::sync::{Notify, Semaphore, broadcast::error::RecvError, mpsc};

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

/// The most bytes one message from the app may have: a mail with 20 MB of attachments,
/// base64 encoded, and the rest of the call around it.
const MOST_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

/// The most calls one line may have being worked out at once.
const MOST_IN_FLIGHT: usize = 64;

/// How many answers may wait to be sent to the app.
const ANSWER_ROOM: usize = 64;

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
    let upgrade = upgrade
        .max_message_size(MOST_MESSAGE_BYTES)
        .max_frame_size(MOST_MESSAGE_BYTES)
        .read_buffer_size(16 * 1024)
        .write_buffer_size(16 * 1024);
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
    let (answers, mut answered) = mpsc::channel::<Frame>(ANSWER_ROOM);
    let in_flight = Arc::new(Semaphore::new(MOST_IN_FLIGHT));
    let freed = Arc::new(Notify::new());
    let close = loop {
        let exp = line.claims.as_ref().map(|claims| claims.exp);
        let person = line.person.clone();
        let here = line.person.clone();
        let waiting = line.person.is_none() && line.claims.is_some();
        let ready_now = waiting && shared.database().is_some();
        let room = in_flight.available_permits() > 0;
        let frames = tokio::select! {
            heard = heard_from(&mut socket, here.as_deref()), if room => match heard {
                Some(Ok(WsMessage::Text(text))) => {
                    if let Some(frame) = renew(text.as_str(), &shared, &mut line) {
                        vec![frame]
                    } else {
                        let caller = Caller {
                            person: line.person.clone(),
                            claims: line.claims.clone(),
                        };
                        hear(
                            text.as_str(),
                            &shared,
                            caller,
                            &answers,
                            &in_flight,
                            &freed,
                        );
                        continue;
                    }
                }
                Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break None,
                Some(Ok(_)) => continue,
            },
            _ = freed.notified(), if !room => vec![],
            _ = async { here.as_ref().unwrap().asked_for_sign().await }, if here.is_some() => {
                // The app answers this by itself.
                if socket.send(WsMessage::Ping(Vec::new().into())).await.is_err() {
                    return;
                }
                continue;
            }
            Some(frame) = answered.recv() => vec![frame],
            notice = async { notices.as_mut().unwrap().recv().await }, if notices.is_some() => match notice {
                Ok(notice) => vec![Frame::notice(&notice)],
                Err(RecvError::Lagged(_)) => {
                    let person = line.person.as_deref();
                    let mut frames = vec![
                        status_frame(&shared, person, line.claims.as_ref()),
                        Frame::notice(&Notice::Changed),
                    ];
                    let whatsapp = crate::whatsapp::missed(person).await;
                    frames.extend(whatsapp.as_ref().map(Frame::notice));
                    frames
                }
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
            code = line_ends(exp, person) => break Some(code),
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
/// The next thing the app says, which also shows that the person is there.
async fn heard_from(
    socket: &mut WebSocket,
    person: Option<&Person>,
) -> Option<Result<WsMessage, axum::Error>> {
    let heard = socket.recv().await;
    if let (Some(Ok(_)), Some(person)) = (&heard, person) {
        person.note_heard();
    }
    heard
}
async fn line_ends(exp: Option<i64>, person: Option<Arc<Person>>) -> u16 {
    let Some(exp) = exp else {
        return std::future::pending().await;
    };
    loop {
        if person.as_ref().is_some_and(|person| person.revoked()) {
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
    if next.sub != current.sub || next.role != current.role || next.iat < current.iat {
        return Some(refused());
    }
    if line.person.as_ref().is_some_and(|person| person.revoked()) {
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

/// Works out one call beside the line, so that a slow one keeps no other waiting.
fn hear(
    text: &str,
    shared: &Arc<Shared>,
    caller: Caller,
    answers: &mpsc::Sender<Frame>,
    in_flight: &Arc<Semaphore>,
    freed: &Arc<Notify>,
) {
    let call = Frame::from_text(text).ok().and_then(Frame::into_message);
    let Some(Message::Call { id, method, params }) = call else {
        tracing::warn!("the app sent something that is not a call");
        return;
    };
    let Ok(permit) = in_flight.clone().try_acquire_owned() else {
        tracing::warn!("a call arrived with no room on its line");
        return;
    };
    let shared = shared.clone();
    let answers = answers.clone();
    let freed = freed.clone();
    tokio::spawn(async move {
        let result = calls::answer(&shared, caller, &method, params).await;
        drop(permit);
        freed.notify_one();
        // The app may have left while this was worked out.
        let _ = answers.send(Frame::answer(id, result)).await;
    });
}
