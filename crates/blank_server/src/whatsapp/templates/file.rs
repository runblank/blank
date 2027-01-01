//! The sample file at the top of a template that was made somewhere else. Meta has it, and it
//! is fetched the first time somebody needs it.

use std::{fs, path::Path, sync::Arc};

use anyhow::Context;
use blank_core::file_field::path_in;
use blank_db::{Database, WhatsAppBy, WhatsAppTemplate};
use blank_protocol::whatsapp::{Part, TemplateOf};
use blank_whatsapp::{FileRef, Header, TemplateAtMeta};
use reqwest::Method;
use serde_json::json;

use super::row;
use crate::{
    shared::Shared,
    whatsapp::{files::new_place, meta::Meta, news, photo},
};

/// The most bytes a sample may have, which is what Meta takes for a PDF.
const MOST: usize = 100 * 1024 * 1024;

/// Fetches the file of a template that somebody looks at, when it isn't here yet.
pub(in crate::whatsapp) fn opened(shared: &Arc<Shared>, db: &Database, asked: &TemplateOf) {
    let (shared, db, asked) = (shared.clone(), db.clone(), asked.clone());
    tokio::spawn(async move {
        let key = [asked.name.as_str(), asked.language.as_str()];
        let row = db.whatsapp_row::<WhatsAppTemplate>(WhatsAppBy::Person, &key);
        let fetched = match row.await {
            Ok(Some(row)) => of(&shared, &db, &row).await.map(drop),
            other => other.map(drop),
        };
        if let Err(error) = fetched {
            tracing::info!(reason = %format!("{error:#}"), "the file of a template was not fetched");
        }
    });
}

/// The file at the top of a template, fetched from Meta when it isn't here. Nothing when it
/// has none or Meta doesn't give it.
pub(in crate::whatsapp) async fn of(
    shared: &Arc<Shared>,
    db: &Database,
    row: &WhatsAppTemplate,
) -> anyhow::Result<Option<FileRef>> {
    let header = row::template(row).header;
    let (mime, ending) = match &header {
        Header::Image { .. } => ("image/jpeg", "jpg"),
        Header::Video { .. } | Header::Gif { .. } => ("video/mp4", "mp4"),
        Header::Document { .. } => ("application/pdf", "pdf"),
        _ => return Ok(None),
    };
    let Some(folder) = shared.folder() else {
        return Ok(None);
    };
    let had = header.file().cloned();
    if had.as_ref().is_some_and(|file| is_here(folder, file)) {
        return Ok(had);
    }
    let Some(id) = &row.meta_id else {
        return Ok(None);
    };
    let Some(account) = db.whatsapp_account(WhatsAppBy::Blank).await? else {
        return Ok(None);
    };
    let Some(bytes) = fetch(shared, &account.id, id).await else {
        return Ok(None);
    };
    let (workspace, name) = (folder.to_path_buf(), row.name.clone());
    let picture = matches!(header, Header::Image { .. });
    let put = tokio::task::spawn_blocking(move || {
        let mut file = FileRef {
            name: format!("{name}.{ending}"),
            mime: mime.to_string(),
            ..FileRef::default()
        };
        // Meta doesn't say which kind of picture it is.
        let bytes = match picture {
            true => {
                let photo = photo::fit(bytes).context("Meta's picture can't be read")?;
                file.name = format!("{name}.{}", photo.ending);
                file.mime = photo.mime.to_string();
                (file.width, file.height) = (Some(photo.width), Some(photo.height));
                photo.bytes
            }
            false => bytes,
        };
        file.size = bytes.len() as u64;
        let (folder, path) = new_place(&workspace)?;
        fs::write(folder.join(&file.name), bytes)?;
        file.path = Some(format!("{path}/{}", file.name));
        anyhow::Ok(file)
    });
    let file = put.await??;
    let (key, kept) = ([row.name.as_str(), row.language.as_str()], file.clone());
    let change = move |row: &mut WhatsAppTemplate| {
        let mut template = row::template(row);
        if let Header::Image { file }
        | Header::Video { file }
        | Header::Gif { file }
        | Header::Document { file } = &mut template.header
            && *file == had
        {
            *file = Some(kept);
            row::write(row, &template);
        }
    };
    db.change_whatsapp_row(WhatsAppBy::Blank, &key, change)
        .await?;
    news::changed(shared, &[Part::Templates], None);
    Ok(Some(file))
}

fn is_here(workspace: &Path, file: &FileRef) -> bool {
    let at = file
        .path
        .as_deref()
        .and_then(|path| path_in(workspace, path));
    at.is_some_and(|at| at.is_file())
}

/// What Meta has at the top of the template with this id. The address it gives ends after a
/// while, so it is asked for right before.
async fn fetch(shared: &Arc<Shared>, account: &str, id: &str) -> Option<Vec<u8>> {
    let meta = Meta::of(shared, account).ok()?;
    let with = json!({ "fields": TemplateAtMeta::FIELDS });
    let said = meta.ask(Method::GET, id, &with).await.ok()?;
    let address = TemplateAtMeta::read(&said)?.files.remove("header.file")?;
    shared.whatsapp.meta.fetch(&address, MOST).await
}
