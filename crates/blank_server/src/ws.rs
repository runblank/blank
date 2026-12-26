//! The connection the app makes to the server.

use std::sync::Arc;

use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{Message as WsMessage, WebSocket},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use blank_db::{Account, OwnerClaim};
use blank_protocol::{Frame, Message, Notice, PROTOCOL_VERSION};
use serde::Deserialize;
use tokio::sync::{broadcast::error::RecvError, mpsc};

use crate::{
    calls,
    pass::Role,
    shared::{self, Shared},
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
        let Some(shown) = shown else {
            return StatusCode::UNAUTHORIZED.into_response();
        };
        let now = shared::unix_secs() as i64;
        let Some(claims) = shared.machine_pass(shown, now) else {
            return StatusCode::UNAUTHORIZED.into_response();
        };
        if claims.role != Role::Admin || shared.machine_denied(&claims.sub) {
            return StatusCode::FORBIDDEN.into_response();
        }
        let account = Account {
            id: claims.sub.clone(),
            email: Some(claims.email.clone()),
            name: claims.name.clone(),
        };
        let open = shared.database();
        if let Some(db) = &open {
            match db.claim_owner(account.clone()).await {
                Ok(OwnerClaim::Claimed(_) | OwnerClaim::Updated(_)) => {}
                Ok(OwnerClaim::OtherOwner { .. }) => {
                    tracing::warn!(
                        "a person was turned away because the workspace belongs to another account"
                    );
                    return StatusCode::FORBIDDEN.into_response();
                }
                Err(error) => {
                    tracing::error!(
                        reason = %format!("{error:#}"),
                        "the workspace owner could not be claimed"
                    );
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                }
            }
        }
        if asked.protocol != Some(PROTOCOL_VERSION) {
            return speaks_another().into_response();
        }
        if open.is_none() {
            shared.machine_remember(account);
        }
        shared.machine_signed_in(&claims);
        return upgrade.on_upgrade(move |socket| talk(socket, shared, Some(claims)));
    }
    if !shown.is_some_and(|shown| shared.lets_in(shown)) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if asked.protocol != Some(PROTOCOL_VERSION) {
        return speaks_another().into_response();
    }
    upgrade.on_upgrade(move |socket| talk(socket, shared, None))
}

/// The refusal for an app that speaks another version of the protocol.
fn speaks_another() -> (StatusCode, String) {
    let speaks = format!("This server speaks version {PROTOCOL_VERSION} of the Blank protocol.");
    (StatusCode::UPGRADE_REQUIRED, speaks)
}

/// Talks to the app until it leaves: answers its calls and passes on what the server says
/// unasked.
async fn talk(mut socket: WebSocket, shared: Arc<Shared>, _claims: Option<crate::pass::Claims>) {
    let mut notices = shared.notices();
    // Calls are worked on side by side. Each answer comes back here to be sent.
    let (answers, mut answered) = mpsc::unbounded_channel::<Frame>();
    loop {
        let frames = tokio::select! {
            heard = socket.recv() => match heard {
                Some(Ok(WsMessage::Text(text))) => {
                    hear(text.as_str(), &shared, &answers);
                    continue;
                }
                Some(Ok(WsMessage::Close(_))) | Some(Err(_)) | None => break,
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
                Err(RecvError::Closed) => break,
            },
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
    }
}

/// Works on one message from the app, and has the answer sent when it is a call.
fn hear(text: &str, shared: &Arc<Shared>, answers: &mpsc::UnboundedSender<Frame>) {
    let call = Frame::from_text(text).ok().and_then(Frame::into_message);
    let Some(Message::Call { id, method, params }) = call else {
        tracing::warn!("the app sent something that is not a call");
        return;
    };
    let shared = shared.clone();
    let answers = answers.clone();
    tokio::spawn(async move {
        let result = calls::answer(&shared, &method, params).await;
        // The app may have left while this was worked out.
        let _ = answers.send(Frame::answer(id, result));
    });
}
