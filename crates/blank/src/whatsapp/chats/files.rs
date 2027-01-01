//! The files of messages: their pictures in a chat.

use std::{
    collections::{HashMap, VecDeque},
    sync::Arc,
};

use anyhow::Context as _;
use blank_protocol::{call, whatsapp::FileOf};
use blank_whatsapp::FileRef;
use gpui::{App, Context, Entity, ImageSource, RenderImage, Task, prelude::*};

use super::small_picture::small_picture;
use crate::{mail_thread_format::decode_base64, store::Store};

/// How many pictures are kept. More than a window ever shows at once.
const MOST_PICTURES: usize = 120;

/// The files of the messages of a workspace.
pub struct Files {
    store: Option<Entity<Store>>,
    /// The pictures by where their file lies. Empty while one is on its way, and when its
    /// file can't be drawn.
    pictures: HashMap<String, Option<Arc<RenderImage>>>,
    /// The same, the one asked for first in front.
    order: VecDeque<String>,
}

impl Files {
    pub fn new(store: Option<Entity<Store>>) -> Self {
        Self {
            store,
            pictures: HashMap::new(),
            order: VecDeque::new(),
        }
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
        let bytes = self.read(path.clone(), cx);
        cx.spawn(async move |this, cx| {
            let bytes = bytes.await.ok()?;
            let drawn = cx.background_spawn(async move { small_picture(&bytes) });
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

    /// Reads a whole file, part by part.
    fn read(&self, path: String, cx: &mut Context<Self>) -> Task<anyhow::Result<Vec<u8>>> {
        cx.spawn(async move |this, cx| {
            let mut bytes = Vec::new();
            loop {
                let asked = FileOf {
                    path: path.clone(),
                    from: bytes.len() as u64,
                };
                let part = this
                    .update(cx, |this, cx| {
                        let store = this.store.as_ref()?.read(cx);
                        store.whatsapp_ask::<call::WhatsAppFile>(asked, cx)
                    })?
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
}
