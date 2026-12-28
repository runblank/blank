//! A stand-in for an AI. It reaches no real AI and takes almost no time, and Blank's own
//! checks run on it. The request itself says what it does:
//!
//! - `stand-in: wait` works until it is interrupted;
//! - `stand-in: fail` fails;
//! - `stand-in: gone` goes away without a word, as an AI that broke down does;
//! - `stand-in: tools` asks Blank's tools which there are, and says their names;
//! - `stand-in: tool <name> <arguments as JSON>` uses one of Blank's tools, and says what
//!   the tool said;
//! - `stand-in: told` says back the folder, the briefing and the view it was told;
//! - anything else is read, written about and completed.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use blank_core::{Named, TurnFailure};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{
    http,
    session::{Command, Ending, Event, How, Session, Start, Tools, Wires},
};

/// The stand-in's name as a person knows it.
pub(crate) const NAME: &str = "Stand-in";

/// The models and efforts the stand-in offers, made up so that Blank's checks can choose
/// without a real AI.
pub(crate) fn choices() -> crate::Choices {
    crate::Choices {
        models: [("quick", "Quick"), ("careful", "Careful")]
            .iter()
            .map(|(id, name)| Named {
                id: (*id).to_string(),
                name: (*name).to_string(),
            })
            .collect(),
        efforts: [("brief", "Brief"), ("thorough", "Thorough")]
            .iter()
            .map(|(id, name)| Named {
                id: (*id).to_string(),
                name: (*name).to_string(),
            })
            .collect(),
        default_model: Some("quick".to_string()),
        default_effort: Some("brief".to_string()),
    }
}

/// What the stand-in spends on each step of a request.
const STEP: Duration = Duration::from_millis(40);

/// How many conversations the stand-in has named so far.
static NAMED: AtomicU64 = AtomicU64::new(0);

/// How a pause ended.
enum Paused {
    /// The time passed.
    Done,
    /// The request was interrupted first.
    Interrupted,
    /// Whoever held the session let go of it.
    Gone,
}

/// Opens a session with the stand-in.
pub(crate) fn open(start: Start) -> Session {
    let (session, wires) = Session::pair();
    tokio::spawn(run(start, wires));
    session
}

/// Takes one request after another until the session is let go of.
async fn run(start: Start, wires: Wires) {
    let Wires {
        mut commands,
        events,
    } = wires;
    let Start {
        session,
        tools,
        folder,
        briefing,
        ..
    } = start;
    // A conversation that is picked up again keeps its name, and a new one gets the next.
    let picked_up = session.is_some();
    let name = session
        .unwrap_or_else(|| format!("stand-in-{}", NAMED.fetch_add(1, Ordering::Relaxed) + 1));
    let closing = if picked_up { ", picked up again" } else { "" };
    let mut turn = 0u32;
    while let Some(command) = commands.recv().await {
        let Command::Turn(input) = command else {
            // Nothing is under way, so there is nothing to interrupt.
            continue;
        };
        turn += 1;
        if turn == 1 && !picked_up {
            events.send(Event::Named(name.clone())).ok();
        }
        let done = format!(
            "The stand-in heard {} characters. Things in view: {}. Turn {turn} of {name}{closing}.",
            input.said.chars().count(),
            things(&input.context),
        );
        let told = (input.said.trim() == "stand-in: told")
            .then(|| told_lines(folder.as_deref(), briefing.chars().count(), &input.view));
        let ending = work(
            &input.said,
            done,
            told.as_deref(),
            tools.as_ref(),
            &mut commands,
            &events,
        )
        .await;
        let Some(ending) = ending else {
            return;
        };
        if events.send(Event::Ended(ending)).is_err() {
            return;
        }
    }
}

/// What the stand-in says back when asked with `stand-in: told`: the folder it was given,
/// how many characters its briefing has, and the view of the request.
fn told_lines(folder: Option<&std::path::Path>, briefing: usize, view: &str) -> String {
    let folder = folder.map_or_else(|| "none".to_string(), |folder| folder.display().to_string());
    let mut told = format!("folder: {folder}\nbriefing: {briefing}\nview:");
    if !view.is_empty() {
        told.push('\n');
        told.push_str(view);
    }
    told
}

/// Works on one request as its words say. `done` is what it says when it completes, and
/// `told` is what it says back to `stand-in: told`. `None` when the session ends without a
/// word.
async fn work(
    said: &str,
    done: String,
    told: Option<&str>,
    tools: Option<&Tools>,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    events: &mpsc::UnboundedSender<Event>,
) -> Option<Ending> {
    // A request about the tools is read first: its arguments may hold any words at all.
    if let Some(message) = tool_message(said) {
        return ask_tools(message, tools, commands).await;
    }
    if let Some(told) = told {
        return Some(completed(told.to_string()));
    }
    if said.contains("stand-in: gone") {
        return None;
    }
    if said.contains("stand-in: fail") {
        return Some(failed("The stand-in was told to fail."));
    }
    if said.contains("stand-in: wait") {
        events.send(Event::Activity("think".to_string())).ok();
        loop {
            match commands.recv().await {
                Some(Command::Interrupt) => return Some(stopped()),
                // One request at a time: another that arrives early is passed over.
                Some(Command::Turn(_)) => {}
                None => return None,
            }
        }
    }
    for activity in ["read", "write"] {
        events.send(Event::Activity(activity.to_string())).ok();
        match pause(commands).await {
            Paused::Done => {}
            Paused::Interrupted => return Some(stopped()),
            Paused::Gone => return None,
        }
    }
    Some(completed(done))
}

/// The message for Blank's tools that a request stands for. `None` when the request is not
/// about the tools, and an error when its arguments are not JSON.
fn tool_message(said: &str) -> Option<Result<Value, serde_json::Error>> {
    let said = said.trim();
    if said == "stand-in: tools" {
        return Some(Ok(
            json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        ));
    }
    let script = said.strip_prefix("stand-in: tool ")?.trim_start();
    let (name, arguments) = match script.split_once(char::is_whitespace) {
        Some((name, arguments)) if !arguments.trim().is_empty() => (name, arguments),
        Some((name, _)) => (name, "{}"),
        None => (script, "{}"),
    };
    Some(serde_json::from_str::<Value>(arguments).map(|arguments| {
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": arguments},
        })
    }))
}

/// Sends Blank's tools one message, and ends the request with what they answer. The
/// request can be interrupted while the answer is waited for.
async fn ask_tools(
    message: Result<Value, serde_json::Error>,
    tools: Option<&Tools>,
    commands: &mut mpsc::UnboundedReceiver<Command>,
) -> Option<Ending> {
    let Ok(message) = message else {
        return Some(failed("The stand-in could not read the tool's arguments."));
    };
    let Some(tools) = tools else {
        return Some(failed("The stand-in was given no tools."));
    };
    let (url, secret, body) = (tools.url.clone(), tools.secret.clone(), message.to_string());
    // Asking blocks, so it happens off the runtime's own threads.
    let mut asking = tokio::task::spawn_blocking(move || http::post(&url, &secret, &body));
    let answer = loop {
        tokio::select! {
            answer = &mut asking => break answer,
            command = commands.recv() => match command {
                Some(Command::Interrupt) => return Some(stopped()),
                // One request at a time: another that arrives early is passed over.
                Some(Command::Turn(_)) => {}
                None => return None,
            },
        }
    };
    Some(match answer {
        Ok(Ok((200, body))) => told_by_tools(&body),
        Ok(Ok((status, _))) => failed(format!("The tools answered with status {status}.")),
        Ok(Err(_)) | Err(_) => failed("The stand-in could not reach the tools."),
    })
}

/// What Blank's tools answered, as the ending of the request.
fn told_by_tools(body: &str) -> Ending {
    let Ok(answer) = serde_json::from_str::<Value>(body) else {
        return failed("The tools answered something the stand-in cannot read.");
    };
    if let Some(error) = answer.get("error") {
        let why = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("no reason given");
        return failed(format!("The tools refused: {why}"));
    }
    let result = &answer["result"];
    // A list of tools is told by their names.
    if let Some(tools) = result.get("tools").and_then(Value::as_array) {
        let names: Vec<&str> = tools
            .iter()
            .filter_map(|tool| tool.get("name")?.as_str())
            .collect();
        return completed(names.join(", "));
    }
    let said: Vec<&str> = result
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|part| part.get("text")?.as_str())
        .collect();
    let said = said.join("\n");
    if result.get("isError").and_then(Value::as_bool) == Some(true) {
        completed(format!("The tool said no: {said}"))
    } else {
        completed(said)
    }
}

/// Takes one step's time, unless the request is interrupted first.
async fn pause(commands: &mut mpsc::UnboundedReceiver<Command>) -> Paused {
    let step = tokio::time::sleep(STEP);
    tokio::pin!(step);
    loop {
        tokio::select! {
            _ = &mut step => return Paused::Done,
            command = commands.recv() => match command {
                Some(Command::Interrupt) => return Paused::Interrupted,
                // One request at a time: another that arrives early is passed over.
                Some(Command::Turn(_)) => {}
                None => return Paused::Gone,
            },
        }
    }
}

/// The ending of a request the stand-in completed, with its last words.
fn completed(words: String) -> Ending {
    Ending {
        how: How::Completed,
        words: Some(words),
        reusable: true,
    }
}

/// The ending of a request the stand-in could not do, with why. It can take another.
fn failed(why: impl Into<String>) -> Ending {
    Ending {
        how: How::Failed(TurnFailure::Agent),
        words: Some(why.into()),
        reusable: true,
    }
}

/// The ending of a request that was interrupted. The stand-in can take another.
fn stopped() -> Ending {
    Ending {
        how: How::Stopped,
        words: None,
        reusable: true,
    }
}

/// How many things the request says the person was looking at.
fn things(context: &str) -> usize {
    serde_json::from_str::<Vec<Value>>(context).map_or(0, |things| things.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::TurnInput;

    fn ask(said: &str) -> TurnInput {
        TurnInput {
            said: said.to_string(),
            context: r#"[{"kind": "today"}, {"kind": "list", "list": "jobs"}]"#.to_string(),
            view: String::new(),
        }
    }

    /// Everything a session tells up to the end of the request under way.
    async fn told(session: &mut Session) -> Vec<Event> {
        let mut events = Vec::new();
        while let Some(event) = session.next().await {
            let over = matches!(event, Event::Ended(_));
            events.push(event);
            if over {
                break;
            }
        }
        events
    }

    #[tokio::test]
    async fn the_stand_in_follows_its_script() {
        let mut first = open(Start::default());
        assert!(first.turn(ask("Add a due date")));
        assert_eq!(
            told(&mut first).await,
            vec![
                Event::Named("stand-in-1".to_string()),
                Event::Activity("read".to_string()),
                Event::Activity("write".to_string()),
                Event::Ended(completed(
                    "The stand-in heard 14 characters. Things in view: 2. Turn 1 of stand-in-1."
                        .to_string()
                )),
            ]
        );

        // A request that waits is over once it is interrupted.
        assert!(first.turn(ask("stand-in: wait")));
        assert_eq!(
            first.next().await,
            Some(Event::Activity("think".to_string()))
        );
        assert!(first.interrupt());
        assert_eq!(told(&mut first).await, vec![Event::Ended(stopped())]);

        assert!(first.turn(ask("stand-in: fail")));
        assert_eq!(
            told(&mut first).await,
            vec![Event::Ended(failed("The stand-in was told to fail."))]
        );

        // It was given no tools, and says so when it is told to use one.
        assert!(first.turn(ask(r#"stand-in: tool workspace {"show": "jobs"}"#)));
        assert_eq!(
            told(&mut first).await,
            vec![Event::Ended(failed("The stand-in was given no tools."))]
        );

        // An AI that goes away tells nothing more and takes no further request.
        assert!(first.turn(ask("stand-in: gone")));
        assert!(told(&mut first).await.is_empty());
        assert!(!first.is_open());

        // A conversation that is picked up again keeps its name, and is not named anew.
        let mut again = open(Start {
            session: Some("stand-in-1".to_string()),
            tools: None,
            ..Start::default()
        });
        assert!(again.turn(ask("Hello")));
        assert_eq!(
            told(&mut again).await,
            vec![
                Event::Activity("read".to_string()),
                Event::Activity("write".to_string()),
                Event::Ended(completed(
                    "The stand-in heard 5 characters. Things in view: 2. Turn 1 of stand-in-1, picked up again."
                        .to_string()
                )),
            ]
        );

        // Told to say what it was told, it says so, and nothing else.
        assert!(again.turn(TurnInput {
            said: "stand-in: told".to_string(),
            context: String::new(),
            view: String::new(),
        }));
        assert_eq!(
            told(&mut again).await,
            vec![Event::Ended(completed(
                "folder: none\nbriefing: 0\nview:".to_string()
            ))]
        );
        let mut given = open(Start {
            folder: Some(std::path::PathBuf::from("/work/agents/scripted")),
            briefing: "You work in Blank.".to_string(),
            ..Start::default()
        });
        assert!(given.turn(TurnInput {
            said: "stand-in: told".to_string(),
            context: String::new(),
            view: "What the person was looking at.\n- They were on Today.".to_string(),
        }));
        assert_eq!(
            told(&mut given).await,
            vec![
                Event::Named("stand-in-2".to_string()),
                Event::Ended(completed(
                    "folder: /work/agents/scripted\nbriefing: 18\nview:\n\
                     What the person was looking at.\n- They were on Today."
                        .to_string()
                )),
            ]
        );
    }

    #[tokio::test]
    async fn the_fresh_stand_ins_are_set_up_as_their_names_say() {
        use std::time::{Duration, Instant};

        use blank_core::AiState;

        use crate::{
            CLAUDE, LookStop, SCRIPTED, SCRIPTED_FRESH, SetupEnd, Start, install_until, offers,
            sign_in_until, standing,
        };

        let names = [
            SCRIPTED_FRESH,
            "scripted_fresh:install-fails",
            "scripted_fresh:install-waits",
            "scripted_fresh:sign-in-fails",
            "scripted_fresh:sign-in-waits",
        ];
        for name in names {
            let offered = offers(name);
            assert!(offered.install && offered.sign_in);
            assert!(crate::open(name, Start::default()).is_some());
        }

        // The plain one goes from not installed over not signed in to ready.
        let stop = LookStop::new();
        let standing_of = |name: &str| {
            let standing = standing(name, None).expect("the fresh stand-in has a standing");
            assert_eq!(standing.adapter, name);
            assert_eq!(standing.name, "Stand-in");
            assert!(standing.version.is_none());
            assert!(standing.sign_in.is_none());
            assert!(standing.setup_page.is_none());
            standing.state
        };
        assert_eq!(standing_of(SCRIPTED_FRESH), AiState::NotInstalled);
        assert_eq!(
            sign_in_until(SCRIPTED_FRESH, None, &stop),
            SetupEnd::NotStarted
        );
        assert_eq!(install_until(SCRIPTED_FRESH, None, &stop), SetupEnd::Done);
        assert_eq!(standing_of(SCRIPTED_FRESH), AiState::NotSignedIn);
        assert_eq!(sign_in_until(SCRIPTED_FRESH, None, &stop), SetupEnd::Done);
        assert_eq!(standing_of(SCRIPTED_FRESH), AiState::Ready);
        assert_eq!(install_until(SCRIPTED_FRESH, None, &stop), SetupEnd::Done);

        // An install that fails leaves the stand-in not installed.
        let failing = "scripted_fresh:install-fails";
        assert_eq!(install_until(failing, None, &stop), SetupEnd::Failed);
        assert_eq!(standing_of(failing), AiState::NotInstalled);
        assert_eq!(sign_in_until(failing, None, &stop), SetupEnd::NotStarted);

        // An install that waits ends when told to give up, and changes nothing.
        let waiting = "scripted_fresh:install-waits";
        let told = LookStop::new();
        let giving_up = told.clone();
        let install = std::thread::spawn(move || install_until(waiting, None, &giving_up));
        std::thread::sleep(Duration::from_millis(30));
        let at = Instant::now();
        told.stop();
        assert_eq!(install.join().unwrap(), SetupEnd::Stopped);
        assert!(at.elapsed() < Duration::from_millis(200));
        assert_eq!(standing_of(waiting), AiState::NotInstalled);
        assert_eq!(sign_in_until(waiting, None, &stop), SetupEnd::NotStarted);

        // A sign-in that fails leaves the stand-in installed and not signed in.
        let failing = "scripted_fresh:sign-in-fails";
        assert_eq!(install_until(failing, None, &stop), SetupEnd::Done);
        assert_eq!(sign_in_until(failing, None, &stop), SetupEnd::Failed);
        assert_eq!(standing_of(failing), AiState::NotSignedIn);

        // A sign-in that waits ends when told to give up, and changes nothing.
        let waiting = "scripted_fresh:sign-in-waits";
        assert_eq!(install_until(waiting, None, &stop), SetupEnd::Done);
        let told = LookStop::new();
        let giving_up = told.clone();
        let sign_in = std::thread::spawn(move || sign_in_until(waiting, None, &giving_up));
        std::thread::sleep(Duration::from_millis(30));
        let at = Instant::now();
        told.stop();
        assert_eq!(sign_in.join().unwrap(), SetupEnd::Stopped);
        assert!(at.elapsed() < Duration::from_millis(200));
        assert_eq!(standing_of(waiting), AiState::NotSignedIn);

        // The scripted stand-in offers neither part and says so for both.
        let offered = offers(SCRIPTED);
        assert!(!offered.install && !offered.sign_in);
        assert_eq!(install_until(SCRIPTED, None, &stop), SetupEnd::NotStarted);
        assert_eq!(sign_in_until(SCRIPTED, None, &stop), SetupEnd::NotStarted);

        // Claude Code offers both parts on this computer, and a name nobody knows neither.
        let offered = offers(CLAUDE);
        assert_eq!(offered.install, cfg!(any(unix, windows)));
        assert_eq!(offered.sign_in, cfg!(any(unix, windows)));
        let offered = offers("not-an-adapter-blank-knows");
        assert!(!offered.install && !offered.sign_in);
    }
}
