//! Edits to a file with a time. The steps an AI prepared are tried on a copy, and when their
//! time has come they run on another copy that then takes the file's place as a whole. So the
//! file holds all of them or none.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::Context;
use blank_core::{PLAIN_REFUSAL_PREFIX, SheetRef, WHOLE_REASON_PREFIX, file_field::FILES_FOLDER};
use blank_db::{ActionEnd, Database, DecisionOutcome, DueAction, NewProposal, Stop};
use blank_editors::{
    FileKind,
    tools::ToolAnswer,
    whole::{FileCopy, NotReplaced, hash_of, is_open_elsewhere, replace},
};
use blank_protocol::{Notice, Progress};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{
    tell,
    tools::{at_takes, waits_until},
};
use crate::{
    files::{FileError, FileTurn, new_folder, only_to_read, own_file_name},
    files_web,
    person::Person,
    private_file,
    shared::Shared,
    tools::{Said, action_time, arguments, broke, card_takes, card_text, editor_failed, kind_of},
};

/// What stands in the steps for the path of the file.
const FILE: &str = "{file}";

/// How many steps one edit may have.
const MOST_STEPS: usize = 200;

/// How often a person's windows hear at most how far an edit is.
const TOLD_EVERY: Duration = Duration::from_secs(1);

/// How long an edit waits at most for the AI to be done with the file, and how often it looks.
const WAITS_FOR_AI: Duration = Duration::from_secs(60);
const LOOKS_EVERY: Duration = Duration::from_millis(500);

/// The folders in the workspace's own one: the files from before, by the action's number, and
/// the copies that are worked on.
const KEPT: &str = "actions/kept";
const WORK: &str = "actions/work";

/// An edit to a file, as its row keeps it.
#[derive(Serialize, Deserialize)]
struct FileEdit {
    kind: String,
    /// The file's full path, or its place inside the workspace's folder of files.
    path: String,
    steps: Vec<FileStep>,
    /// What the file held when the edit was prepared, and once it was made.
    hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<String>,
    /// The row that brought the file to somebody who reaches files only through their rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row: Option<FileRow>,
}

/// One step: a tool of the editor with what it takes.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileStep {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

/// The row a file is on, and the value that names the file there.
#[derive(Serialize, Deserialize)]
struct FileRow {
    at: SheetRef,
    value: String,
}

/// Why an edit, or taking one back, didn't go through. The file is as it was.
enum Ended {
    /// A reason for the person, as the row keeps it.
    Refused { why: String, again: bool },
    /// Blank itself could not do its part.
    Broke(anyhow::Error),
}

impl From<anyhow::Error> for Ended {
    fn from(error: anyhow::Error) -> Ended {
        Ended::Broke(error)
    }
}

/// A reason that says everything by itself.
fn whole(why: String, again: bool) -> Ended {
    let why = format!("{WHOLE_REASON_PREFIX}{why}");
    Ended::Refused { why, again }
}

fn has_changed(name: &str) -> Ended {
    let why = format!("{name} has changed since this was prepared. Ask for it again.");
    whole(why, false)
}

fn is_gone(name: &str) -> Ended {
    whole(format!("Blank can't find {name}."), true)
}

fn is_open(name: &str) -> Ended {
    whole(format!("{name} was open in another program."), true)
}

/// Why one of the steps didn't go through.
enum StepEnded {
    /// The editor said no, in its own words.
    No {
        step: usize,
        said: String,
    },
    Editor(FileError),
    /// A person stopped it after so many steps.
    Stopped(usize),
}

/// Why a file could not be read or replaced, in words.
fn from_disk(ended: NotReplaced, name: &str) -> Ended {
    match ended {
        NotReplaced::Changed => has_changed(name),
        NotReplaced::Open => is_open(name),
        NotReplaced::Gone => is_gone(name),
        NotReplaced::Disk(error) => {
            Ended::Broke(anyhow::Error::new(error).context("read or write a file"))
        }
    }
}

/// A copy of the file at `path` in the workspace's own folder.
async fn copy_of(
    workspace: &Path,
    path: &Path,
    number: i64,
) -> anyhow::Result<Result<FileCopy, NotReplaced>> {
    let (work, path) = (workspace.join(WORK), path.to_path_buf());
    tokio::task::spawn_blocking(move || {
        private_file::make_folder(&work)?;
        let folder = new_folder(&work, number).ok_or(io::ErrorKind::AlreadyExists);
        Ok(FileCopy::make(folder.map_err(io::Error::from)?, &path)?)
    })
    .await
    .context("copy a file")
}

/// Puts the file at `new` in the place of the one at `path`, when that still holds `held` and
/// no request to the AI has it open, which would save what it read before over it.
async fn put_in_place(
    shared: &Shared,
    new: PathBuf,
    path: PathBuf,
    held: String,
    keep: Option<PathBuf>,
) -> Result<(), Ended> {
    let name = name_of(&path);
    let lock = files_web::file_lock(&path);
    let _writes = lock.lock().await;
    if shared.file_in_use(&path) {
        return Err(is_open(&name));
    }
    let put = tokio::task::spawn_blocking(move || replace(&new, &path, &held, keep.as_deref()));
    let put = put.await.context("write a file")?;
    put.map_err(|ended| from_disk(ended, &name))
}

/// Waits until the AI is done with the file, or the action is told to stop.
async fn until_free(shared: &Shared, path: &Path, stop: &Stop) {
    let free = async {
        while shared.file_in_use(path) && !*stop.borrow() {
            tokio::time::sleep(LOOKS_EVERY).await;
        }
    };
    let _ = tokio::time::timeout(WAITS_FOR_AI, free).await;
}

fn name_of(path: &Path) -> String {
    own_file_name(&path.to_string_lossy()).to_string()
}

/// The action that runs the steps of an edit, and whether it was told to stop.
struct Running<'a> {
    shared: &'a Shared,
    db: &'a Database,
    due: &'a DueAction,
    stop: Stop,
}

impl Running<'_> {
    /// Keeps how many of the steps are over, and tells the person's windows.
    async fn moved_on(&self, done: usize, of: usize) {
        let progress = Progress {
            done: done as u32,
            of: of as u32,
            what: "steps".to_string(),
        };
        let progress = json!(progress).to_string();
        if let Err(error) = self.db.action_moved_on(self.due, progress).await {
            tracing::warn!(reason = %format!("{error:#}"), "how far an action is was not kept");
        }
        tell(self.shared, &self.due.person, Notice::Scheduled);
    }
}

/// Runs the steps on the copy, one after the other. The action that does it can be stopped
/// between two of them.
async fn run_steps(
    kind: FileKind,
    steps: &[FileStep],
    copy: &FileCopy,
    action: Option<&Running<'_>>,
) -> Result<(), StepEnded> {
    let editor = Arc::new(FileTurn::in_folder(Some(copy.folder().to_path_buf())));
    let path = copy.file().to_string_lossy().into_owned();
    let mut went = Ok(());
    let mut told = None::<Instant>;
    for (at, step) in steps.iter().enumerate() {
        if let Some(action) = action
            && told.is_none_or(|told| told.elapsed() >= TOLD_EVERY)
        {
            told = Some(Instant::now());
            action.moved_on(at, steps.len()).await;
        }
        if action.is_some_and(|action| *action.stop.borrow()) {
            went = Err(StepEnded::Stopped(at));
            break;
        }
        let (program, tool) = (editor.clone(), step.tool.clone());
        let arguments = with_path(&step.arguments, &|text| {
            (text == FILE).then(|| path.clone())
        });
        let ran = tokio::task::spawn_blocking(move || program.call_tool(kind, &tool, arguments));
        match ran.await.unwrap_or(Err(FileError::Stopped)) {
            Ok(ToolAnswer {
                is_error: false, ..
            }) => {}
            Ok(ToolAnswer { text, .. }) => {
                // The person and the AI know the file, and not the copy.
                let said = text.replace(&path, &name_of(copy.file()));
                went = Err(StepEnded::No { step: at + 1, said });
                break;
            }
            Err(error) => {
                went = Err(StepEnded::Editor(error));
                break;
            }
        }
    }
    let _ = tokio::task::spawn_blocking(move || editor.end()).await;
    went
}

/// The same value with some of its texts replaced, wherever they stand in it.
fn with_path(value: &Value, other: &impl Fn(&str) -> Option<String>) -> Value {
    match value {
        Value::String(text) => other(text).map_or_else(|| value.clone(), Value::String),
        Value::Array(items) => items.iter().map(|item| with_path(item, other)).collect(),
        Value::Object(fields) => fields
            .iter()
            .map(|(name, item)| (name.clone(), with_path(item, other)))
            .collect(),
        _ => value.clone(),
    }
}

/// Where the file of an edit is for this person now, as long as they may still change it.
async fn find(
    shared: &Shared,
    person: &Person,
    db: &Database,
    edit: &FileEdit,
) -> Result<PathBuf, Ended> {
    let gone = || is_gone(own_file_name(&edit.path));
    let workspace = shared.folder().context("the workspace's folder")?;
    let path = Path::new(&edit.path);
    if files_web::on_machine() && !person.admin() {
        let row = edit.row.as_ref().ok_or_else(gone)?;
        let found = files_web::locate(db, workspace, &row.at, &row.value, false).await;
        let found = found.ok_or_else(gone)?;
        if !files_web::may_change(db, &found).await? {
            return Err(Ended::Refused {
                why: "permission denied for the file".to_string(),
                again: false,
            });
        }
        return Ok(found.path);
    }
    if path.is_absolute() && files_web::on_machine() {
        return Err(gone());
    }
    let path = workspace.join(FILES_FOLDER).join(path);
    path.is_file().then_some(path).ok_or_else(gone)
}

/// Makes a due edit as the person it runs as, and keeps how it went.
pub(super) async fn run_due(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    db: &Database,
    due: &DueAction,
    file: &str,
    stop: Stop,
) -> anyhow::Result<()> {
    let why = match make_edit(shared, person, db, due, file, stop).await {
        Ok(after) => return db.file_written(due, after).await.map(drop),
        Err(Ended::Refused { why, again }) => ActionEnd::Failed { why, again },
        Err(Ended::Broke(error)) => return Err(error),
    };
    db.action_ended(due, why).await.map(drop)
}

/// Makes the edit, and gives what the file holds then.
async fn make_edit(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    db: &Database,
    due: &DueAction,
    file: &str,
    stop: Stop,
) -> Result<String, Ended> {
    let edit: FileEdit = serde_json::from_str(file).context("read an edit to a file")?;
    let kind = FileKind::from_key(&edit.kind).context("the kind of a file")?;
    let name = own_file_name(&edit.path).to_string();
    let workspace = shared.folder().context("the workspace's folder")?;
    let path = find(shared, person, db, &edit).await?;
    if is_open_elsewhere(&path) {
        return Err(is_open(&name));
    }
    let copy = copy_of(workspace, &path, due.id).await?;
    let copy = copy.map_err(|error| from_disk(error, &name))?;
    if copy.held() != edit.hash {
        return Err(has_changed(&name));
    }

    let of = edit.steps.len();
    let action = Running {
        shared,
        db,
        due,
        stop,
    };
    let mut went = run_steps(kind, &edit.steps, &copy, Some(&action)).await;
    if went.is_ok() {
        until_free(shared, &path, &action.stop).await;
        if *action.stop.borrow() {
            went = Err(StepEnded::Stopped(of));
        }
    }
    went.map_err(|ended| match ended {
        StepEnded::Stopped(done) => {
            whole(format!("You stopped it after {done} of {of} steps."), true)
        }
        StepEnded::No { said, .. } => Ended::Refused {
            why: format!("{PLAIN_REFUSAL_PREFIX}{said}"),
            again: false,
        },
        StepEnded::Editor(error) => whole(editor_failed(kind, error), true),
    })?;

    let after = hash_of(copy.file()).map_err(|error| from_disk(error.into(), &name))?;
    let kept = workspace.join(KEPT);
    private_file::make_folder(&kept).context("make the folder for the files from before")?;
    let keep = kept.join(due.id.to_string());
    let new = copy.file().to_path_buf();
    put_in_place(shared, new, path, edit.hash, Some(keep)).await?;
    Ok(after)
}

/// Whether the file from before an action is still there.
pub(super) fn is_kept(shared: &Shared, id: i64) -> bool {
    let folder = shared.folder();
    folder.is_some_and(|folder| folder.join(KEPT).join(id.to_string()).is_file())
}

/// Puts the file from before an edit back, as long as nobody changed it since. Nothing when
/// the row isn't an edit that was made.
pub(super) async fn undo(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    db: &Database,
    id: i64,
) -> anyhow::Result<Option<DecisionOutcome>> {
    let Some(back) = db.take_file_back(id).await? else {
        return Ok(None);
    };
    let why = match put_back(shared, person, db, id, &back.file).await {
        Ok(()) => None,
        Err(Ended::Refused { why, .. }) => Some(why),
        Err(Ended::Broke(error)) => Some(format!("{error:#}")),
    };
    let outcome = db.file_taken_back(back, why).await?;
    // Others may have the file open.
    shared.tell(Notice::Changed);
    Ok(Some(outcome))
}

async fn put_back(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    db: &Database,
    id: i64,
    file: &str,
) -> Result<(), Ended> {
    let edit: FileEdit = serde_json::from_str(file).context("read an edit to a file")?;
    let name = own_file_name(&edit.path).to_string();
    let workspace = shared.folder().context("the workspace's folder")?;
    let path = find(shared, person, db, &edit).await?;
    let kept = workspace.join(KEPT).join(id.to_string());
    let after = edit.after.context("what the file held after the edit")?;
    let put = put_in_place(shared, kept.clone(), path, after, None).await;
    put.map_err(|ended| match ended {
        // Today has its own words for what can't be taken back any more.
        Ended::Refused { again: false, .. } => Ended::Refused {
            why: format!("{name} has changed since"),
            again: false,
        },
        other => other,
    })?;
    let _ = private_file::remove(&kept);
    Ok(())
}

/// Removes the files from before that nobody can go back to any more, and what was left of
/// work that broke off.
pub(super) async fn tidy(shared: &Shared, db: &Database) -> anyhow::Result<()> {
    let Some(workspace) = shared.folder() else {
        return Ok(());
    };
    let _ = fs::remove_dir_all(workspace.join(WORK));
    let kept = workspace.join(KEPT);
    let Ok(files) = fs::read_dir(&kept) else {
        return Ok(());
    };
    let ids: Vec<i64> = files
        .flatten()
        .filter_map(|file| file.file_name().to_str()?.parse().ok())
        .collect();
    let needed = db.files_to_keep(ids.clone()).await?;
    for id in ids.into_iter().filter(|id| !needed.contains(id)) {
        private_file::remove(&kept.join(id.to_string())).context("remove a file from before")?;
    }
    Ok(())
}

/// What the `propose_file` tool takes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProposeFileAsked {
    kind: String,
    steps: Vec<FileStep>,
    card: Value,
    at: String,
}

pub(crate) fn propose_file_takes() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": ["sheet", "word", "pdf"],
                "description": "The kind of file: sheet for Excel, word for Word, pdf for PDF.",
            },
            "steps": {
                "type": "array",
                "minItems": 1,
                "maxItems": MOST_STEPS,
                "description": "The calls of the editor's tools, in order: opening the file by \
                                its full path, the changes, and the save to the same path.",
                "items": {
                    "type": "object",
                    "properties": {
                        "tool": {
                            "type": "string",
                            "description": "The tool's name, as file_tools gave it.",
                        },
                        "arguments": {
                            "type": "object",
                            "description": "The arguments the tool takes.",
                        },
                    },
                    "required": ["tool", "arguments"],
                    "additionalProperties": false,
                },
            },
            "card": card_takes(),
            "at": at_takes(),
        },
        "required": ["kind", "steps", "card", "at"],
        "additionalProperties": false,
    })
}

/// Puts an edit to a file on Today, after trying it on a copy.
pub(crate) async fn propose_file(
    shared: &Shared,
    person: &Person,
    db: &Database,
    actor: &str,
    given: Value,
    turn: Option<i64>,
) -> Said {
    let asked: ProposeFileAsked = match arguments(given) {
        Ok(asked) => asked,
        Err(said) => return said,
    };
    let (kind, time, card) = match (
        kind_of(&asked.kind),
        action_time(db, Some(&asked.at), turn),
        card_text(&asked.card),
    ) {
        (Ok(kind), Ok(time), Ok(card)) => (kind, time, card),
        (Err(said), _, _) | (_, Err(said), _) | (_, _, Err(said)) => return said,
    };
    if asked.steps.is_empty() || asked.steps.len() > MOST_STEPS {
        return Said::no(format!(
            "An edit to a file has between 1 and {MOST_STEPS} steps. Nothing was prepared."
        ));
    }
    let (Some(state), Some(workspace), Some(time)) = (
        turn.and_then(|id| shared.file_turn(id)),
        shared.folder(),
        time,
    ) else {
        return Said::no(editor_failed(kind, FileError::Stopped));
    };
    state.prepare(db, person.admin()).await;
    let named = |may: &dyn Fn(&Path) -> bool| {
        let mut steps = asked.steps.iter();
        steps.find_map(|step| path_in(&step.arguments, may))
    };
    if let Some(copy) = named(&|path| state.is_copy(path)) {
        let only = only_to_read(&name_of(&copy));
        return Said::no(format!("{only} Nothing was prepared."));
    }
    let Some(path) = named(&|path| state.may_use(path)) else {
        return Said::no(
            "The steps name no file you may use. The first one opens the file by its full path, \
             as file_tools gave it, and the file has to be there already. Nothing was prepared.",
        );
    };
    let same = |text: &str| {
        let there = Path::new(text).is_absolute();
        let there = there.then(|| fs::canonicalize(text).ok()).flatten();
        (there.as_ref() == Some(&path)).then(|| FILE.to_string())
    };
    let steps: Vec<FileStep> = asked
        .steps
        .iter()
        .map(|step| FileStep {
            tool: step.tool.clone(),
            arguments: with_path(&step.arguments, &same),
        })
        .collect();
    let hash = match try_steps(workspace, &path, kind, &steps, turn.unwrap_or_default()).await {
        Ok(hash) => hash,
        Err(said) => return said,
    };
    let files = fs::canonicalize(workspace.join(FILES_FOLDER)).unwrap_or_default();
    let inside = path.strip_prefix(&files).ok().map(|inside| {
        let parts = inside.iter().map(|part| part.to_string_lossy());
        parts.collect::<Vec<_>>().join("/")
    });
    let edit = FileEdit {
        kind: kind.key().to_string(),
        path: inside.unwrap_or_else(|| path.to_string_lossy().into_owned()),
        steps,
        hash,
        after: None,
        row: state.row_of(&path).map(|(at, value)| FileRow { at, value }),
    };
    let proposal = NewProposal {
        card,
        changes: "[]".to_string(),
        held: false,
        time: Some(time),
        file: Some(json!(edit).to_string()),
    };
    match db.add_proposal(actor, proposal).await {
        Ok(_) => Said::changed(format!(
            "Every step works on a copy of the file. {}",
            waits_until(db, time.at)
        )),
        Err(error) => broke(error),
    }
}

/// The first text in there that is the full path of a file `may` says yes to.
fn path_in(value: &Value, may: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    match value {
        Value::String(text) if Path::new(text).is_absolute() => fs::canonicalize(text)
            .ok()
            .filter(|path| path.is_file() && may(path)),
        Value::Array(items) => items.iter().find_map(|item| path_in(item, may)),
        Value::Object(fields) => fields.values().find_map(|item| path_in(item, may)),
        _ => None,
    }
}

/// Runs the steps on a copy that is thrown away, and gives what the file holds now.
async fn try_steps(
    workspace: &Path,
    path: &Path,
    kind: FileKind,
    steps: &[FileStep],
    turn: i64,
) -> Result<String, Said> {
    let copy = copy_of(workspace, path, turn).await.map_err(broke)?;
    let copy = copy.map_err(|ended| match from_disk(ended, &name_of(path)) {
        Ended::Broke(error) => broke(error),
        Ended::Refused { why, .. } => {
            Said::no(why.trim_start_matches(PLAIN_REFUSAL_PREFIX).to_string())
        }
    })?;
    let went = run_steps(kind, steps, &copy, None).await;
    went.map_err(|ended| match ended {
        StepEnded::No { step, said } => Said::no(format!(
            "Step {step} ({}) doesn't work on a copy of the file, so nothing was prepared: {said}",
            steps.get(step - 1).map_or("", |step| step.tool.as_str()),
        )),
        StepEnded::Editor(error) => Said::no(editor_failed(kind, error)),
        StepEnded::Stopped(_) => Said::no(editor_failed(kind, FileError::Stopped)),
    })?;
    match hash_of(copy.file()) {
        Ok(after) if after == copy.held() => Err(Said::no(
            "The steps change nothing in the file: the last one has to save it to its own path. \
             Nothing was prepared.",
        )),
        Ok(_) => Ok(copy.held().to_string()),
        Err(error) => Err(broke(anyhow::Error::new(error).context("read a file"))),
    }
}
