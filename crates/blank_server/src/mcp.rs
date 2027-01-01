//! Where an AI reaches Blank's tools: an endpoint that speaks the Model Context Protocol
//! and answers every message with plain JSON.

use std::{sync::Arc, time::Instant};

use axum::{
    body::Bytes,
    extract::State,
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use blank_db::Database;
use blank_protocol::Notice;
use serde_json::{Value, json};

use crate::{
    person::Person,
    shared::Shared,
    tools::{self, OpenFor, Said},
    whatsapp::library::{self, Of},
};

/// The path of the endpoint.
pub(crate) const PATH: &str = "/mcp";

/// The versions of the Model Context Protocol the endpoint speaks, newest first.
const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

/// JSON-RPC's own codes for a message that cannot be answered.
const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// What a tool says when the session that calls it works on no turn.
const CLOSED: &str = "No request is under way, so Blank's tools are closed.";

/// What an AI's program is told about Blank's tools before it uses one.
const INSTRUCTIONS: &str = "These are the tools of a Blank workspace: one business's own \
    database, used by people who are not technical. Call guide first: it says how to work \
    here. Nothing you do changes the workspace directly: what you prepare waits on Today \
    until a person approves it.";

/// Answers one message from an AI's program.
pub(crate) async fn answer(
    State(shared): State<Arc<Shared>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    // A browser always says which page a request comes from, and an AI's program never
    // does. A request that says so is a web page reaching for the workspace.
    if headers.contains_key(header::ORIGIN) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let shown = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|shown| shared.opens_tools(shown));
    let Some(shown) = shown else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let message = match serde_json::from_slice::<Value>(&body) {
        Ok(Value::Object(message)) => message,
        Ok(_) => {
            let why = "Blank takes one message at a time.";
            return say(
                StatusCode::BAD_REQUEST,
                refusal(Value::Null, INVALID_REQUEST, why),
            );
        }
        Err(_) => {
            return say(
                StatusCode::BAD_REQUEST,
                refusal(Value::Null, PARSE_ERROR, "That is not JSON."),
            );
        }
    };
    let id = message.get("id").cloned();
    let method = message.get("method").and_then(Value::as_str);
    let (Some(id), Some(method)) = (id, method) else {
        // A notice, or an answer to something Blank never asked. There is nothing to say.
        return StatusCode::ACCEPTED.into_response();
    };
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(hello(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => {
            let open_for = match shared.opened_for(shown) {
                OpenFor::Requests { .. } => OpenFor::Requests {
                    whatsapp: has_whatsapp(&shared, shown).await,
                },
                reading => reading,
            };
            Ok(json!({ "tools": tools::list(open_for) }))
        }
        "tools/call" => call(&shared, shown, &params).await,
        _ => Err((
            METHOD_NOT_FOUND,
            format!("Blank has no method named {method}."),
        )),
    };
    let reply = match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, why)) => refusal(id, code, &why),
    };
    say(StatusCode::OK, reply)
}

/// What an AI's program is told when it says hello: the version to speak, that there are
/// tools, and where to begin.
fn hello(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked
        .filter(|asked| VERSIONS.contains(asked))
        .unwrap_or(VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": {} },
        "serverInfo": { "name": "blank", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

/// A call to one of Blank's tools that is open for its turn until it ends, however it ends.
struct ToolCall<'a> {
    shared: &'a Shared,
    person: &'a Person,
    turn: i64,
}

impl<'a> ToolCall<'a> {
    /// Opens the call for `turn`, if there is one.
    fn begin(shared: &'a Shared, person: &'a Person, turn: Option<i64>) -> Option<ToolCall<'a>> {
        let turn = turn?;
        person.tool_call_begins(shared, turn);
        Some(ToolCall {
            shared,
            person,
            turn,
        })
    }
}

impl Drop for ToolCall<'_> {
    fn drop(&mut self) {
        self.person.tool_call_ends(self.shared, self.turn);
    }
}

/// Runs the tool a call names, and gives what the tool says.
async fn call(shared: &Arc<Shared>, shown: &str, params: &Value) -> Result<Value, (i64, String)> {
    let login = shared.login_of_tools(shown).ok_or((
        INVALID_REQUEST,
        "Blank could not tell whose session this is.".to_string(),
    ))?;
    let person = shared.person_for(&login, None, None).await.map_err(|_| {
        (
            INVALID_REQUEST,
            "Blank could not reach the person's workspace.".to_string(),
        )
    })?;
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let reading = shared.reading_of_tools(shown);
    let chat = shared.chat_of_tools(shown);
    let open_for = shared.opened_for(shown);
    if !tools::has_for(open_for, name) {
        let why = match open_for {
            OpenFor::Requests { .. } => format!("Blank has no tool named {name}."),
            _ => format!("Blank has no tool named {name} for this reading."),
        };
        return Err((INVALID_PARAMS, why));
    }
    let given = match params.get("arguments") {
        Some(given) if !given.is_null() => given.clone(),
        _ => json!({}),
    };
    let started = Instant::now();
    let turn = shared.turn_of_tools(shown);
    // The audit log names the AI by what it is, as the session's own AI.
    let actor = shared
        .actor_of_tools(shown)
        .unwrap_or_else(|| format!("ai:{}", shared.agent()));
    let said = if let Some(info) = &reading {
        match reading_db(shared, &login).await {
            Ok(db) => {
                tools::call(&db, &actor, name, given, shared, &person, None, Some(info)).await
            }
            Err(why) => Said::no(why),
        }
    } else if let Some(chat) = chat {
        match reading_db(shared, &login).await {
            Ok(db) if library::has(name) => {
                library::call(shared, &person, db, Of::Chat(chat), name, given).await
            }
            Ok(db) => tools::call(&db, &actor, name, given, shared, &person, None, None).await,
            Err(why) => Said::no(why),
        }
    } else {
        let _call = ToolCall::begin(shared, &person, turn);
        match begin(shared, &person, turn, name).await {
            Ok(db) => match turn {
                Some(turn) if library::has(name) => {
                    library::call(shared, &person, db, Of::Turn(turn), name, given).await
                }
                _ => tools::call(&db, &actor, name, given, shared, &person, turn, None).await,
            },
            Err(why) => Said::no(why),
        }
    };
    if said.changed {
        // Today has a new row. Every window reads it again.
        shared.recheck_people().await;
        shared.tell(Notice::Changed);
    }
    // What the tool was called with and what it said stay out of the log.
    tracing::info!(
        turn,
        tool = name,
        refused = said.refused,
        ms = started.elapsed().as_millis() as u64,
        "the AI used a tool"
    );
    let mut content = Vec::with_capacity(2);
    if let Some(image) = &said.image {
        content.push(json!({ "type": "image", "data": image, "mimeType": "image/png" }));
    }
    content.push(json!({ "type": "text", "text": said.text }));
    Ok(json!({
        "content": content,
        "isError": said.refused,
    }))
}

/// Whether whoever shows this pass works for a person who has the library of WhatsApp.
async fn has_whatsapp(shared: &Shared, shown: &str) -> bool {
    let Some(login) = shared.login_of_tools(shown) else {
        return false;
    };
    let person = shared.person_for(&login, None, None).await.ok();
    match person.and_then(|person| person.database()) {
        Some(db) => library::opens(&db).await,
        None => false,
    }
}

/// The database a reading's tools work on: the workspace, opened as the person it
/// reads for.
async fn reading_db(shared: &Shared, login: &str) -> Result<Database, &'static str> {
    let root = shared.database().ok_or("The workspace is not open.")?;
    if root.person() == login {
        return Ok(root);
    }
    root.open_person(login)
        .await
        .map_err(|_| "Blank could not reach the workspace.")
}

/// Lets a tool begin. The workspace must be open, and the session must work on a turn that
/// still runs: a turn that was stopped gets nothing more done. The app is told which tool
/// the turn uses.
async fn begin(
    shared: &Shared,
    person: &Person,
    turn: Option<i64>,
    tool: &str,
) -> Result<Database, &'static str> {
    let turn = turn.ok_or(CLOSED)?;
    let db = person.database().ok_or("The workspace is not open.")?;
    match db.set_turn_activity(turn, Some(tool.to_string())).await {
        Ok(Some(now)) => {
            person.keep(now);
            shared.tell_person(person);
            Ok(db)
        }
        // The turn does not run any more.
        Ok(None) => Err(CLOSED),
        Err(error) => {
            tracing::warn!(turn, reason = %format!("{error:#}"), "what a turn is doing could not be kept");
            Err("Blank could not reach the workspace.")
        }
    }
}

/// A message that says why another one could not be answered.
fn refusal(id: Value, code: i64, why: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": why } })
}

/// Sends a message back as JSON.
fn say(status: StatusCode, message: Value) -> Response {
    (
        status,
        [(header::CONTENT_TYPE, "application/json")],
        message.to_string(),
    )
        .into_response()
}
