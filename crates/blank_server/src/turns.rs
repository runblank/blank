//! The work people ask the AI for: taking a request, keeping it as a turn, and running the
//! turns, one at a time on a person's computer and a few people's side by side on a machine.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use blank_agent::{Ending, Event, How, Session, Start, Tools, TurnInput};
use blank_core::{AiChoice, Turn, TurnFailure, TurnState};
use blank_db::{Database, NewTurn, TurnEnd, TurnWork};
use blank_protocol::{Ask, Asked, Failure, Nothing, Notice, code};
use tokio::{
    sync::{Notify, mpsc},
    time::Instant,
};

use crate::{
    manual,
    person::Person,
    shared::{Nudge, Shared},
    tried::Tried,
    view,
    whatsapp::library,
};

/// How much a person can ask at once, in bytes.
const MOST_WORDS: usize = 64 * 1024;

/// How many things in view a request can name.
const MOST_THINGS: usize = 16;

/// How much the things in view can come to, in bytes, written as JSON.
const MOST_CONTEXT: usize = 64 * 1024;

/// How long a session with an AI is kept after its last turn, so that the next turn of the
/// same conversation starts at once.
const IDLE_CLOSE: Duration = Duration::from_secs(120);

/// How many sessions are kept open at most.
const KEPT_SESSIONS: usize = 2;

/// How many sessions with an AI are open at once, running and kept together.
const MOST_SESSIONS: usize = 4;

/// How many requests run side by side on a machine.
const MOST_RUNNING_ON_MACHINE: usize = 3;

/// How much of the AI's last words, or of what went wrong, is kept with a turn, in
/// characters.
const MOST_KEPT_WORDS: usize = 2000;

/// How long a code for what the AI is doing can be, in characters.
const MOST_ACTIVITY: usize = 64;

/// What a turn says went wrong when its AI went away without a word.
const AI_GONE: &str = "The AI stopped before it finished.";

/// How long an AI that was told to stop may take over it.
const STOP_WAIT: Duration = Duration::from_secs(10);

/// A session that is kept open for the next turn of its conversation.
struct Kept {
    session: Session,
    /// What lets the session use Blank's tools.
    pass: Pass,
    /// The AI the session was opened with.
    agent: String,
    /// The AI's model and effort the session was opened with.
    choice: AiChoice,
    /// When its last turn ended.
    since: Instant,
}

/// One session's pass to Blank's tools. Dropping it takes the pass away, so a session that
/// is let go of can use the tools no more.
struct Pass {
    shared: Arc<Shared>,
    /// What the session shows to be let in.
    secret: String,
    /// Whether the session was told of the library of WhatsApp. An AI's program asks for the
    /// tools only once.
    whatsapp: bool,
}

impl Pass {
    /// Makes a pass for a new session working for `login` with the AI named `agent`.
    fn open(shared: &Arc<Shared>, login: &str, agent: &str, whatsapp: bool) -> Pass {
        Pass {
            shared: shared.clone(),
            secret: shared.open_tools_for(login, agent),
            whatsapp,
        }
    }

    /// Says which turn the session works on now, or with `None` that it works on none.
    fn turn(&self, turn: Option<i64>) {
        self.shared.tools_turn(&self.secret, turn);
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        self.shared.close_tools(&self.secret);
    }
}

/// The sessions with AIs that are open now: those a running request holds and those kept
/// for the next request of their conversation, by thread.
#[derive(Default)]
struct Sessions {
    kept: HashMap<i64, Kept>,
    running: usize,
}

impl Sessions {
    /// The thread whose kept session has rested longest.
    fn oldest(&self) -> Option<i64> {
        self.kept
            .iter()
            .min_by_key(|(_, kept)| kept.since)
            .map(|(thread, _)| *thread)
    }

    /// Lets go of the kept session that has rested longest, when there is one.
    fn drop_oldest(&mut self) -> bool {
        let Some(oldest) = self.oldest() else {
            return false;
        };
        self.kept.remove(&oldest);
        true
    }

    /// Takes the session kept for `thread` when it is open and suits `agent`, `choice` and
    /// whether the person has the library of WhatsApp, or makes room for a new one. Counts the
    /// session the request will hold.
    fn take(
        &mut self,
        thread: i64,
        agent: &str,
        choice: &AiChoice,
        whatsapp: bool,
    ) -> Option<Kept> {
        let mut taken = self.kept.remove(&thread);
        if !taken.as_ref().is_some_and(|kept| {
            kept.session.is_open()
                && kept.agent == agent
                && kept.choice == *choice
                && kept.pass.whatsapp == whatsapp
        }) {
            drop(taken.take());
        }
        if let Some(taken) = taken {
            self.running += 1;
            return Some(taken);
        }
        while self.running + self.kept.len() >= MOST_SESSIONS && self.drop_oldest() {}
        self.running += 1;
        None
    }

    /// Keeps `kept` for `thread` when its request is over. The session is no longer one a
    /// running request holds.
    fn keep(&mut self, thread: i64, kept: Kept) {
        self.running = self.running.saturating_sub(1);
        self.kept.insert(thread, kept);
        while (self.kept.len() > KEPT_SESSIONS || self.running + self.kept.len() > MOST_SESSIONS)
            && self.drop_oldest()
        {}
    }

    /// Counts a session a request held as let go of without keeping it.
    fn release(&mut self) {
        self.running = self.running.saturating_sub(1);
    }

    /// Lets go of the sessions kept for longer than `IDLE_CLOSE`.
    fn expire(&mut self) {
        self.kept
            .extract_if(|_, kept| kept.since.elapsed() >= IDLE_CLOSE)
            .for_each(|(_, kept)| drop(kept));
    }
}

/// Ends a request's file editors when the request goes out of scope, however it ends.
struct FileTurnEnd<'a> {
    shared: &'a Shared,
    turn: i64,
}

impl Drop for FileTurnEnd<'_> {
    fn drop(&mut self) {
        self.shared.end_file_turn(self.turn);
    }
}

/// Takes a request for the AI and keeps it as a turn that waits. A request that was kept
/// before gives its turn back, and nothing is added.
pub(crate) async fn say(
    shared: &Shared,
    person: &Person,
    db: &Database,
    mut ask: Ask,
) -> Result<Asked, Failure> {
    if shared.on_machine() {
        for item in &mut ask.context {
            if let blank_protocol::ContextItem::File { path } = item {
                let name = crate::files::own_file_name(path.as_str()).to_string();
                *path = name;
            }
        }
    }
    if !is_request_id(&ask.request) {
        return Err(refused(
            "A request needs an id of 8 to 64 letters, digits, - or _.",
        ));
    }
    if ask.text.trim().is_empty() {
        return Err(refused("A request needs some words."));
    }
    if ask.text.len() > MOST_WORDS {
        return Err(refused("That is too much to ask at once."));
    }
    if ask.text.contains('\0') {
        return Err(refused("That text holds a character Blank cannot keep."));
    }
    if ask.context.len() > MOST_THINGS {
        return Err(refused("A request can name at most 16 things in view."));
    }
    let context = serde_json::to_string(&ask.context)
        .map_err(|error| Failure::new(code::FAILED, error.to_string()))?;
    if context.len() > MOST_CONTEXT {
        return Err(refused("What is in view is too much to send along."));
    }

    // Only how much was asked is logged, never the words.
    let length = ask.text.chars().count();
    let things = ask.context.len();
    let new = NewTurn {
        request: ask.request,
        thread: ask.thread,
        agent: shared.agent(),
        said: ask.text,
        context,
        spoken: ask.spoken,
    };
    let turn = db.add_turn(new).await.map_err(|error| {
        let reason = format!("{error:#}");
        tracing::error!(%reason, "a request could not be kept");
        Failure::new(code::FAILED, reason)
    })?;
    tracing::info!(
        turn = turn.id,
        thread = turn.thread,
        length,
        things,
        "a request is kept as a turn"
    );
    let asked = Asked {
        turn: turn.id,
        thread: turn.thread,
    };
    person.keep(turn);
    shared.tell_person(person);
    shared.nudge(Nudge::Work);
    Ok(asked)
}

/// Whether `id` can be a request's id: 8 to 64 letters, digits, `-` or `_`.
fn is_request_id(id: &str) -> bool {
    (8..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// The failure that says a request cannot be taken as it is.
fn refused(why: &str) -> Failure {
    Failure::new(code::INVALID_PARAMS, why)
}

/// Stops a turn: one that waits is taken out of the queue, and one that runs is
/// interrupted. Does nothing to a turn that is over, that is not there, or that is not
/// this person's.
pub(crate) async fn stop(
    shared: &Shared,
    person: &Person,
    db: &Database,
    id: i64,
) -> Result<Nothing, Failure> {
    let belongs = db
        .turn_belongs(id, person.login())
        .await
        .map_err(|error| Failure::new(code::FAILED, format!("{error:#}")))?;
    if !belongs {
        return Ok(Nothing {});
    }
    let dropped = db
        .drop_turn_owned(id, person.login())
        .await
        .map_err(|error| Failure::new(code::FAILED, format!("{error:#}")))?;
    match dropped {
        Some(turn) => {
            tracing::info!(turn = id, "a turn that waited is stopped");
            person.keep(turn);
            shared.tell_person(person);
        }
        // It does not wait. If it runs, the worker that runs it is told.
        None => shared.nudge(Nudge::Stop(id)),
    }
    Ok(Nothing {})
}

/// Where each running turn is told to stop, by turn id.
type Stops = Arc<Mutex<HashMap<i64, mpsc::UnboundedSender<()>>>>;

/// A running turn's place in the table stops are sent to. Dropping it takes the place away.
struct StopPlace {
    stops: Stops,
    turn: i64,
}

impl Drop for StopPlace {
    fn drop(&mut self) {
        self.stops.lock().unwrap().remove(&self.turn);
    }
}

/// Tells the worker there may be another turn to take once this one ends.
struct WorkAgain {
    shared: Arc<Shared>,
}

impl Drop for WorkAgain {
    fn drop(&mut self) {
        self.shared.nudge(Nudge::Work);
    }
}

/// Runs the turns that wait for as long as the server runs. `tools_url` is where a session
/// reaches Blank's tools, and `folder` is the workspace's folder, when it is known.
pub(crate) async fn work(
    shared: Arc<Shared>,
    mut nudges: mpsc::UnboundedReceiver<Nudge>,
    tools_url: String,
    folder: Option<PathBuf>,
) {
    // The sessions open now, running and kept.
    let sessions = Arc::new(Mutex::new(Sessions::default()));
    let stops: Stops = Arc::new(Mutex::new(HashMap::new()));
    let most_running = if shared.on_machine() {
        MOST_RUNNING_ON_MACHINE
    } else {
        1
    };
    loop {
        // Everything that waits is run before the worker rests.
        while let Some(root) = shared.database() {
            match shared.claim_for_turn(&root, most_running).await {
                Ok(Some(next)) => {
                    let turn = next.turn.id;
                    let (stop, told_to_stop) = mpsc::unbounded_channel();
                    stops.lock().unwrap().insert(turn, stop);
                    let shared = shared.clone();
                    let sessions = sessions.clone();
                    let stops = stops.clone();
                    let tools_url = tools_url.clone();
                    let folder = folder.clone();
                    tokio::spawn(async move {
                        let _place = StopPlace { stops, turn };
                        let _again = WorkAgain {
                            shared: shared.clone(),
                        };
                        start_turn(
                            &shared,
                            &root,
                            &sessions,
                            told_to_stop,
                            &tools_url,
                            folder.as_deref(),
                            next,
                        )
                        .await;
                    });
                }
                Ok(None) => break,
                Err(error) => {
                    tracing::error!(reason = %format!("{error:#}"), "the next turn could not be taken");
                    break;
                }
            }
        }
        // It rests until it is told something, and wakes now and then to let go of the
        // sessions nobody came back to.
        match tokio::time::timeout(IDLE_CLOSE, nudges.recv()).await {
            Ok(None) => {
                // Nobody is left to tell it anything.
                return;
            }
            Ok(Some(Nudge::Stop(turn))) => {
                if let Some(stop) = stops.lock().unwrap().get(&turn) {
                    let _ = stop.send(());
                }
            }
            Ok(Some(Nudge::Work)) | Err(_) => {}
        }
        sessions.lock().unwrap().expire();
    }
}

/// Looks up the person a claimed turn belongs to and runs it, or ends it when they are
/// gone.
async fn start_turn(
    shared: &Arc<Shared>,
    root: &Database,
    sessions: &Arc<Mutex<Sessions>>,
    stop: mpsc::UnboundedReceiver<()>,
    tools_url: &str,
    folder: Option<&Path>,
    next: TurnWork,
) {
    let login = next.person.clone();
    let ready = shared
        .person_for(&login, None, None)
        .await
        .ok()
        .filter(|person| person.database().is_some() && person.ai_allowed() && !person.revoked());
    match ready {
        Some(person) => {
            run(shared, &person, sessions, stop, tools_url, folder, next).await;
        }
        None => stopped_before(shared, root, &login, next.turn).await,
    }
}

async fn stopped_before(shared: &Arc<Shared>, db: &Database, login: &str, mut turn: Turn) {
    let end = TurnEnd {
        state: TurnState::Stopped,
        summary: None,
        failure: None,
        error: None,
    };
    turn.state = TurnState::Stopped;
    let ended = db.end_turn(turn.id, end).await;
    let kept = ended.ok().flatten().unwrap_or(turn);
    let person = shared
        .live_people()
        .into_iter()
        .find(|person| person.login() == login);
    if let Some(person) = person {
        person.keep(kept);
        shared.tell_person(&person);
    }
    shared.tell(Notice::Changed);
}
/// Keeps the first waiting structure change's scripts as a tried change when the workspace
/// has no lists yet, so the AI can build on the setup. Gives the Today row's id and the
/// tried number, when there is a setup to keep.
async fn keep_waiting_setup(db: &Database, person: &Person) -> Option<(i64, i64)> {
    let lists = match db.lists().await {
        Ok(lists) => lists,
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "the lists could not be read for the setup");
            return None;
        }
    };
    if !lists.is_empty() {
        return None;
    }
    let waiting = match db.setup_waiting().await {
        Ok(waiting) => waiting,
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "the waiting setup could not be read");
            return None;
        }
    };
    let setup = waiting.into_iter().next()?;
    let id = setup.id;
    let number = person.tried().keep(Tried {
        up: setup.up,
        down: setup.down,
        rows: None,
        examples: setup.examples,
        setup_rows: setup.rows,
    });
    Some((id, number))
}

/// Runs one turn on its conversation's AI, and keeps how it went.
async fn run(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    sessions: &Arc<Mutex<Sessions>>,
    mut stop: mpsc::UnboundedReceiver<()>,
    tools_url: &str,
    workspace_folder: Option<&Path>,
    next: TurnWork,
) {
    let Some(db) = person.database() else {
        return;
    };
    let looked = shared.looks_done();
    let db = &db;
    let TurnWork {
        mut turn,
        person: _person,
        agent,
        session: named,
        said,
        context,
        spoken,
    } = next;
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or_default();
    turn.started = Some(started);
    let thread = turn.thread;
    tracing::info!(turn = turn.id, thread, %agent, "a turn begins");
    person.keep(turn.clone());
    let watch = person.begin_silence(turn.id);
    shared.tell_person(person);
    shared.begin_file_turn(turn.id, &context);
    let _file_turn = FileTurnEnd {
        shared,
        turn: turn.id,
    };

    // The AI's model and effort now in force. A kept session opened with another choice is
    // let go of, so the next turn starts a new session with the new choice and picks the
    // conversation up by its name.
    let choice = match db.ai_choice(&agent).await {
        Ok(choice) => choice,
        Err(error) => {
            tracing::warn!(reason = %format!("{error:#}"), "the AI choice could not be read");
            AiChoice::default()
        }
    };
    // The conversation's session if it is still open, or else a new one. A session keeps
    // its pass to the tools for as long as it is kept.
    let whatsapp = library::opens(db).await;
    let taken = {
        let mut open = sessions.lock().unwrap();
        open.take(thread, &agent, &choice, whatsapp)
    };
    let (kept, pass) = match taken {
        Some(Kept { session, pass, .. }) => (Some(session), pass),
        None => (None, Pass::open(shared, person.login(), &agent, whatsapp)),
    };
    // From here on the tools answer the session, until this turn is over.
    pass.turn(Some(turn.id));
    let opened = kept.or_else(|| {
        let tools = Tools {
            url: tools_url.to_string(),
            secret: pass.secret.clone(),
        };
        let start = Start {
            session: named,
            tools: Some(tools),
            folder: blank_agent::ai_folder().or_else(|| agent_folder(workspace_folder, &agent)),
            briefing: manual::briefing().to_string(),
            program: None,
            model: choice.model.clone(),
            effort: choice.effort.clone(),
        };
        blank_agent::open(&agent, start)
    });
    let Some(mut session) = opened else {
        let error = format!("This copy of Blank cannot run the AI named {agent}.");
        drop(pass);
        sessions.lock().unwrap().release();
        end(
            shared,
            db,
            person,
            turn,
            failed(TurnFailure::Agent, Some(error)),
        )
        .await;
        return;
    };
    let setup = keep_waiting_setup(db, person).await;
    let view = match view::write(
        db,
        &context,
        turn.id,
        workspace_folder,
        shared.on_machine(),
        setup,
        spoken,
    )
    .await
    {
        Ok(view) => view,
        Err(error) => {
            let reason = format!("{error:#}");
            tracing::error!(turn = turn.id, %reason, "the workspace could not be read for the request");
            drop(session);
            drop(pass);
            sessions.lock().unwrap().release();
            end(
                shared,
                db,
                person,
                turn,
                failed(TurnFailure::Agent, Some(reason)),
            )
            .await;
            return;
        }
    };
    let ending = if session.turn(TurnInput {
        said,
        context,
        view,
    }) {
        follow(
            shared,
            person,
            &mut session,
            &mut stop,
            &watch,
            turn.id,
            thread,
        )
        .await
    } else {
        // The session went away before it could be handed the request.
        None
    };
    // How the AI stands may explain a failed turn, or a completed one may mean a look that
    // was out of date has to be made again.
    let look_again = match ending.as_ref().map(|ending| &ending.how) {
        Some(How::Failed(TurnFailure::NotInstalled))
        | Some(How::Failed(TurnFailure::NotSignedIn)) => true,
        Some(How::Completed) => !shared.ai_ready(),
        _ => false,
    };
    // The turn is over, and so is the session's use of the tools. The session is kept or
    // let go of before the turn is marked over, so no new request can outrun the count.
    pass.turn(None);
    let reusable = ending.as_ref().is_some_and(|ending| ending.reusable);
    if reusable {
        let kept = Kept {
            session,
            pass,
            agent,
            choice,
            since: Instant::now(),
        };
        sessions.lock().unwrap().keep(thread, kept);
    } else {
        drop(session);
        drop(pass);
        sessions.lock().unwrap().release();
    }
    end(shared, db, person, turn, turn_end(ending)).await;
    if look_again {
        let shared = shared.clone();
        tokio::spawn(async move {
            shared.look_after_work(looked).await;
        });
    }
}

/// The folder a session with this AI runs in: a folder of its own under the workspace's
/// folder, or `None` when the workspace's folder is not known or the AI's name cannot name
/// one.
fn agent_folder(workspace: Option<&Path>, agent: &str) -> Option<PathBuf> {
    let workspace = workspace?;
    if agent.is_empty()
        || !agent
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return None;
    }
    Some(workspace.join("agents").join(agent))
}

/// Follows a turn until it is over, and keeps what the AI says it is doing. A stop that is
/// asked for meanwhile interrupts the AI. `None` when the session went away before it said
/// how the turn ended.
async fn follow(
    shared: &Shared,
    person: &Person,
    session: &mut Session,
    stop: &mut mpsc::UnboundedReceiver<()>,
    watch: &Notify,
    id: i64,
    thread: i64,
) -> Option<Ending> {
    let db = &person.database()?;
    // Once a stop was asked for: when the AI must have stopped by.
    let mut stop_by: Option<Instant> = None;
    loop {
        let quiet = async {
            match person.silence_deadline(id) {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            event = session.next() => {
                let event = event?;
                person.sign_of_life(shared, id);
                if let Some(ending) = heard(shared, db, person, id, thread, event).await {
                    return Some(ending);
                }
            }
            _ = watch.notified() => {}
            _ = quiet => person.judge_quiet(shared, id),
            told = stop.recv(), if stop_by.is_none() => match told {
                Some(()) => {
                    tracing::info!(turn = id, "a turn that runs is told to stop");
                    shared.end_file_turn(id);
                    session.interrupt();
                    stop_by = Some(Instant::now() + STOP_WAIT);
                }
                None => return None,
            },
            _ = tokio::time::sleep_until(stop_by.unwrap_or_else(Instant::now)), if stop_by.is_some() => {
                // The AI did not stop in time. The turn ends as stopped, and the session
                // is not used again.
                tracing::warn!(turn = id, "the AI did not stop in time");
                return Some(Ending {
                    how: How::Stopped,
                    words: None,
                    reusable: false,
                });
            }
        }
    }
}

/// Keeps what a session tells about its turn. Gives the ending once the turn is over.
async fn heard(
    shared: &Shared,
    db: &Database,
    person: &Person,
    id: i64,
    thread: i64,
    event: Event,
) -> Option<Ending> {
    match event {
        Event::Activity(activity) => {
            let activity = clip(activity, MOST_ACTIVITY);
            match db.set_turn_activity(id, Some(activity)).await {
                Ok(Some(turn)) => {
                    person.keep(turn);
                    shared.tell_person(person);
                }
                // The turn does not run any more. There is nothing to tell.
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(turn = id, reason = %format!("{error:#}"), "what a turn is doing could not be kept")
                }
            }
            None
        }
        Event::Named(name) => {
            if let Err(error) = db.name_thread(thread, name).await {
                tracing::warn!(thread, reason = %format!("{error:#}"), "the AI's name for a conversation could not be kept");
            }
            None
        }
        Event::Ended(ending) => Some(ending),
        Event::Alive => None,
    }
}

/// Ends a turn: keeps how it went, and tells the app.
async fn end(shared: &Shared, db: &Database, person: &Person, turn: Turn, how: TurnEnd) {
    person.end_silence(turn.id);
    // The AI's words are not logged, only how the turn ended.
    tracing::info!(
        turn = turn.id,
        state = how.state.code(),
        failure = how.failure.map_or("none", TurnFailure::code),
        "a turn is over"
    );
    // What the app is told if the database cannot keep the ending: the turn must not seem
    // to run on.
    let told = Turn {
        state: how.state,
        activity: None,
        summary: how.summary.clone(),
        failure: how.failure,
        error: how.error.clone(),
        ..turn
    };
    let kept = match db.end_turn(told.id, how).await {
        Ok(Some(kept)) => kept,
        Ok(None) => {
            tracing::warn!(turn = told.id, "a turn that ended was not running");
            told
        }
        Err(error) => {
            tracing::error!(turn = told.id, reason = %format!("{error:#}"), "how a turn ended could not be kept");
            told
        }
    };
    person.keep(kept);
    shared.tell_person(person);
    // The AI may have changed what the workspace holds.
    shared.recheck_people().await;
    shared.tell(Notice::Changed);
}

/// How a turn ended, as the database keeps it. `None` is a session that went away without
/// a word.
fn turn_end(ending: Option<Ending>) -> TurnEnd {
    match ending {
        Some(Ending {
            how: How::Completed,
            words,
            ..
        }) => TurnEnd {
            state: TurnState::Completed,
            summary: words.map(|words| clip(words, MOST_KEPT_WORDS)),
            failure: None,
            error: None,
        },
        Some(Ending {
            how: How::Stopped, ..
        }) => TurnEnd {
            state: TurnState::Stopped,
            summary: None,
            failure: None,
            error: None,
        },
        Some(Ending {
            how: How::Failed(failure),
            words,
            ..
        }) => failed(failure, words),
        None => failed(TurnFailure::Agent, Some(AI_GONE.to_string())),
    }
}

/// The ending of a turn that could not be done.
fn failed(failure: TurnFailure, error: Option<String>) -> TurnEnd {
    TurnEnd {
        state: TurnState::Failed,
        summary: None,
        failure: Some(failure),
        error: error.map(|error| clip(error, MOST_KEPT_WORDS)),
    }
}

/// The first `most` characters of a text.
fn clip(mut text: String, most: usize) -> String {
    if let Some((at, _)) = text.char_indices().nth(most) {
        text.truncate(at);
    }
    text
}
