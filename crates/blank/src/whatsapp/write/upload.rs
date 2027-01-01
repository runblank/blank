//! Files that somebody adds to a message: they are handed over to the workspace, part by part,
//! while the person goes on writing.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{Arc, Once},
};

use anyhow::Context as _;
use blank_protocol::{
    call,
    whatsapp::{FilePut, MOST_PART_BYTES},
};
use blank_whatsapp::{FileRef, rules::files::Attached};
use gpui::{App, Context, Entity, EventEmitter, ImageSource, RenderImage, Task, prelude::*};
use image::ImageReader;

use crate::{
    cloud_file::make_private,
    mail_write::base64_encode,
    store::{Store, state_folder},
    whatsapp::chats::small_picture,
};

/// What came of handing a file over. Each names where the file lies on this computer.
pub enum UploadEvent {
    /// The workspace has it now, as this file.
    Arrived(String, FileRef),
    Failed(String),
}

/// What is done once the workspace has a file, or could not take it.
type Then = Box<dyn FnOnce(Option<FileRef>, &mut App)>;

/// The files of messages on their way to the workspace. Until the workspace has a file it
/// is known by where it lies on this computer.
pub struct Uploads {
    store: Option<Entity<Store>>,
    waiting: HashMap<String, Task<()>>,
    /// What waits for a file, by where it lies on this computer, as the next three are.
    then: HashMap<String, Vec<Then>>,
    /// What those files became that can still be asked for with [`Self::once_here`].
    arrived: HashMap<String, FileRef>,
    /// How many messages hold a file.
    held: HashMap<String, usize>,
    /// What the workspace has by now, each with where it lies on this computer.
    here: HashMap<String, String>,
    /// The pictures among the files, by where they lie on this computer.
    pictures: HashMap<String, Arc<RenderImage>>,
}

impl EventEmitter<UploadEvent> for Uploads {}

impl Uploads {
    pub fn new(store: Option<Entity<Store>>) -> Self {
        static LEFT_OVER: Once = Once::new();
        LEFT_OVER.call_once(forget_all_kept);
        Self {
            store,
            waiting: HashMap::new(),
            then: HashMap::new(),
            arrived: HashMap::new(),
            held: HashMap::new(),
            here: HashMap::new(),
            pictures: HashMap::new(),
        }
    }

    /// Whether the workspace has this file.
    pub fn has(&self, file: &FileRef) -> bool {
        let path = file.path.as_ref();
        path.is_some_and(|path| self.here.contains_key(path))
    }

    /// Hands a file of this computer over, as [`local_file`] named it.
    pub fn start(&mut self, file: &FileRef, cx: &mut Context<Self>) {
        let (Some(store), Some(path)) = (self.store.clone(), file.path.clone()) else {
            return;
        };
        if self.waiting.contains_key(&path) {
            return;
        }
        let (name, size, key) = (file.name.clone(), file.size, path.clone());
        let task = cx.spawn(async move |this, cx| {
            let arrived = async {
                let from = path.clone();
                let opened = cx.background_spawn(async move { File::open(from) }).await?;
                cx.update(|cx| hand_over(&store, name, opened, size, cx))
                    .await
            };
            let arrived = arrived.await;
            this.update(cx, |this, cx| {
                this.waiting.remove(&path);
                let file = arrived.as_ref().ok().cloned();
                for then in this.then.remove(&path).unwrap_or_default() {
                    let file = file.clone();
                    cx.defer(move |cx| then(file, cx));
                }
                this.arrived.extend(Some(path.clone()).zip(file));
                cx.emit(match arrived {
                    Ok(file) => {
                        forget_kept(Path::new(&path));
                        this.here.extend(file.path.clone().zip(Some(path.clone())));
                        UploadEvent::Arrived(path, file)
                    }
                    Err(_) => UploadEvent::Failed(path),
                });
                cx.notify();
            })
            .ok();
        });
        self.waiting.insert(key, task);
    }

    /// Does `then` with the file the workspace has, as soon as it has it. This hands it over
    /// when nobody did so yet.
    pub fn once_here(
        &mut self,
        file: &FileRef,
        then: impl FnOnce(Option<FileRef>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let path = file.path.clone().unwrap_or_default();
        let waits = self.waiting.contains_key(&path);
        let arrived = self.arrived.get(&path).filter(|_| !waits).cloned();
        if arrived.is_some() || self.store.is_none() || path.is_empty() {
            cx.defer(move |cx| then(arrived, cx));
            return;
        }
        self.then.entry(path).or_default().push(Box::new(then));
        self.start(file, cx);
    }

    /// Keeps a file for one more message, until that one lets go of it.
    pub fn hold(&mut self, file: &FileRef) {
        if let Some(path) = file.path.clone() {
            *self.held.entry(path).or_default() += 1;
        }
    }

    /// Lets go of a file for one message. It is forgotten when no other one holds it.
    pub fn let_go(&mut self, file: &FileRef) {
        let Some(path) = &file.path else {
            return;
        };
        let held = self.held.remove(path).unwrap_or(1).saturating_sub(1);
        if held > 0 {
            self.held.insert(path.clone(), held);
            return;
        }
        self.arrived.remove(path);
        self.here.retain(|_, local| local != path);
        self.stop(file);
    }

    /// Forgets a file that was taken out of the message.
    pub fn stop(&mut self, file: &FileRef) {
        if let Some(path) = &file.path {
            self.waiting.remove(path);
            forget_kept(Path::new(path));
            let local = self.here.remove(path).unwrap_or_else(|| path.clone());
            if !self.here.values().any(|other| *other == local) {
                self.pictures.remove(&local);
            }
        }
    }

    /// Reads the picture of a file of this computer, to show it at once.
    pub fn look(&mut self, file: &FileRef, cx: &mut Context<Self>) {
        let picture = Attached::of(&file.name) == Some(Attached::Photo);
        let Some(path) = file.path.clone().filter(|_| picture) else {
            return;
        };
        let from = path.clone();
        let read = cx.background_spawn(async move { small_picture(&fs::read(from).ok()?) });
        cx.spawn(async move |this, cx| {
            let picture = read.await?;
            this.update(cx, |this, cx| {
                this.pictures.insert(path, picture);
                cx.notify();
            })
            .ok()
        })
        .detach();
    }

    /// The picture of a file, when it is one and was read.
    pub fn picture(&self, file: &FileRef) -> Option<ImageSource> {
        let path = file.path.as_ref()?;
        let local = self.here.get(path).unwrap_or(path);
        let picture = self.pictures.get(local)?;
        Some(ImageSource::Render(picture.clone()))
    }
}

/// The private folder for what was recorded or pasted, until the workspace has it.
fn kept_folder() -> Option<PathBuf> {
    state_folder().map(|folder| folder.join("whatsapp-to-send"))
}

/// Keeps what was recorded or pasted in a private file, to be handed over from there.
pub fn keep_to_send(ending: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let folder = kept_folder().ok_or(io::ErrorKind::NotFound)?;
    make_private(&folder)?;
    let file = folder.join(format!("{:016x}.{ending}", rand::random::<u64>()));
    fs::write(&file, bytes)?;
    Ok(file)
}

/// Deletes a file when Blank made it only to hand it over.
fn forget_kept(file: &Path) {
    if kept_folder().is_some_and(|folder| file.starts_with(folder)) {
        fs::remove_file(file).ok();
    }
}

/// Deletes what was still waiting to be sent when Blank was closed. No message has it any more.
fn forget_all_kept() {
    if let Some(folder) = kept_folder() {
        fs::remove_dir_all(folder).ok();
    }
}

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

/// The same file with how wide and high its picture is, when it holds one.
pub fn measured(file: FileRef) -> FileRef {
    let size = file.path.as_ref().and_then(|path| {
        let opened = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
        opened.into_dimensions().ok()
    });
    FileRef {
        width: size.map(|(width, _)| width),
        height: size.map(|(_, height)| height),
        ..file
    }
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
