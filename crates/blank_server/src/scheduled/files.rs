//! Edits to a file with a time. The steps an AI prepared are tried on a copy, and when their
//! time has come they run on another copy that then takes the file's place as a whole. So the
//! file holds all of them or none.

use std::{
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

use anyhow::Context;
use blank_core::{PLAIN_REFUSAL_PREFIX, WHOLE_REASON_PREFIX, file_field::FILES_FOLDER};
use blank_db::{ActionEnd, Database, DueAction};
use blank_editors::{
    FileKind,
    tools::ToolAnswer,
    whole::{FileCopy, NotReplaced, hash_of, is_open_elsewhere, replace},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    files::{FileError, FileTurn, new_folder, own_file_name},
    files_web,
    person::Person,
    private_file,
    shared::Shared,
    tools::editor_failed,
};

/// What stands in the steps for the path of the file.
const FILE: &str = "{file}";

/// The folder in the workspace's own one with the copies that are worked on.
const WORK: &str = "actions/work";

/// An edit to a file, as its row keeps it.
#[derive(Serialize, Deserialize)]
struct FileEdit {
    kind: String,
    /// The file's full path, or its place inside the workspace's folder of files.
    path: String,
    steps: Vec<FileStep>,
    /// What the file held when the edit was prepared.
    hash: String,
}

/// One step: a tool of the editor with what it takes.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileStep {
    tool: String,
    #[serde(default)]
    arguments: Value,
}

/// Why an edit didn't go through. The file is as it was.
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
    No(String),
    Editor(FileError),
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

/// Puts the file at `new` in the place of the one at `path`, when that still holds `held`.
async fn put_in_place(new: PathBuf, path: PathBuf, held: String) -> Result<(), Ended> {
    let name = name_of(&path);
    let lock = files_web::file_lock(&path);
    let _writes = lock.lock().await;
    let put = tokio::task::spawn_blocking(move || replace(&new, &path, &held, None));
    let put = put.await.context("write a file")?;
    put.map_err(|ended| from_disk(ended, &name))
}

fn name_of(path: &Path) -> String {
    own_file_name(&path.to_string_lossy()).to_string()
}

/// Runs the steps on the copy, one after the other.
async fn run_steps(kind: FileKind, steps: &[FileStep], copy: &FileCopy) -> Result<(), StepEnded> {
    let editor = Arc::new(FileTurn::in_folder(Some(copy.folder().to_path_buf())));
    let path = copy.file().to_string_lossy().into_owned();
    let mut went = Ok(());
    for step in steps {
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
                went = Err(StepEnded::No(said));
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

/// Where the file of an edit is for this person now. `None` when it is not there for them.
fn find(shared: &Shared, person: &Person, edit: &FileEdit) -> Option<PathBuf> {
    let workspace = shared.folder()?;
    let path = Path::new(&edit.path);
    if files_web::on_machine() && !person.admin() {
        return None;
    }
    if path.is_absolute() && files_web::on_machine() {
        return None;
    }
    let path = workspace.join(FILES_FOLDER).join(path);
    path.is_file().then_some(path)
}

/// Makes a due edit as the person it runs as, and keeps how it went.
pub(super) async fn run_due(
    shared: &Arc<Shared>,
    person: &Arc<Person>,
    db: &Database,
    due: &DueAction,
    file: &str,
) -> anyhow::Result<()> {
    let why = match make_edit(shared, person, due, file).await {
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
    due: &DueAction,
    file: &str,
) -> Result<String, Ended> {
    let edit: FileEdit = serde_json::from_str(file).context("read an edit to a file")?;
    let kind = FileKind::from_key(&edit.kind).context("the kind of a file")?;
    let name = own_file_name(&edit.path).to_string();
    let workspace = shared.folder().context("the workspace's folder")?;
    let found = find(shared, person, &edit);
    let path = found.ok_or_else(|| is_gone(&name))?;
    if is_open_elsewhere(&path) {
        return Err(is_open(&name));
    }
    let copy = copy_of(workspace, &path, due.id).await?;
    let copy = copy.map_err(|error| from_disk(error, &name))?;
    if copy.held() != edit.hash {
        return Err(has_changed(&name));
    }

    let went = run_steps(kind, &edit.steps, &copy).await;
    went.map_err(|ended| match ended {
        StepEnded::No(said) => Ended::Refused {
            why: format!("{PLAIN_REFUSAL_PREFIX}{said}"),
            again: false,
        },
        StepEnded::Editor(error) => whole(editor_failed(kind, error), true),
    })?;

    let after = hash_of(copy.file()).map_err(|error| from_disk(error.into(), &name))?;
    put_in_place(copy.file().to_path_buf(), path, edit.hash).await?;
    Ok(after)
}
