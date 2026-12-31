//! One message, as JSON-RPC 2.0 writes it.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Method, Notice};

/// The only version of JSON-RPC there is to speak.
const JSON_RPC: &str = "2.0";

/// Why a call was not answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    /// One of the numbers in [`code`].
    pub code: i64,
    /// What went wrong, in words.
    pub message: String,
}

impl Failure {
    pub fn new(code: i64, message: impl Into<String>) -> Failure {
        Failure {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

/// The numbers a [`Failure`] carries.
pub mod code {
    /// The message was not a call.
    pub const INVALID_REQUEST: i64 = -32600;
    /// The server knows no call by that name.
    pub const UNKNOWN_METHOD: i64 = -32601;
    /// What the call was asked with could not be read.
    pub const INVALID_PARAMS: i64 = -32602;
    /// The server could not do what was asked.
    pub const FAILED: i64 = -32603;
    /// The workspace is not open.
    pub const NOT_OPEN: i64 = -32000;
    /// Nobody is signed in.
    pub const NOT_SIGNED_IN: i64 = -32001;
    /// Only the owner can do this.
    pub const NOT_YOURS: i64 = -32002;
    /// The email may have been sent, and the app must ask before trying again.
    pub const MAYBE_SENT: i64 = -32003;
}

/// One message on the wire.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    params: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<Failure>,
}

/// What a frame says.
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// The app asks. The answer carries the same `id`.
    Call {
        id: u64,
        method: String,
        params: Value,
    },
    /// The server answers the call with that `id`.
    Answer {
        id: u64,
        result: Result<Value, Failure>,
    },
    /// The server says something without being asked.
    Notice { method: String, params: Value },
}

impl Frame {
    fn empty() -> Frame {
        Frame {
            jsonrpc: JSON_RPC.to_string(),
            id: None,
            method: None,
            params: None,
            result: None,
            error: None,
        }
    }

    /// A call of `M`.
    pub fn call<M: Method>(id: u64, params: &M::Params) -> serde_json::Result<Frame> {
        Ok(Frame {
            id: Some(id),
            method: Some(M::NAME.to_string()),
            params: Some(serde_json::to_value(params)?),
            ..Frame::empty()
        })
    }

    /// The answer to the call with that `id`.
    pub fn answer(id: u64, result: Result<Value, Failure>) -> Frame {
        match result {
            Ok(result) => Frame {
                id: Some(id),
                result: Some(result),
                ..Frame::empty()
            },
            Err(failure) => Frame {
                id: Some(id),
                error: Some(failure),
                ..Frame::empty()
            },
        }
    }

    /// A notice.
    pub fn notice(notice: &Notice) -> Frame {
        Frame {
            method: Some(notice.name().to_string()),
            params: notice.params(),
            ..Frame::empty()
        }
    }

    /// Reads a frame from the text of one WebSocket message.
    pub fn from_text(text: &str) -> serde_json::Result<Frame> {
        serde_json::from_str(text)
    }

    /// Writes the frame as the text of one WebSocket message.
    pub fn to_text(&self) -> String {
        serde_json::to_string(self).expect("a frame is always written as JSON")
    }

    /// What the frame says. `None` when it is neither a call, an answer nor a notice.
    pub fn into_message(self) -> Option<Message> {
        match (self.id, self.method) {
            (Some(id), Some(method)) => Some(Message::Call {
                id,
                method,
                params: self.params.unwrap_or_else(nothing),
            }),
            (None, Some(method)) => Some(Message::Notice {
                method,
                params: self.params.unwrap_or_else(nothing),
            }),
            (Some(id), None) => Some(Message::Answer {
                id,
                result: match self.error {
                    Some(failure) => Err(failure),
                    None => Ok(self.result.unwrap_or(Value::Null)),
                },
            }),
            (None, None) => None,
        }
    }
}

/// What a call or a notice carries when it leaves `params` out.
fn nothing() -> Value {
    Value::Object(Map::new())
}

#[cfg(test)]
mod tests {
    use blank_core::{AiSetup, SheetRef};
    use serde_json::json;

    use super::*;
    use crate::{AccountStanding, Ask, ContextItem, RowsOf, Status, WorkspacePhase, call};

    fn written(frame: &Frame) -> Value {
        serde_json::from_str(&frame.to_text()).unwrap()
    }

    fn read(frame: &Frame) -> Option<Message> {
        Frame::from_text(&frame.to_text()).unwrap().into_message()
    }

    #[test]
    fn frames_keep_their_shape_on_the_wire() {
        let asked = RowsOf {
            list: "leads".to_string(),
            scope: None,
            limit: 500,
            offset: 0,
            sort: None,
            search: None,
            filters: Vec::new(),
        };
        let params = json!({"list": "leads", "scope": null, "limit": 500, "offset": 0, "sort": null, "search": null, "filters": []});
        let call = Frame::call::<call::Rows>(7, &asked).unwrap();
        assert_eq!(
            written(&call),
            json!({"jsonrpc": "2.0", "id": 7, "method": "rows", "params": params.clone()})
        );
        assert_eq!(
            read(&call),
            Some(Message::Call {
                id: 7,
                method: "rows".to_string(),
                params,
            })
        );

        let answer = Frame::answer(7, Ok(json!({"done": true})));
        assert_eq!(
            written(&answer),
            json!({"jsonrpc": "2.0", "id": 7, "result": {"done": true}})
        );
        assert_eq!(
            read(&answer),
            Some(Message::Answer {
                id: 7,
                result: Ok(json!({"done": true})),
            })
        );

        let failure = Failure::new(code::NOT_OPEN, "The workspace is not open.");
        let refused = Frame::answer(8, Err(failure.clone()));
        assert_eq!(
            written(&refused),
            json!({"jsonrpc": "2.0", "id": 8, "error": {"code": -32000, "message": "The workspace is not open."}})
        );
        assert_eq!(
            read(&refused),
            Some(Message::Answer {
                id: 8,
                result: Err(failure),
            })
        );

        let failed = Notice::Status(Box::new(Status {
            workspace: WorkspacePhase::Failed {
                reason: "no room".to_string(),
            },
            turns: Vec::new(),
            ai: None,
            ais: Vec::new(),
            chosen: None,
            picked: false,
            setup: AiSetup::default(),
            ai_allowed: true,
            admin: true,
            account: Box::new(AccountStanding::NotAsked),
            copy_problem: None,
        }));
        let notice = Frame::notice(&failed);
        assert_eq!(
            written(&notice),
            json!({"jsonrpc": "2.0", "method": "status", "params": {"workspace": {"phase": "failed", "reason": "no room"}, "turns": [], "setup": {"can_install": false, "can_sign_in": false}, "ai_allowed": true, "admin": true, "account": {"state": "not_asked"}}})
        );
        let Some(Message::Notice { method, params }) = read(&notice) else {
            panic!("a notice reads as a notice");
        };
        assert_eq!(Notice::read(&method, params), Some(failed));
        assert_eq!(
            written(&Frame::notice(&Notice::Changed)),
            json!({"jsonrpc": "2.0", "method": "changed"})
        );

        // A call that is asked with nothing may leave `params` out, and a notice this
        // version does not know is passed over.
        let bare = Frame::from_text(r#"{"jsonrpc":"2.0","id":1,"method":"status"}"#).unwrap();
        assert_eq!(
            bare.into_message(),
            Some(Message::Call {
                id: 1,
                method: "status".to_string(),
                params: json!({}),
            })
        );
        assert_eq!(Notice::read("later", json!({})), None);

        // A status that says nothing about the AI is still readable: Blank is still looking.
        assert_eq!(
            Notice::read(
                "status",
                json!({"workspace": {"phase": "open"}, "turns": []})
            ),
            Some(Notice::Status(Box::new(Status {
                workspace: WorkspacePhase::Open,
                turns: Vec::new(),
                ai: None,
                ais: Vec::new(),
                chosen: None,
                picked: false,
                setup: AiSetup::default(),
                ai_allowed: true,
                admin: true,
                account: Box::new(AccountStanding::NotAsked),
                copy_problem: None,
            })))
        );

        // What a person asks, with what they were looking at.
        let ask = Ask {
            request: "request-0001".to_string(),
            text: "Add a due date".to_string(),
            context: vec![
                ContextItem::List {
                    list: "jobs".to_string(),
                    scope: None,
                },
                ContextItem::Sheet {
                    at: SheetRef {
                        kind: "customer".to_string(),
                        key: "7".to_string(),
                    },
                },
            ],
            thread: None,
            spoken: true,
        };
        let said = Frame::call::<call::Say>(9, &ask).unwrap();
        assert_eq!(
            written(&said),
            json!({"jsonrpc": "2.0", "id": 9, "method": "say", "params": {
                "request": "request-0001",
                "text": "Add a due date",
                "context": [
                    {"kind": "list", "list": "jobs", "scope": null},
                    {"kind": "sheet", "at": {"kind": "customer", "key": "7"}},
                ],
                "thread": null,
                "spoken": true,
            }})
        );
        let read: Ask =
            serde_json::from_value(json!({"request": "request-0002", "text": "Hello"})).unwrap();
        assert!(read.context.is_empty() && read.thread.is_none() && !read.spoken);
    }
}
