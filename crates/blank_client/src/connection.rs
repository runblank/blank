//! A connection to a Blank server.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
};

use anyhow::Context;
use blank_protocol::{Failure, Frame, Message, Method, Notice, ws_path_and_query};
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{
        Error as WsError, Message as WsMessage,
        client::IntoClientRequest,
        handshake::client::Request,
        http::{
            HeaderValue, StatusCode, Uri,
            header::{AUTHORIZATION, COOKIE},
        },
        protocol::WebSocketConfig,
    },
};

/// How long connecting may take.
const CONNECT_WAIT: Duration = Duration::from_secs(10);

/// The largest message or frame the socket accepts, so that a big answer fits in one.
const MOST_MESSAGE: usize = 32 << 20;

/// The socket settings that let a 32 MB answer through in one message.
pub(crate) fn socket_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(MOST_MESSAGE))
        .max_frame_size(Some(MOST_MESSAGE))
}

/// The WebSocket address for a machine's address. Only `https`, and plain `http` on
/// `127.0.0.1`, are accepted.
pub(crate) fn websocket_address(address: &str) -> Option<String> {
    let uri: Uri = address.parse().ok()?;
    let authority = uri.authority()?.as_str();
    if authority.contains('@') {
        return None;
    }
    let bare = matches!(
        uri.path_and_query().map(|path| path.as_str()),
        None | Some("/")
    );
    if !bare {
        return None;
    }
    let path = ws_path_and_query();
    match uri.scheme_str() {
        Some("https") => Some(format!("wss://{authority}{path}")),
        Some("http") if uri.host() == Some("127.0.0.1") && uri.port_u16().is_some() => {
            Some(format!("ws://{authority}{path}"))
        }
        _ => None,
    }
}

/// The request to open a connection to `address`, showing `pass` and `cookie` when there
/// is one.
pub(crate) fn request(address: &str, pass: &str, cookie: Option<&str>) -> anyhow::Result<Request> {
    let mut request = address
        .into_client_request()
        .context("address the Blank server")?;
    let bearer = HeaderValue::from_str(&format!("Bearer {pass}"))
        .context("write the secret into the request")?;
    request.headers_mut().insert(AUTHORIZATION, bearer);
    if let Some(cookie) = cookie {
        let value = HeaderValue::from_str(cookie).context("write the cookie into the request")?;
        request.headers_mut().insert(COOKIE, value);
    }
    Ok(request)
}

/// What a call ends with when the connection closes before its answer arrives.
const CLOSED: &str = "The connection to the Blank server is closed.";

/// What a call is answered with.
pub(crate) type Answer = Result<Value, Failure>;

/// What the server says unasked, in the order it says it. It ends when the connection closes.
pub type Notices = mpsc::UnboundedReceiver<Notice>;

/// A call on its way to the server.
pub(crate) struct Asked {
    pub(crate) id: u64,
    pub(crate) frame: Frame,
    pub(crate) answer: oneshot::Sender<Answer>,
}

/// The channels one connection speaks through, before it has a socket.
pub(crate) struct Pipe {
    pub(crate) connection: Connection,
    pub(crate) asked: mpsc::UnboundedReceiver<Asked>,
    pub(crate) tell: mpsc::UnboundedSender<Notice>,
    pub(crate) notices: Notices,
}

/// Makes the channels of one connection, with no socket yet.
pub(crate) fn pipe() -> Pipe {
    let (calls, asked) = mpsc::unbounded_channel();
    let (tell, notices) = mpsc::unbounded_channel();
    Pipe {
        connection: Connection {
            calls,
            next_id: Arc::new(AtomicU64::new(1)),
        },
        asked,
        tell,
        notices,
    }
}

/// How often an open line pings and how long silence may last.
pub(crate) struct KeepAlive {
    pub(crate) ping_after: Duration,
    pub(crate) dead_after: Duration,
    pub(crate) look_every: Duration,
}

/// Why a talked socket ended.
pub(crate) enum TalkEnd {
    Closed,
    PassEnded,
}

/// A connection to a Blank server. Cheap to clone. It closes when the last clone is
/// dropped.
#[derive(Clone)]
pub struct Connection {
    calls: mpsc::UnboundedSender<Asked>,
    next_id: Arc<AtomicU64>,
}

impl Connection {
    /// Connects to the server on this computer that listens on `port`, and shows it
    /// `secret`. Blocks until the server lets the app in or turns it away. Also gives what
    /// the server says unasked, which ends when the connection closes.
    pub fn open(port: u16, secret: &str) -> anyhow::Result<(Connection, Notices)> {
        let address = websocket_address(&format!("http://127.0.0.1:{port}"))
            .context("address the Blank server")?;
        let request = request(&address, secret, None)?;

        let Pipe {
            connection,
            asked,
            tell,
            notices,
        } = pipe();
        let (connected, connecting) = std::sync::mpsc::channel();
        // The connection lives on a thread of its own, so that the app needs no runtime.
        std::thread::Builder::new()
            .name("blank-connection".to_string())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let error =
                            anyhow::Error::new(error).context("start the connection's runtime");
                        connected.send(Err(error)).ok();
                        return;
                    }
                };
                runtime.block_on(async move {
                    let socket = match connect_async_with_config(
                        request,
                        Some(socket_config()),
                        false,
                    )
                    .await
                    {
                        Ok((socket, _)) => socket,
                        Err(error) => {
                            connected.send(Err(turned_away(error))).ok();
                            return;
                        }
                    };
                    connected.send(Ok(())).ok();
                    talk(socket, asked, tell, None, None).await;
                });
            })
            .context("start the connection's thread")?;
        connecting
            .recv_timeout(CONNECT_WAIT)
            .context("The Blank server did not answer in time.")??;
        Ok((connection, notices))
    }

    /// Makes a call and gives its answer. The call is sent at once; the future, which can
    /// be awaited on any executor, waits for the answer.
    pub fn call<M: Method>(
        &self,
        params: M::Params,
    ) -> impl Future<Output = anyhow::Result<M::Answer>> + Send + 'static {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let sent = Frame::call::<M>(id, &params)
            .map_err(anyhow::Error::from)
            .and_then(|frame| {
                let (answer, answered) = oneshot::channel();
                self.calls
                    .send(Asked { id, frame, answer })
                    .map_err(|_| anyhow::anyhow!(CLOSED))?;
                Ok(answered)
            });
        async move {
            let answer = sent?.await.map_err(|_| anyhow::anyhow!(CLOSED))??;
            Ok(serde_json::from_value(answer)?)
        }
    }
}

/// The HTTP status the server answered with when it turned a connection away.
pub(crate) fn status_of(error: &WsError) -> Option<StatusCode> {
    match error {
        WsError::Http(response) => Some(response.status()),
        _ => None,
    }
}

/// Says why the server did not let the app in.
fn turned_away(error: WsError) -> anyhow::Error {
    match status_of(&error) {
        Some(StatusCode::UPGRADE_REQUIRED) => {
            anyhow::anyhow!(
                "This copy of Blank and its server speak different versions of the Blank protocol."
            )
        }
        Some(status) => {
            anyhow::anyhow!("The Blank server turned the app away ({status}).")
        }
        None => anyhow::Error::new(error).context("connect to the Blank server"),
    }
}

/// Sends the app's calls and hands out the server's answers and notices, until either side
/// leaves, `stop` is asked, or `keep` hears nothing for too long.
pub(crate) async fn talk(
    mut socket: WebSocketStream<MaybeTlsStream<TcpStream>>,
    mut asked: mpsc::UnboundedReceiver<Asked>,
    notices: mpsc::UnboundedSender<Notice>,
    mut stop: Option<oneshot::Receiver<()>>,
    keep: Option<KeepAlive>,
) -> TalkEnd {
    // The calls that wait for their answer.
    let mut waiting: HashMap<u64, oneshot::Sender<Answer>> = HashMap::new();
    let mut last_heard = SystemTime::now();
    let mut last_ping = last_heard;
    let mut ended = TalkEnd::Closed;
    loop {
        if let Some(keep) = &keep {
            let now = SystemTime::now();
            let heard = now.duration_since(last_heard).unwrap_or_default();
            if heard >= keep.dead_after {
                break;
            }
        }
        let look = match &keep {
            Some(keep) => {
                let now = SystemTime::now();
                let heard = now.duration_since(last_heard).unwrap_or_default();
                let pinged = now.duration_since(last_ping).unwrap_or_default();
                keep.dead_after
                    .saturating_sub(heard)
                    .min(keep.ping_after.saturating_sub(pinged))
                    .min(keep.look_every)
                    .max(Duration::from_millis(1))
            }
            None => Duration::from_secs(3600),
        };
        tokio::select! {
            _ = async {
                match &mut stop {
                    Some(stop) => { let _ = stop.await; }
                    None => std::future::pending::<()>().await,
                }
            } => break,
            _ = async {
                if keep.is_some() {
                    tokio::time::sleep(look).await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {
                if let Some(keep) = &keep {
                    let now = SystemTime::now();
                    let heard = now.duration_since(last_heard).unwrap_or_default();
                    if heard >= keep.dead_after {
                        break;
                    }
                    let pinged = now.duration_since(last_ping).unwrap_or_default();
                    if pinged >= keep.ping_after {
                        last_ping = now;
                        if socket.send(WsMessage::Ping(Vec::new().into())).await.is_err() {
                            break;
                        }
                    }
                }
                continue;
            }
            call = asked.recv() => {
                // Every `Connection` is dropped: nobody is left to ask.
                let Some(Asked { id, frame, answer }) = call else {
                    break;
                };
                waiting.insert(id, answer);
                if socket.send(WsMessage::Text(frame.to_text().into())).await.is_err() {
                    break;
                }
            }
            heard = socket.next() => match heard {
                Some(Ok(message)) => {
                    let now = SystemTime::now();
                    last_heard = now;
                    last_ping = now;
                    match message {
                        WsMessage::Text(text) => {
                            match Frame::from_text(text.as_str()).ok().and_then(Frame::into_message) {
                                Some(Message::Answer { id, result }) => {
                                    // Whoever asked may have stopped waiting.
                                    if let Some(answer) = waiting.remove(&id) {
                                        answer.send(result).ok();
                                    }
                                }
                                Some(Message::Notice { method, params }) => {
                                    // A notice only a newer server knows is passed over.
                                    if let Some(notice) = Notice::read(&method, params) {
                                        notices.send(notice).ok();
                                    }
                                }
                                _ => tracing::warn!("the Blank server sent something this app does not understand"),
                            }
                        }
                        WsMessage::Close(frame) => {
                            if frame.is_some_and(|frame| u16::from(frame.code) == 4401) {
                                ended = TalkEnd::PassEnded;
                            }
                            break;
                        }
                        // The socket answers pings itself.
                        _ => {}
                    }
                }
                Some(Err(_)) | None => break,
            },
        }
    }
    // Dropping `waiting` and `notices` tells whoever still waits that the connection closed.
    socket.close(None).await.ok();
    ended
}
