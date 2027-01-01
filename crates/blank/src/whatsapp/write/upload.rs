//! Files that somebody adds to a message: they are handed over to the workspace, part by part,
//! while the person goes on writing.

use std::{
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::Context as _;
use blank_protocol::{
    call,
    whatsapp::{FilePut, MOST_PART_BYTES},
};
use blank_whatsapp::FileRef;
use gpui::{App, AppContext, Entity, Task};

use crate::{mail_write::base64_encode, store::Store};

/// A file of this computer as messages name it, before the workspace has it.
pub fn local_file(path: &Path) -> Option<FileRef> {
    let about = path.metadata().ok().filter(|about| about.is_file())?;
    Some(FileRef {
        path: Some(path.to_str()?.to_string()),
        name: path.file_name()?.to_str()?.to_string(),
        size: about.len(),
        ..FileRef::default()
    })
}

/// Asks the person for one file.
pub fn choose_file(cx: &App) -> Task<Option<PathBuf>> {
    let asked = cx.prompt_for_paths(gpui::PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: None,
    });
    cx.background_spawn(async move { asked.await.ok()?.ok()??.pop() })
}

/// Hands what `source` holds over to the workspace and gives the file it became.
pub fn hand_over(
    store: &Entity<Store>,
    name: String,
    source: impl Read + Send + 'static,
    size: u64,
    cx: &App,
) -> Task<anyhow::Result<FileRef>> {
    let store = store.downgrade();
    cx.spawn(async move |cx| {
        let mut source = source;
        let (mut upload, mut sent) = (None, 0);
        loop {
            let read = cx.background_spawn(async move {
                let mut part = Vec::new();
                let read = source.by_ref().take(MOST_PART_BYTES).read_to_end(&mut part);
                read.map(|read| (source, base64_encode(&part), read as u64))
            });
            let (rest, bytes, read) = read.await?;
            source = rest;
            sent += read;
            let last = read < MOST_PART_BYTES || sent >= size;
            let part = FilePut {
                upload,
                name: name.clone(),
                bytes,
                last,
            };
            let taken = store
                .update(cx, |store, cx| {
                    store.whatsapp_ask::<call::WhatsAppFilePut>(part, cx)
                })?
                .context("the workspace is not open")?
                .await?;
            if last {
                return taken
                    .file
                    .context("the workspace has no file after the last part");
            }
            upload = Some(taken.upload);
        }
    })
}
