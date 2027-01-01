//! Which files an agent can name in a call: those in the workspace's `files` folder and in the
//! folder of the file the person has open, as for its other tools. Nothing else on the
//! computer.

use std::path::{Path, PathBuf};

use blank_core::file_field::path_in;
use blank_whatsapp::Refusal;
use serde_json::Value;

use crate::whatsapp::functions::{By, Work};

/// Refuses a call of an agent that names a file it may not use. Every text in the call is
/// looked at, so no function has to think of it. A person picks their files by hand.
pub(in crate::whatsapp) async fn may_use(work: &Work, with: &Value) -> Result<(), Vec<Refusal>> {
    let By::Agent { turn } = work.by else {
        return Ok(());
    };
    let mut named = Vec::new();
    files(with, "", work.shared.folder(), &mut named);
    if named.is_empty() {
        return Ok(());
    }
    let turn = work.shared.file_turn(turn);
    if let Some(turn) = &turn {
        turn.prepare(&work.db, work.person.admin()).await;
    }
    let refused = named
        .into_iter()
        .filter(|(_, file)| !turn.as_ref().is_some_and(|turn| turn.reaches(file)))
        .map(|(at, file)| {
            let file = file.display();
            let why = format!("There is no file {file} in the folders you may use.");
            Refusal::at(at, why).next("the full path of a file you may use: the guide on files")
        });
    match refused.collect::<Vec<_>>() {
        none if none.is_empty() => Ok(()),
        refused => Err(refused),
    }
}

/// Every text in here that leads to a file on this computer, with the field it stands in: a
/// full path, or one inside the workspace's `files` folder as a file field holds it.
fn files(value: &Value, at: &str, workspace: Option<&Path>, named: &mut Vec<(String, PathBuf)>) {
    match value {
        Value::String(text) => {
            let text = text.trim();
            let file = match Path::new(text).is_absolute() {
                true => Some(PathBuf::from(text)),
                false => workspace.and_then(|workspace| path_in(workspace, text)),
            };
            named.extend(
                file.filter(|file| file.is_file())
                    .map(|file| (at.to_string(), file)),
            );
        }
        Value::Array(things) => {
            for thing in things {
                files(thing, at, workspace, named);
            }
        }
        Value::Object(fields) => {
            for (name, value) in fields {
                let at = if at.is_empty() {
                    name.clone()
                } else {
                    format!("{at}.{name}")
                };
                files(value, &at, workspace, named);
            }
        }
        _ => {}
    }
}
