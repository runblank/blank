//! The files of messages: their pictures in a chat, and opening and saving them.

use std::{
    collections::{HashMap, VecDeque},
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::Context as _;
use blank_protocol::{call, whatsapp::FileOf};
use blank_whatsapp::FileRef;
use gpui::{App, Context, Entity, EventEmitter, ImageSource, RenderImage, Task, prelude::*};

use super::small_picture::{IN_BUBBLE, picture_to_fill};
use crate::{
    cloud_file::make_private,
    mail_thread_format::{decode_base64, safe_file_name},
    new_file::dialog_folder,
    store::{Store, state_folder},
};

/// How many pictures are kept. More than a window ever shows at once.
const MOST_PICTURES: usize = 120;
/// How long a file that was opened stays in its folder.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// What came of opening or saving a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileEvent {
    Saved,
    Failed,
}

/// The files of the messages of a workspace.
pub struct Files {
    store: Option<Entity<Store>>,
    /// The pictures by where their file lies. Empty while one is on its way, and when its
    /// file can't be drawn.
    pictures: HashMap<String, Option<Arc<RenderImage>>>,
    /// The same, the one asked for first in front.
    order: VecDeque<String>,
    /// How many dots across and down a picture has to fill at most.
    fills: (f32, f32),
}

impl EventEmitter<FileEvent> for Files {}

impl Files {
    pub fn new(store: Option<Entity<Store>>) -> Self {
        Self {
            store,
            pictures: HashMap::new(),
            order: VecDeque::new(),
            fills: IN_BUBBLE,
        }
    }

    /// Keeps the pictures as large as a place of `width` by `height` needs them on a fine
    /// screen, when that isn't the one in a bubble.
    pub fn filling(mut self, width: f32, height: f32) -> Self {
        self.fills = (width * 2.0, height * 2.0);
        self
    }

    /// The picture of `file`, when it is here. Otherwise it is fetched, once.
    pub fn picture(this: &Entity<Self>, file: &FileRef, cx: &App) -> Option<ImageSource> {
        if let Some(found) = this.read(cx).pictures.get(file.path.as_ref()?) {
            return found.clone().map(ImageSource::Render);
        }
        let (this, file) = (this.downgrade(), file.clone());
        cx.spawn(async move |cx| {
            this.update(cx, |this, cx| this.fetch_picture(file, cx))
                .ok();
        })
        .detach();
        None
    }

    fn fetch_picture(&mut self, file: FileRef, cx: &mut Context<Self>) {
        let Some(path) = file.path.clone() else {
            return;
        };
        if self.pictures.contains_key(&path) {
            return;
        }
        self.pictures.insert(path.clone(), None);
        self.order.push_back(path.clone());
        while self.order.len() > MOST_PICTURES {
            let oldest = self.order.pop_front();
            if let Some(Some(old)) = oldest.and_then(|path| self.pictures.remove(&path)) {
                cx.drop_image(old, None);
            }
        }
        let (bytes, fills) = (self.read(path.clone(), cx), self.fills);
        cx.spawn(async move |this, cx| {
            let bytes = bytes.await.ok()?;
            let drawn = cx.background_spawn(async move { picture_to_fill(fills, &bytes) });
            let picture = drawn.await?;
            this.update(cx, |this, cx| {
                if let Some(place) = this.pictures.get_mut(&path) {
                    *place = Some(picture);
                    cx.notify();
                }
            })
            .ok()
        })
        .detach();
    }

    fn read(&self, path: String, cx: &App) -> Task<anyhow::Result<Vec<u8>>> {
        match &self.store {
            Some(store) => read_file(store, path, cx),
            None => Task::ready(Err(anyhow::anyhow!("the workspace is not open"))),
        }
    }
}

/// Reads a whole file of a message, part by part.
pub fn read_file(store: &Entity<Store>, path: String, cx: &App) -> Task<anyhow::Result<Vec<u8>>> {
    let store = store.clone();
    cx.spawn(async move |cx| {
        let mut bytes = Vec::new();
        loop {
            let asked = FileOf {
                path: path.clone(),
                from: bytes.len() as u64,
            };
            let part = cx
                .update(|cx| {
                    let store = store.read(cx);
                    store.whatsapp_ask::<call::WhatsAppFile>(asked, cx)
                })
                .context("the workspace is not open")?
                .await?;
            let more = decode_base64(&part.bytes).context("the part can't be read")?;
            let is_last = more.is_empty() || (bytes.len() + more.len()) as u64 >= part.size;
            bytes.extend(more);
            if is_last {
                return Ok(bytes);
            }
        }
    })
}

impl Files {
    /// Opens a picture, a video or a sound with the program of the computer for it. Anything
    /// else a customer sent is saved where the person says, and never opened by Blank.
    pub fn open(&mut self, file: FileRef, cx: &mut Context<Self>) {
        let opened = file.path.as_ref().zip(ending(&file.mime));
        let Some((path, ending)) = opened else {
            self.save(file, cx);
            return;
        };
        let Some(folder) = state_folder().map(|folder| folder.join("whatsapp-opened")) else {
            cx.emit(FileEvent::Failed);
            return;
        };
        let bytes = self.read(path.clone(), cx);
        let target = folder.join(format!("{:016x}.{ending}", rand::random::<u64>()));
        cx.spawn(async move |this, cx| {
            let written = async {
                let bytes = bytes.await?;
                let target = target.clone();
                cx.background_spawn(async move { put_for_opening(&folder, &target, &bytes) })
                    .await?;
                anyhow::Ok(())
            };
            let written = written.await;
            this.update(cx, |_, cx| match written {
                Ok(()) => cx.open_with_system(&target),
                Err(_) => cx.emit(FileEvent::Failed),
            })
            .ok();
        })
        .detach();
    }

    /// Asks where to save a file and writes it there.
    fn save(&mut self, file: FileRef, cx: &mut Context<Self>) {
        let Some(path) = file.path else {
            cx.emit(FileEvent::Failed);
            return;
        };
        let suggested = safe_file_name(&file.name);
        let asked = cx.prompt_for_new_path(&dialog_folder(), suggested.as_deref());
        cx.spawn(async move |this, cx| {
            let saved = async {
                let Some(target) = asked.await?? else {
                    return Ok(false);
                };
                let bytes = this.update(cx, |this, cx| this.read(path, cx))?.await?;
                cx.background_spawn(async move { fs::write::<PathBuf, _>(target, bytes) })
                    .await?;
                anyhow::Ok(true)
            };
            let saved = saved.await;
            this.update(cx, |_, cx| match saved {
                Ok(true) => cx.emit(FileEvent::Saved),
                Ok(false) => {}
                Err(_) => cx.emit(FileEvent::Failed),
            })
            .ok();
        })
        .detach();
    }
}

/// The ending of a file that a program of the computer may open, by what kind it is. The
/// name that came with it says nothing, because a customer chose it.
fn ending(mime: &str) -> Option<&'static str> {
    Some(match mime.split(';').next()?.trim() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "video/3gpp" => "3gp",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/aac" => "aac",
        "audio/amr" => "amr",
        _ => return None,
    })
}

/// Writes a file that is opened right after into a private folder, and takes out those that
/// were opened long ago.
fn put_for_opening(folder: &Path, target: &Path, bytes: &[u8]) -> io::Result<()> {
    make_private(folder)?;
    for old in fs::read_dir(folder)?.flatten() {
        let age = old.metadata().and_then(|about| about.modified());
        let age = age.ok().and_then(|changed| changed.elapsed().ok());
        if age.is_some_and(|age| age > KEPT_FOR) {
            fs::remove_file(old.path()).ok();
        }
    }
    fs::write(target, bytes)
}
