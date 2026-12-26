//! Runs a request on Codex: starts `codex app-server`, keeps one conversation, and tells
//! the session how each turn goes.

use std::{
    future::Future,
    time::{Duration, Instant},
};

use blank_core::TurnFailure;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{
    claude::prompt_text,
    codex::find_program,
    codex_wire::{CodexWire, Listener, WireError},
    session::{Command as Job, Ending, Event, How, Session, Start, TurnInput, Wires},
};

const WAIT: Duration = Duration::from_secs(60);
const INTERRUPT_WAIT: Duration = Duration::from_secs(5);
/// How far apart the program's signs of life are told to the session.
const LIFE_WAIT: Duration = Duration::from_secs(1);
const NOT_INSTALLED: &str = "Codex is not installed on this computer.";
const NOT_STARTED: &str = "Codex could not be started.";
const DID_NOT_START: &str = "Codex did not start.";
const NOT_SIGNED_IN: &str = "Codex is not signed in on this computer.";
const NO_ANSWER: &str = "Codex did not answer.";
const STOPPED: &str = "Codex stopped before it finished.";
const COULD_NOT_DO: &str = "Codex could not do this.";

struct Relay(mpsc::UnboundedSender<(String, Value)>);

impl Listener for Relay {
    fn notified(&mut self, method: &str, params: Value) {
        let _ = self.0.send((method.to_string(), params));
    }

    fn asked(&mut self, method: &str, params: Value) -> Option<Value> {
        approval_answer(method, &params)
    }
}

/// How Blank answers a request from Codex that waits for a person: it never runs Codex's
/// own tools, but a tool of Blank's own server may run, and questions are cancelled.
fn approval_answer(method: &str, params: &Value) -> Option<Value> {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            Some(json!({"decision": "decline"}))
        }
        "item/permissions/requestApproval" => Some(json!({"permissions": {}, "scope": "turn"})),
        "mcpServer/elicitation/request" => {
            let server = params.get("serverName").and_then(Value::as_str);
            let mode = params.get("mode").and_then(Value::as_str);
            let action = if mode == Some("url") {
                "cancel"
            } else if server == Some("blank") {
                "accept"
            } else {
                "decline"
            };
            Some(json!({"action": action}))
        }
        "item/tool/requestUserInput" => Some(json!({"answers": {}})),
        _ => None,
    }
}

struct Program {
    wire: CodexWire,
    seen: mpsc::UnboundedReceiver<(String, Value)>,
    thread: String,
    /// When the program's last sign of life was told to the session.
    alive: Option<Instant>,
}

pub(super) fn open(start: Start) -> Session {
    let (session, wires) = Session::pair();
    tokio::spawn(run(start, wires));
    session
}

async fn run(start: Start, wires: Wires) {
    let Wires {
        mut commands,
        events,
    } = wires;
    let mut program: Option<Program> = None;
    loop {
        let command = match program.as_ref() {
            Some(running) => tokio::select! {
                command = commands.recv() => command,
                _ = running.wire.until_gone() => None,
            },
            None => commands.recv().await,
        };
        let Some(command) = command else {
            break;
        };
        let Job::Turn(input) = command else { continue };
        if program.is_none() {
            match start_program(&start, &events, start.session.as_deref(), &mut commands).await {
                Ok(started) => program = Some(started),
                Err(ending) => {
                    let _ = events.send(Event::Ended(ending));
                    return;
                }
            }
        }
        let Some(running) = program.as_mut() else {
            break;
        };
        let Some(ending) = ask(&events, running, &start, &input, &mut commands).await else {
            break;
        };
        if ending.reusable {
            if events.send(Event::Ended(ending)).is_err() {
                break;
            }
        } else {
            stop(program.take()).await;
            drop(commands);
            let _ = events.send(Event::Ended(ending));
            return;
        }
    }
    stop(program.take()).await;
}

async fn start_program(
    start: &Start,
    events: &mpsc::UnboundedSender<Event>,
    resume: Option<&str>,
    commands: &mut mpsc::UnboundedReceiver<Job>,
) -> Result<Program, Ending> {
    let Some(path) = find_program(start.program.as_deref()) else {
        return Err(failed_closed(TurnFailure::NotInstalled, NOT_INSTALLED));
    };
    if let Some(folder) = &start.folder
        && crate::programs::ensure_folder(folder).is_err()
    {
        return Err(failed_closed(TurnFailure::Agent, NOT_STARTED));
    }
    let _ = tokio::task::spawn_blocking(crate::codex::choices).await;
    let Some((model, effort)) =
        crate::codex::run_choice(start.model.as_deref(), start.effort.as_deref())
    else {
        return Err(failed_closed(TurnFailure::Agent, DID_NOT_START));
    };
    let (seen_tx, seen) = mpsc::unbounded_channel();
    let wire = CodexWire::start(&path, start.folder.as_deref(), Box::new(Relay(seen_tx)))
        .map_err(|_| failed_closed(TurnFailure::Agent, NOT_STARTED))?;
    let waited = wait(wire.handshake_async(WAIT), commands).await;
    let (handshake, wire) = settle(waited, wire).await?;
    if handshake.is_err() {
        stop_wire(wire).await;
        return Err(failed_closed(TurnFailure::Agent, DID_NOT_START));
    }
    let waited = wait(
        wire.request_async("account/read", json!({}), WAIT),
        commands,
    )
    .await;
    let (account, wire) = settle(waited, wire).await?;
    match account {
        Ok(answer) => {
            let signed_in = answer
                .get("account")
                .and_then(Value::as_object)
                .is_some_and(|account| !account.is_empty());
            if !signed_in {
                stop_wire(wire).await;
                return Err(failed_closed(TurnFailure::NotSignedIn, NOT_SIGNED_IN));
            }
        }
        Err(_) => {
            stop_wire(wire).await;
            return Err(failed_closed(TurnFailure::Agent, DID_NOT_START));
        }
    }
    let mut config_params = json!({"includeLayers": false});
    if let Some(folder) = &start.folder {
        config_params["cwd"] = json!(folder);
    }
    let waited = wait(
        wire.request_async("config/read", config_params, WAIT),
        commands,
    )
    .await;
    let (config_read, wire) = settle(waited, wire).await?;
    let Ok(config_read) = config_read else {
        stop_wire(wire).await;
        return Err(failed_closed(TurnFailure::Agent, DID_NOT_START));
    };
    let mut params = json!({
        "approvalPolicy": "on-request",
        "approvalsReviewer": "user",
        "model": model,
        "config": conversation_config(start, &config_read, Some(&effort)),
    });
    if crate::programs::on_machine() {
        params["permissions"] = json!(NO_FILES_PROFILE);
    } else {
        params["sandbox"] = json!("read-only");
    }
    place_briefing(&mut params, &start.briefing);
    if let Some(folder) = &start.folder {
        params["cwd"] = json!(folder);
    }
    if let Some(name) = resume {
        params["threadId"] = json!(name);
        params["excludeTurns"] = json!(true);
        let waited = wait(
            wire.request_async("thread/resume", params.clone(), WAIT),
            commands,
        )
        .await;
        let (answer, back) = settle(waited, wire).await?;
        if let Ok(answer) = answer
            && let Some(thread) = thread_id(&answer, name)
        {
            return Ok(ready(back, seen, thread, start, events));
        }
        if let Some(object) = params.as_object_mut() {
            object.remove("threadId");
            object.remove("excludeTurns");
        }
        return start_thread(back, seen, params, start, events, commands).await;
    }
    start_thread(wire, seen, params, start, events, commands).await
}

async fn start_thread(
    wire: CodexWire,
    seen: mpsc::UnboundedReceiver<(String, Value)>,
    params: Value,
    start: &Start,
    events: &mpsc::UnboundedSender<Event>,
    commands: &mut mpsc::UnboundedReceiver<Job>,
) -> Result<Program, Ending> {
    let waited = wait(wire.request_async("thread/start", params, WAIT), commands).await;
    let (answer, wire) = settle(waited, wire).await?;
    let Ok(answer) = answer else {
        stop_wire(wire).await;
        return Err(failed_closed(TurnFailure::Agent, DID_NOT_START));
    };
    let Some(thread) = thread_id(&answer, "") else {
        stop_wire(wire).await;
        return Err(failed_closed(TurnFailure::Agent, DID_NOT_START));
    };
    Ok(ready(wire, seen, thread, start, events))
}

/// Wraps a started Codex process and names a conversation the session did not know.
fn ready(
    wire: CodexWire,
    seen: mpsc::UnboundedReceiver<(String, Value)>,
    thread: String,
    start: &Start,
    events: &mpsc::UnboundedSender<Event>,
) -> Program {
    if start.session.as_deref() != Some(thread.as_str()) {
        let _ = events.send(Event::Named(thread.clone()));
    }
    Program {
        wire,
        seen,
        thread,
        alive: None,
    }
}

/// The conversation id in a thread answer, or `fallback` when it names none.
fn thread_id(answer: &Value, fallback: &str) -> Option<String> {
    answer
        .pointer("/thread/id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .or((!fallback.is_empty()).then_some(fallback))
        .map(str::to_string)
}

async fn ask(
    events: &mpsc::UnboundedSender<Event>,
    program: &mut Program,
    start: &Start,
    input: &TurnInput,
    commands: &mut mpsc::UnboundedReceiver<Job>,
) -> Option<Ending> {
    let _ = events.send(Event::Activity("think".to_string()));
    let mut params = json!({
        "threadId": program.thread,
        "input": [{"type": "text", "text": prompt_text(input)}],
        "approvalPolicy": "on-request",
    });
    if crate::programs::on_machine() {
        params["permissions"] = json!(NO_FILES_PROFILE);
    } else {
        params["sandboxPolicy"] = json!({"type": "readOnly", "networkAccess": false});
    }
    if let Some(folder) = &start.folder {
        params["cwd"] = json!(folder);
    }
    if let Some((model, effort)) =
        crate::codex::run_choice(start.model.as_deref(), start.effort.as_deref())
    {
        params["model"] = json!(model);
        params["effort"] = json!(effort);
    }
    let mut stop_asked = false;
    let request = program.wire.request_async("turn/start", params, WAIT);
    tokio::pin!(request);
    let answer = loop {
        tokio::select! {
            answer = &mut request => break answer,
            command = commands.recv() => match command {
                None => return None,
                Some(Job::Interrupt) => stop_asked = true,
                Some(Job::Turn(_)) => {}
            }
        }
    };
    let answer = match answer {
        Ok(answer) => answer,
        Err(WireError::Refused(error)) => {
            let words = error
                .get("message")
                .and_then(Value::as_str)
                .filter(|words| !words.is_empty())
                .unwrap_or(COULD_NOT_DO);
            return Some(Ending {
                how: How::Failed(TurnFailure::Agent),
                words: Some(words.to_string()),
                reusable: true,
            });
        }
        Err(WireError::Gone) => {
            return Some(failed_closed(TurnFailure::Agent, STOPPED));
        }
        Err(WireError::TookTooLong) => {
            return Some(failed_closed(TurnFailure::Agent, NO_ANSWER));
        }
    };
    let turn = answer
        .pointer("/turn/id")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut last_activity = Some("think".to_string());
    let mut last_message: Option<String> = None;
    let mut written = String::new();
    let mut last_error: Option<Value> = None;
    let mut started = false;
    let mut interrupt_sent = false;
    loop {
        tokio::select! {
            command = commands.recv() => match command {
                None => return None,
                Some(Job::Interrupt) => {
                    stop_asked = true;
                    if started && !interrupt_sent {
                        interrupt_sent = true;
                        interrupt(program, turn).await;
                    }
                }
                Some(Job::Turn(_)) => {}
            },
            notice = program.seen.recv() => match notice {
                None => return Some(failed_closed(TurnFailure::Agent, STOPPED)),
                Some((method, params))
                    if method == "turn/completed"
                        && params.pointer("/turn/id").and_then(Value::as_str) == Some(turn) =>
                {
                    tell_alive(events, &mut program.alive);
                    let words = last_message
                        .take()
                        .or_else(|| (!written.is_empty()).then(|| written.clone()));
                    return Some(turn_ending(&params, words, last_error.take(), stop_asked));
                }
                Some((method, params)) => {
                    tell_alive(events, &mut program.alive);
                    if method == "error" {
                        if params.get("willRetry").and_then(Value::as_bool) == Some(false) {
                            last_error = params.get("error").cloned();
                        }
                        continue;
                    }
                    if method == "turn/started"
                        && params.pointer("/turn/id").and_then(Value::as_str) == Some(turn)
                    {
                        started = true;
                        if stop_asked && !interrupt_sent {
                            interrupt_sent = true;
                            interrupt(program, turn).await;
                        }
                    }
                    if method == "item/started" {
                        if params.pointer("/item/type").and_then(Value::as_str) == Some("agentMessage") {
                            written.clear();
                        }
                        if let Some(code) = params.get("item").and_then(activity_for_item) {
                            tell_activity(events, &mut last_activity, code);
                        }
                    } else if method == "item/agentMessage/delta" {
                        if let Some(delta) = params.get("delta").and_then(Value::as_str) {
                            written.push_str(delta);
                        }
                        tell_activity(events, &mut last_activity, "write");
                    } else if method == "item/completed"
                        && params.pointer("/item/type").and_then(Value::as_str) == Some("agentMessage")
                    {
                        tell_activity(events, &mut last_activity, "write");
                        let text = params
                            .pointer("/item/text")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        let text = if text.is_empty() { written.as_str() } else { text };
                        if !text.is_empty() {
                            last_message = Some(text.to_string());
                        }
                        written.clear();
                    }
                }
            },
        }
    }
}

/// The codes the window knows for what Blank's tools are doing.
const TOOL_ACTIVITIES: &[&str] = &[
    "guide",
    "workspace",
    "read",
    "today",
    "try_change",
    "propose_change",
    "propose_rows",
    "fact",
    "file_tools",
    "file_tool",
];

/// What Codex is doing from one of its items, when the item is one the window knows.
fn activity_for_item(item: &Value) -> Option<&'static str> {
    match item.get("type").and_then(Value::as_str)? {
        "agentMessage" => Some("write"),
        "reasoning" => Some("think"),
        "mcpToolCall" => {
            let blank = item.get("server").and_then(Value::as_str) == Some("blank");
            let tool = item.get("tool").and_then(Value::as_str).unwrap_or_default();
            if blank
                && let Some(code) = TOOL_ACTIVITIES.iter().copied().find(|known| *known == tool)
            {
                Some(code)
            } else {
                Some("think")
            }
        }
        _ => Some("think"),
    }
}

/// Tells the session the program is alive, at most once a second.
fn tell_alive(events: &mpsc::UnboundedSender<Event>, last: &mut Option<Instant>) {
    let now = Instant::now();
    if last.is_none_or(|at| now.saturating_duration_since(at) >= LIFE_WAIT) {
        *last = Some(now);
        let _ = events.send(Event::Alive);
    }
}

/// Tells the session what Codex is doing when it changed.
fn tell_activity(events: &mpsc::UnboundedSender<Event>, last: &mut Option<String>, code: &str) {
    if last.as_deref() == Some(code) {
        return;
    }
    *last = Some(code.to_string());
    let _ = events.send(Event::Activity(code.to_string()));
}

fn turn_ending(
    params: &Value,
    said: Option<String>,
    last_error: Option<Value>,
    stop_asked: bool,
) -> Ending {
    match params.pointer("/turn/status").and_then(Value::as_str) {
        Some("completed") => {
            let text = said.unwrap_or_else(|| {
                params
                    .pointer("/turn/items")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .rev()
                    .find_map(|item| {
                        (item.get("type").and_then(Value::as_str) == Some("agentMessage"))
                            .then(|| item.get("text").and_then(Value::as_str))
                            .flatten()
                    })
                    .unwrap_or_default()
                    .to_string()
            });
            Ending {
                how: How::Completed,
                words: Some(text),
                reusable: true,
            }
        }
        Some("interrupted") => Ending {
            how: How::Stopped,
            words: None,
            reusable: true,
        },
        _ if stop_asked => Ending {
            how: How::Stopped,
            words: None,
            reusable: true,
        },
        _ => {
            let error = params
                .pointer("/turn/error")
                .filter(|error| !error.is_null())
                .cloned()
                .or(last_error)
                .unwrap_or(Value::Null);
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .filter(|words| !words.is_empty());
            let failure = failure_of(&error);
            let default = if failure == TurnFailure::NotSignedIn {
                NOT_SIGNED_IN
            } else {
                COULD_NOT_DO
            };
            Ending {
                how: How::Failed(failure),
                words: Some(message.unwrap_or(default).to_string()),
                reusable: failure != TurnFailure::NotSignedIn,
            }
        }
    }
}

/// Asks Codex to stop the turn under way, after it has said the turn started.
async fn interrupt(program: &Program, turn: &str) {
    let params = json!({"threadId": program.thread, "turnId": turn});
    let _ = program
        .wire
        .request_async("turn/interrupt", params, INTERRUPT_WAIT)
        .await;
}

/// Which failure a turn error from Codex names.
fn failure_of(error: &Value) -> TurnFailure {
    let info = error.get("codexErrorInfo");
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let limited = matches!(
        info.and_then(Value::as_str),
        Some("usageLimitExceeded" | "rateLimitExceeded")
    ) || info
        .and_then(|info| info.pointer("/responseTooManyFailedAttempts/httpStatusCode"))
        .and_then(Value::as_i64)
        == Some(429);
    if limited {
        return TurnFailure::Limit;
    }
    let signed_out = info.and_then(Value::as_str) == Some("unauthorized")
        || [
            "not logged in",
            "not signed in",
            "please log in",
            "please sign in",
        ]
        .iter()
        .any(|words| message.contains(words));
    if signed_out {
        return TurnFailure::NotSignedIn;
    }
    TurnFailure::Agent
}

async fn stop(program: Option<Program>) {
    if let Some(program) = program {
        let _ = tokio::task::spawn_blocking(move || drop(program)).await;
    }
}

/// The permission profile that keeps Codex's tools from reading or changing any file of
/// the machine or reaching its network, even when a newer Codex brings a tool this copy
/// does not name.
const NO_FILES_PROFILE: &str = "blank_no_files";

/// The features of Codex's own tools that are switched off, so the AI works only through
/// Blank's tools.
const CODEX_TOOLS_OFF: &[&str] = &[
    "features.shell_tool",
    "features.unified_exec",
    "features.view_image",
    "features.image_generation",
    "features.apps",
    "features.connectors",
    "features.plugins",
    "features.remote_plugin",
    "features.plugin_hooks",
    "features.recommended_plugins",
    "features.plugin_discovery_prefetch",
    "features.hooks",
    "features.codex_hooks",
    "features.multi_agent",
    "features.multi_agent_v2",
    "features.memories",
    "features.external_agent_memory_import",
    "features.tool_suggest",
    "features.js_repl",
    "features.code_mode",
    "features.web_search",
    "features.web_search_cached",
    "features.web_search_request",
    "features.standalone_web_search",
    "features.skill_search",
    "features.skill_mcp_dependency_install",
    "features.skill_env_var_dependency_prompt",
    "features.host_skills_read",
];

/// The conversation settings that keep Codex to Blank's tools and reach Blank's server.
fn conversation_config(start: &Start, person: &Value, effort: Option<&str>) -> Value {
    let mut config = json!({
        "web_search": "disabled",
        "tools.web_search": false,
        "tools.update_plan.enabled": false,
        "tools.experimental_request_user_input.enabled": false,
        "experimental_use_unified_exec_tool": false,
        "agents.enabled": false,
        "skills": {
            "include_instructions": false,
            "bundled": {"enabled": false},
        },
        "project_doc_max_bytes": 0,
        "project_doc_fallback_filenames": [],
        "memories.use_memories": false,
        "memories.generate_memories": false,
        "personality": "none",
        "developer_instructions": "",
        "compact_prompt": "",
        "notify": [],
        "include_apps_instructions": false,
        "browser_use.allow_history_access": false,
        "browser_use.default_origin_policy.access": "deny",
        "browser_use.default_origin_policy.uploads": "deny",
        "browser_use.default_origin_policy.downloads": "deny",
        "browser_use.default_origin_policy.full_cdp_access": "deny",
        "computer_use.default_app_access": "deny",
    });
    for key in CODEX_TOOLS_OFF {
        config[*key] = json!(false);
    }
    config["features.skip_host_skill_discovery"] = json!(true);
    for name in user_mcp_servers(person) {
        config[format!("mcp_servers.{name}.enabled")] = json!(false);
    }
    config["plugins"] = all_off(person, "plugins");
    config["apps"] = all_off(person, "apps");
    if crate::programs::on_machine() {
        config["default_permissions"] = json!(NO_FILES_PROFILE);
        config["permissions"] = json!({
            NO_FILES_PROFILE: {
                "description": "No files or network",
                "filesystem": {
                    "/": "deny",
                    ":minimal": "read",
                    "/home": "deny",
                    "/root": "deny",
                    "/tmp": "deny",
                    "/var/tmp": "deny",
                    "/dev/shm": "deny",
                    "/proc": "deny",
                },
                "network": {"enabled": false},
            }
        });
    }
    if person
        .pointer("/config/instructions")
        .is_some_and(|value| !value.is_null())
    {
        config["instructions"] = json!("");
    }
    if let Some(effort) = effort {
        config["model_reasoning_effort"] = json!(effort);
    }
    if let Some(tools) = &start.tools {
        config["mcp_servers.blank"] = json!({
            "url": tools.url,
            "http_headers": {"Authorization": format!("Bearer {}", tools.secret)},
            "tool_timeout_sec": 65 * 60,
        });
    }
    config
}

/// Waits for one request while the session may be let go of or told to stop.
enum Waited<T> {
    Done(T),
    Stopped,
    Gone,
}

async fn wait<T>(
    future: impl Future<Output = T>,
    commands: &mut mpsc::UnboundedReceiver<Job>,
) -> Waited<T> {
    tokio::pin!(future);
    loop {
        tokio::select! {
            value = &mut future => return Waited::Done(value),
            command = commands.recv() => match command {
                None => return Waited::Gone,
                Some(Job::Interrupt) => return Waited::Stopped,
                Some(Job::Turn(_)) => {}
            }
        }
    }
}

/// Keeps the Codex process on a good answer, and stops it when the request was interrupted
/// or the session let go of.
async fn settle<T>(waited: Waited<T>, wire: CodexWire) -> Result<(T, CodexWire), Ending> {
    match waited {
        Waited::Done(value) => Ok((value, wire)),
        Waited::Stopped => {
            stop_wire(wire).await;
            Err(Ending {
                how: How::Stopped,
                words: None,
                reusable: false,
            })
        }
        Waited::Gone => {
            stop_wire(wire).await;
            Err(failed_closed(TurnFailure::Agent, STOPPED))
        }
    }
}

/// Ends a Codex process before its conversation was ready.
async fn stop_wire(wire: CodexWire) {
    let _ = tokio::task::spawn_blocking(move || drop(wire)).await;
}

/// A table that switches off the default and every entry the person set in `section` of
/// Codex's config, such as `plugins` or `apps`. Entries are kept by their exact names.
fn all_off(person: &Value, section: &str) -> Value {
    let mut off = serde_json::Map::new();
    off.insert("_default".to_string(), json!({"enabled": false}));
    if let Some(entries) = person
        .pointer(&format!("/config/{section}"))
        .and_then(Value::as_object)
    {
        for name in entries.keys() {
            if name != "_default" {
                off.insert(name.clone(), json!({"enabled": false}));
            }
        }
    }
    Value::Object(off)
}

/// Reads the names of the person's own MCP servers from Codex's config. Names with a dot
/// cannot be addressed in a conversation's config and are left alone, as Codex does.
fn user_mcp_servers(answer: &Value) -> Vec<String> {
    let Some(servers) = answer
        .pointer("/config/mcp_servers")
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    servers
        .iter()
        .filter(|(name, value)| {
            value.is_object() && !name.contains('.') && name.as_str() != "blank"
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// Puts Blank's whole briefing where Codex reads a conversation's developer instructions.
fn place_briefing(params: &mut Value, briefing: &str) {
    if !briefing.is_empty() {
        params["developerInstructions"] = json!(briefing);
    }
}

fn failed_closed(failure: TurnFailure, words: &str) -> Ending {
    Ending {
        how: How::Failed(failure),
        words: Some(words.to_string()),
        reusable: false,
    }
}
