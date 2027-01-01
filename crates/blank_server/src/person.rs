//! One person's own part of what the server holds: their notices and the windows they
//! have open.
use crate::shared::{
    KEPT_TURNS, QUIET_AFTER, Shared, Signs, StepTicked, is_quiet, rank, unix_secs,
};
use crate::tried::TriedChanges;
use blank_core::{Turn, TurnPreview, TurnState};
use blank_db::Database;
use blank_protocol::{
    AccountStanding, LookAt, LookContent, LookSize, Notice, PictureAnswer, PictureAsked,
};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::sync::{Notify, broadcast, oneshot};
/// How many notices a connection may fall behind before it is told to read everything
/// again.
const NOTICE_ROOM: usize = 64;
/// How long the server waits for a window to draw a picture.
const PICTURE_WAIT: Duration = Duration::from_secs(15);
/// What a picture request says when no window of this person is open.
const NO_WINDOW: &str = "No window of Blank is open, so there is no picture.";
/// One person's part of the server.
pub(crate) struct Person {
    /// The login this person works as in Postgres.
    login: String,
    /// Whether the machine has turned this person away or their login is gone.
    revoked: AtomicBool,
    /// The database handle that reads and changes as this person, once the workspace is open.
    db: RwLock<Option<Database>>,
    /// Whether this person is the workspace's owner.
    owner: bool,
    /// Whether this person may ask the AI.
    ai_allowed: AtomicBool,
    /// Whether this person is the workspace's admin.
    admin: AtomicBool,
    /// How signing in as this person stands.
    account: Mutex<AccountStanding>,
    /// What is said to this person's windows.
    notices: broadcast::Sender<Notice>,
    /// The pictures the server waits for one of their windows to draw, by request id.
    pictures: Mutex<HashMap<u64, oneshot::Sender<PictureAnswer>>>,
    /// The number the next picture request gets. It counts up from 1.
    next_picture: AtomicU64,
    /// The work asked of the AI, as the app is told it: what is not over and the last of
    /// what is, oldest first.
    pub(crate) turns: Mutex<Vec<Turn>>,
    /// What the server knows of the signs of life of the turns that run, by turn id.
    pub(crate) signs: Mutex<HashMap<i64, Signs>>,
    /// The changes that passed their trial, kept for a short time.
    tried: TriedChanges,
    /// When one of their windows last said anything.
    heard: Mutex<Option<Instant>>,
    /// Asks their windows for a sign that they are there.
    asked: Notify,
}
impl Person {
    /// An empty part with its own notices.
    pub(crate) fn new(login: &str, owner: bool) -> Person {
        let (notices, _) = broadcast::channel(NOTICE_ROOM);
        Person {
            login: login.to_string(),
            revoked: AtomicBool::new(false),
            db: RwLock::new(None),
            owner,
            ai_allowed: AtomicBool::new(true),
            admin: AtomicBool::new(true),
            account: Mutex::new(AccountStanding::NotAsked),
            notices,
            pictures: Mutex::new(HashMap::new()),
            next_picture: AtomicU64::new(1),
            turns: Mutex::new(Vec::new()),
            signs: Mutex::new(HashMap::new()),
            tried: TriedChanges::new(),
            heard: Mutex::new(None),
            asked: Notify::new(),
        }
    }
    /// Notes that one of their windows said something.
    pub(crate) fn note_heard(&self) {
        *self.heard.lock().unwrap() = Some(Instant::now());
    }
    /// When one of their windows last said anything, if ever.
    pub(crate) fn heard(&self) -> Option<Instant> {
        *self.heard.lock().unwrap()
    }
    /// Asks all their windows for a sign that they are there. Their answers are heard.
    pub(crate) fn ask_for_sign(&self) {
        self.asked.notify_waiters();
    }
    /// Waits until their windows are asked for a sign.
    pub(crate) async fn asked_for_sign(&self) {
        self.asked.notified().await;
    }
    /// The login this person works as in Postgres.
    pub(crate) fn login(&self) -> &str {
        &self.login
    }
    /// Whether this person was turned away or their login is gone.
    pub(crate) fn revoked(&self) -> bool {
        self.revoked.load(Ordering::Acquire)
    }
    /// Marks this person as turned away. Says whether it changed.
    pub(crate) fn revoke(&self) -> bool {
        !self.revoked.swap(true, Ordering::AcqRel)
    }
    /// Whether this person is the workspace's owner.
    pub(crate) fn is_owner(&self) -> bool {
        self.owner
    }
    /// The database handle that works as this person, once it is open.
    pub(crate) fn database(&self) -> Option<Database> {
        self.db.read().unwrap().clone()
    }
    /// How signing in as this person stands.
    pub(crate) fn stored_account(&self) -> AccountStanding {
        self.account.lock().unwrap().clone()
    }
    /// Keeps how signing in as this person stands, and says whether it changed.
    pub(crate) fn set_account(&self, account: AccountStanding) -> bool {
        let mut known = self.account.lock().unwrap();
        let changed = *known != account;
        *known = account;
        changed
    }
    /// Keeps `db` as the handle that works as this person.
    pub(crate) fn set_database(&self, db: Database) {
        *self.db.write().unwrap() = Some(db);
    }
    /// Whether this person may ask the AI.
    pub(crate) fn ai_allowed(&self) -> bool {
        self.ai_allowed.load(Ordering::Acquire)
    }
    /// Whether this person is the workspace's admin.
    pub(crate) fn admin(&self) -> bool {
        self.admin.load(Ordering::Acquire)
    }
    /// Keeps whether this person may ask the AI and is the admin, and says whether either changed.
    pub(crate) fn set_flags(&self, ai_allowed: bool, admin: bool) -> bool {
        let was_allowed = self.ai_allowed.swap(ai_allowed, Ordering::AcqRel);
        let was_admin = self.admin.swap(admin, Ordering::AcqRel);
        was_allowed != ai_allowed || was_admin != admin
    }
    /// Keeps the work asked of the AI as the app is told it, oldest first.
    pub(crate) fn replace_turns(&self, turns: Vec<Turn>) {
        *self.turns.lock().unwrap() = turns;
    }
    /// The work asked of the AI, as the app is told it.
    pub(crate) fn turns(&self) -> Vec<Turn> {
        self.turns.lock().unwrap().clone()
    }
    /// Sets the plan of the turn with this id, keeping the tick of a step whose name was
    /// done before. Says whether such a turn was found.
    pub(crate) fn set_plan(&self, id: i64, names: Vec<String>) -> bool {
        let mut turns = self.turns.lock().unwrap();
        match turns.iter_mut().find(|turn| turn.id == id) {
            Some(turn) => {
                turn.set_plan(names);
                true
            }
            None => false,
        }
    }
    /// The preview of the turn with this id, when it has one.
    pub(crate) fn turn_preview(&self, id: i64) -> Option<TurnPreview> {
        self.turns
            .lock()
            .unwrap()
            .iter()
            .find(|turn| turn.id == id)
            .and_then(|turn| turn.preview.as_deref().cloned())
    }
    /// Puts `preview` on the turn with this id. Says whether such a turn was found.
    pub(crate) fn set_preview(&self, id: i64, preview: TurnPreview) -> bool {
        let mut turns = self.turns.lock().unwrap();
        match turns.iter_mut().find(|turn| turn.id == id) {
            Some(turn) => {
                turn.preview = Some(Box::new(preview));
                true
            }
            None => false,
        }
    }
    /// Begins watching the silence of the turn with this id as it starts to run. Gives what
    /// wakes the watcher when a sign of life comes.
    pub(crate) fn begin_silence(&self, turn: i64) -> Arc<Notify> {
        let woken = Arc::new(Notify::new());
        let signs = Signs {
            last: Instant::now(),
            at: unix_secs(),
            open: 0,
            woken: woken.clone(),
        };
        self.signs.lock().unwrap().insert(turn, signs);
        woken
    }
    /// Stops watching the silence of the turn with this id once it is over.
    pub(crate) fn end_silence(&self, turn: i64) {
        self.signs.lock().unwrap().remove(&turn);
    }
    /// Notes a sign of life from the turn's AI: every event its session tells, and every
    /// call to Blank's tools from its session when it begins and when it ends. The turn is
    /// no longer quiet, and the app is told when it was.
    pub(crate) fn sign_of_life(&self, shared: &Shared, turn: i64) {
        self.note_life(shared, turn, |_| {});
    }
    /// Notes that a call to one of Blank's tools from the turn's session began. While a call
    /// is open the turn is not quiet.
    pub(crate) fn tool_call_begins(&self, shared: &Shared, turn: i64) {
        self.note_life(shared, turn, |signs| signs.open += 1);
    }
    /// Notes that a call to one of Blank's tools from the turn's session ended.
    pub(crate) fn tool_call_ends(&self, shared: &Shared, turn: i64) {
        self.note_life(shared, turn, |signs| {
            signs.open = signs.open.saturating_sub(1)
        });
    }
    /// Notes a sign of life of the running turn with this id, with `change` to its open tool
    /// calls, and wakes whoever watches its silence.
    fn note_life(&self, shared: &Shared, turn: i64, change: impl FnOnce(&mut Signs)) {
        let was_quiet = {
            let mut turns = self.turns.lock().unwrap();
            let Some(known) = turns.iter_mut().find(|known| known.id == turn) else {
                return;
            };
            if known.state != TurnState::Running {
                return;
            }
            let mut all = self.signs.lock().unwrap();
            let Some(signs) = all.get_mut(&turn) else {
                return;
            };
            change(signs);
            signs.last = Instant::now();
            signs.at = unix_secs();
            let was_quiet = known.quiet.take().is_some();
            signs.woken.notify_one();
            was_quiet
        };
        if was_quiet {
            tracing::info!(turn, "a turn's AI showed a sign of life");
            shared.tell_status();
        }
    }
    /// When the running turn with this id is next to be judged quiet, or `None` while it is
    /// already quiet, has a call to Blank's tools open, or is not running.
    pub(crate) fn silence_deadline(&self, turn: i64) -> Option<Instant> {
        let turns = self.turns.lock().unwrap();
        let known = turns.iter().find(|known| known.id == turn)?;
        if known.state != TurnState::Running || known.quiet.is_some() {
            return None;
        }
        let signs = self.signs.lock().unwrap();
        let signs = signs.get(&turn)?;
        if signs.open > 0 {
            None
        } else {
            Some(signs.last + QUIET_AFTER)
        }
    }
    /// Makes the turn with this id quiet if no sign of life came for a while and no call to
    /// Blank's tools is open, and tells the app.
    pub(crate) fn judge_quiet(&self, shared: &Shared, turn: i64) {
        let at = {
            let mut turns = self.turns.lock().unwrap();
            let Some(known) = turns.iter_mut().find(|known| known.id == turn) else {
                return;
            };
            if known.state != TurnState::Running || known.quiet.is_some() {
                return;
            }
            let all = self.signs.lock().unwrap();
            let Some(signs) = all.get(&turn) else {
                return;
            };
            if !is_quiet(signs.last, Instant::now(), signs.open) {
                return;
            }
            let at = signs.at;
            known.quiet = Some(at);
            at
        };
        tracing::info!(turn, quiet = at, "a turn's AI has gone quiet");
        shared.tell_status();
    }
    /// Marks step `step`, counted from 1, of the plan of the turn with this id done. Says
    /// what it did.
    pub(crate) fn tick_step(&self, id: Option<i64>, step: i64) -> StepTicked {
        let Some(id) = id else {
            return StepTicked::NoPlan;
        };
        let mut turns = self.turns.lock().unwrap();
        let Some(turn) = turns.iter_mut().find(|turn| turn.id == id) else {
            return StepTicked::NoPlan;
        };
        if turn.steps.is_empty() {
            return StepTicked::NoPlan;
        }
        if step < 1 {
            return StepTicked::NoSuchStep;
        }
        let Some(at) = usize::try_from(step - 1)
            .ok()
            .filter(|at| *at < turn.steps.len())
        else {
            return StepTicked::NoSuchStep;
        };
        turn.steps[at].done = true;
        StepTicked::Ticked
    }
    /// Keeps a turn as it stands now, for the app to be told. A turn never goes back: news
    /// that is older than what is known is passed over. Of the turns that are over only the
    /// last few are kept.
    pub(crate) fn keep(&self, turn: Turn) {
        let mut turns = self.turns.lock().unwrap();
        let mut turn = turn;
        let over = turn.state.is_over();
        if over {
            turn.quiet = None;
        }
        match turns.iter().position(|known| known.id >= turn.id) {
            Some(at) if turns[at].id == turn.id => {
                if rank(turn.state) >= rank(turns[at].state) {
                    turn.keep_server_side(&turns[at]);
                    if over {
                        turn.quiet = None;
                    }
                    turns[at] = turn;
                }
            }
            Some(at) => turns.insert(at, turn),
            None => turns.push(turn),
        }
        let mut over = turns.iter().filter(|turn| turn.state.is_over()).count();
        turns.retain(|turn| {
            let goes = turn.state.is_over() && over > KEPT_TURNS as usize;
            if goes {
                over -= 1;
            }
            !goes
        });
    }
    /// The changes that passed their trial, kept for a short time.
    pub(crate) fn tried(&self) -> &TriedChanges {
        &self.tried
    }
    /// Says something to this person's windows. With none open, nobody hears it.
    pub(crate) fn tell(&self, notice: Notice) {
        let _ = self.notices.send(notice);
    }
    /// What the server says to this person's windows from now on.
    pub(crate) fn notices(&self) -> broadcast::Receiver<Notice> {
        self.notices.subscribe()
    }
    /// Asks a window to draw a picture, and waits at most fifteen seconds for its answer.
    pub(crate) async fn ask_picture(
        &self,
        screen: LookAt,
        content: LookContent,
        size: Option<LookSize>,
    ) -> Result<PictureAnswer, String> {
        let id = self.next_picture.fetch_add(1, Ordering::Relaxed);
        let (waiting, answer) = oneshot::channel();
        self.pictures.lock().unwrap().insert(id, waiting);
        let asked = PictureAsked {
            id,
            screen,
            content,
            size,
        };
        if self.notices.send(Notice::Picture(Box::new(asked))).is_err() {
            self.pictures.lock().unwrap().remove(&id);
            return Err(NO_WINDOW.to_string());
        }
        match tokio::time::timeout(PICTURE_WAIT, answer).await {
            Ok(Ok(answer)) => Ok(answer),
            _ => {
                self.pictures.lock().unwrap().remove(&id);
                Err("No window of Blank answered in time, so there is no picture.".to_string())
            }
        }
    }
    /// Takes a window's answer to a picture the server asked for. An answer to a request
    /// that already gave up is dropped.
    pub(crate) fn picture_answer(&self, answer: PictureAnswer) {
        let waiting = self.pictures.lock().unwrap().remove(&answer.id);
        if let Some(waiting) = waiting {
            let _ = waiting.send(answer);
        }
    }
}
