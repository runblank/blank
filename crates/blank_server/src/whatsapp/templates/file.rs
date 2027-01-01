//! The sample files of a template that was made somewhere else. Meta has them, and they are
//! fetched the first time somebody needs them.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::Arc,
};

use anyhow::Context;
use blank_core::file_field::path_in;
use blank_db::{Database, WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::{Part, TemplateOf};
use blank_whatsapp::{FileRef, SampleFile, Template, TemplateAtMeta, rules::files::Attached};
use reqwest::Method;
use serde_json::json;

use super::row;
use crate::{
    shared::Shared,
    whatsapp::{files::new_place, meta::Meta, news, photo},
};

/// The most bytes a sample may have, which is what Meta takes for a PDF.
const MOST: usize = 100 * 1024 * 1024;

/// Fetches the files of a template that somebody looks at, when they aren't here yet.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>, db: &Database, asked: &TemplateOf) {
    let (shared, db, asked) = (shared.clone(), db.clone(), asked.clone());
    tokio::spawn(async move {
        let key = [asked.name.as_str(), asked.language.as_str()];
        let row = db.whatsapp_row::<WhatsAppTemplate>(WhatsAppBy::Person, &key);
        let fetched = match row.await {
            Ok(Some(row)) => here(&shared, &db, &row).await.map(drop),
            other => other.map(drop),
        };
        if let Err(error) = fetched {
            tracing::info!(reason = %format!("{error:#}"), "the files of a template were not fetched");
        }
    });
}

/// A template with its sample files, fetched from Meta when they aren't here. One that Meta
/// doesn't give stays as it was.
pub(in crate::whatsapp) async fn here(
    shared: &Arc<Shared>,
    db: &Database,
    row: &WhatsAppTemplate,
) -> anyhow::Result<Template> {
    let mut template = row::template(row);
    let Some(folder) = shared.folder() else {
        return Ok(template);
    };
    let missing = template.files().into_iter();
    let missing = missing.filter(|sample| !is_here(folder, sample.file));
    let missing: Vec<_> = missing.map(|sample| (sample.at, sample.goes)).collect();
    let (Some(id), false) = (&row.meta_id, missing.is_empty()) else {
        return Ok(template);
    };
    let Some(account) = db.whatsapp_account(WhatsAppBy::Blank).await? else {
        return Ok(template);
    };
    let addresses = addresses(shared, &account.id, id).await;
    let mut fetched = HashMap::new();
    for (at, goes) in missing {
        let Some(address) = addresses.get(&at) else {
            continue;
        };
        let Some(bytes) = shared.whatsapp.meta.fetch(address, MOST).await else {
            continue;
        };
        let (workspace, name) = (folder.to_path_buf(), row.name.clone());
        let put = tokio::task::spawn_blocking(move || put(&workspace, &name, goes, bytes));
        match put.await? {
            Ok(file) => drop(fetched.insert(at, file)),
            Err(error) => {
                tracing::info!(reason = %format!("{error:#}"), "a file of Meta's was not kept");
            }
        }
    }
    if fetched.is_empty() {
        return Ok(template);
    }
    let before = template.clone();
    fill_in(&mut template, &before, &fetched);
    let key = [row.name.as_str(), row.language.as_str()];
    let change = move |row: &mut WhatsAppTemplate| {
        let mut now = row::template(row);
        fill_in(&mut now, &before, &fetched);
        row::write(row, &now);
    };
    db.change_whatsapp_row(WhatsAppBy::Blank, &key, change)
        .await?;
    news::changed(shared, &[Part::Templates], None);
    Ok(template)
}

/// Puts the fetched files in, where nobody has put another one meanwhile.
fn fill_in(template: &mut Template, before: &Template, fetched: &HashMap<String, FileRef>) {
    let had = before.files();
    for SampleFile { at, file, .. } in template.files_mut() {
        let same = had.iter().any(|had| had.at == at && had.file == file);
        if let Some(fetched) = fetched.get(&at).filter(|_| same) {
            *file = fetched.clone();
        }
    }
}

/// Puts a file of Meta's with the others of WhatsApp.
fn put(workspace: &Path, name: &str, goes: Attached, bytes: Vec<u8>) -> anyhow::Result<FileRef> {
    let mut file = FileRef::default();
    let bytes = match goes {
        // Meta doesn't say which kind of picture it is.
        Attached::Photo | Attached::Sticker => {
            let photo = photo::fit(bytes).context("Meta's picture can't be read")?;
            file.name = format!("{name}.{}", photo.ending);
            file.mime = photo.mime.to_string();
            (file.width, file.height) = (Some(photo.width), Some(photo.height));
            photo.bytes
        }
        Attached::Video => {
            file.name = format!("{name}.mp4");
            file.mime = "video/mp4".to_string();
            bytes
        }
        Attached::Document => {
            file.name = format!("{name}.pdf");
            file.mime = "application/pdf".to_string();
            bytes
        }
    };
    file.size = bytes.len() as u64;
    let (folder, path) = new_place(workspace)?;
    fs::write(folder.join(&file.name), bytes)?;
    file.path = Some(format!("{path}/{}", file.name));
    Ok(file)
}

/// Whether every file of a template is here. Without them it can't be sent.
pub(in crate::whatsapp) fn all_here(shared: &Shared, template: &Template) -> bool {
    let files = template.files();
    shared
        .folder()
        .is_none_or(|folder| files.iter().all(|sample| is_here(folder, sample.file)))
}

fn is_here(workspace: &Path, file: &FileRef) -> bool {
    let at = file
        .path
        .as_deref()
        .and_then(|path| path_in(workspace, path));
    at.is_some_and(|at| at.is_file())
}

/// Where Meta has the files of the template with this id. The addresses end after a while, so
/// they are asked for right before.
async fn addresses(shared: &Arc<Shared>, account: &str, id: &str) -> BTreeMap<String, String> {
    let with = json!({ "fields": TemplateAtMeta::FIELDS });
    let said = match Meta::of(shared, account) {
        Ok(meta) => meta.ask(Method::GET, id, &with).await.ok(),
        Err(_) => None,
    };
    let template = said.as_ref().and_then(TemplateAtMeta::read);
    template.map(|template| template.files).unwrap_or_default()
}
