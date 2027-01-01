//! The pictures on the screens of a flow. Each is handed over to the workspace as soon as it
//! is chosen, and is known by its path there.

use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
    rc::Rc,
};

use blank_whatsapp::{FileRef, Flow, FlowPartKind};
use gpui::{App, Context, Entity, Subscription, Task, point, prelude::*, px};

use super::{FlowForm, words::of_part};
use crate::{
    store::Store,
    whatsapp::{
        chats::Files,
        parts::{FileField, FormCell, Pictures},
        template_form::submit::did_not_work,
        write::upload::{UploadEvent, Uploads, choose_file, local_file},
    },
};

/// What the form knows about its pictures.
pub struct FlowPictures {
    files: Entity<Files>,
    uploads: Entity<Uploads>,
    /// Where the pictures lie on this computer that the workspace doesn't have yet.
    on_its_way: BTreeSet<String>,
    /// What the pictures chosen here were called, by their paths.
    names: HashMap<String, String>,
    /// The file somebody chose for a part that Meta doesn't take there, with the part's field.
    wrong: Option<(String, String)>,
    choosing: Option<Task<()>>,
    _heard: [Subscription; 2],
}

impl FlowPictures {
    pub fn new(store: Option<Entity<Store>>, cx: &mut Context<FlowForm>) -> Self {
        let files = cx.new(|_| Files::new(store.clone()));
        let uploads = cx.new(|_| Uploads::new(store));
        let heard = [
            cx.observe(&files, |_, _, cx| cx.notify()),
            cx.subscribe(&uploads, |this, _, event, cx| this.uploaded(event, cx)),
        ];
        Self {
            files,
            uploads,
            on_its_way: BTreeSet::new(),
            names: HashMap::new(),
            wrong: None,
            choosing: None,
            _heard: heard,
        }
    }

    /// The pictures that the workspace has.
    pub fn shown(&self) -> Pictures {
        let (files, on_its_way) = (self.files.clone(), self.on_its_way.clone());
        Rc::new(move |file, cx: &App| {
            let path = file.path.as_ref();
            let waits = path.is_some_and(|path| on_its_way.contains(path));
            (!waits).then(|| Files::picture(&files, file, cx)).flatten()
        })
    }

    /// Whether a picture is still on its way to the workspace.
    pub fn is_busy(&self) -> bool {
        !self.on_its_way.is_empty()
    }

    /// Forgets the file that Meta doesn't take.
    pub fn forget_wrong(&mut self) {
        self.wrong = None;
    }

    /// Takes the pictures out of `flow` that the workspace doesn't have yet.
    pub fn without_uploads(&self, flow: &mut Flow) {
        for ask in pictures_in(flow) {
            if self.on_its_way.contains(ask) {
                ask.clear();
            }
        }
    }
}

/// The path of every picture in a flow.
fn pictures_in(flow: &mut Flow) -> impl Iterator<Item = &mut String> {
    let parts = flow.screens.iter_mut().flat_map(|screen| &mut screen.parts);
    let images = parts.filter(|part| part.kind == FlowPartKind::Image);
    images.map(|part| &mut part.ask)
}

impl FlowForm {
    /// What the picture of a part is called.
    pub(super) fn picture_name(&self, (screen, place): (usize, usize)) -> Option<String> {
        let at = of_part(screen, place, "ask");
        let wrong = self.pictures.wrong.as_ref();
        if let Some((_, name)) = wrong.filter(|(wrong, _)| *wrong == at) {
            return Some(name.clone());
        }
        let path = &self.part_of(screen, place)?.ask;
        if let Some(name) = self.pictures.names.get(path) {
            return Some(name.clone());
        }
        let name = Path::new(path).file_name()?;
        Some(name.to_string_lossy().into_owned())
    }

    /// The field for the picture of a part.
    pub(super) fn picture_cell(&self, spot: (usize, usize), cx: &mut Context<Self>) -> FormCell {
        let at = of_part(spot.0, spot.1, "ask");
        let choose = cx.listener(move |this, _, _, cx| this.choose_picture(spot, cx));
        let field = FileField::new("choose-picture", choose)
            .name(self.picture_name(spot))
            .bad(self.mistakes.is_bad(&at));
        self.cell("Image", &at).small().child(field)
    }

    fn choose_picture(&mut self, spot: (usize, usize), cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        self.pictures.choosing = Some(cx.spawn(async move |this, cx| {
            let Some(file) = asked.await.and_then(|path| local_file(&path)) else {
                return;
            };
            this.update(cx, |this, cx| this.take_picture(spot, file, cx))
                .ok();
        }));
    }

    /// Puts a picture of this computer on the screen, and hands it over when Meta takes it.
    fn take_picture(
        &mut self,
        (screen, place): (usize, usize),
        file: FileRef,
        cx: &mut Context<Self>,
    ) {
        let Some(part) = self.part_mut(screen, place) else {
            return;
        };
        let at = of_part(screen, place, "ask");
        let path = file.path.clone().filter(|_| is_picture(&file));
        part.ask = path.clone().unwrap_or_default();
        self.pictures.wrong = None;
        match path {
            Some(path) => {
                self.pictures.names.insert(path.clone(), file.name.clone());
                self.pictures.on_its_way.insert(path);
                let uploads = &self.pictures.uploads;
                uploads.update(cx, |uploads, cx| uploads.start(&file, cx));
            }
            None => self.pictures.wrong = Some((at.clone(), file.name)),
        }
        self.mistakes.reached(&at);
        self.changed(cx);
    }

    fn uploaded(&mut self, event: &UploadEvent, cx: &mut Context<Self>) {
        let (local, file) = match event {
            UploadEvent::Arrived(local, file) => (local, Some(file)),
            UploadEvent::Failed(local) => (local, None),
        };
        if !self.pictures.on_its_way.remove(local) {
            return;
        }
        let path = file.and_then(|file| file.path.clone()).unwrap_or_default();
        if let Some(file) = file {
            self.pictures.names.insert(path.clone(), file.name.clone());
        } else {
            self.refused = did_not_work();
            // The flow isn't saved without its picture before somebody saw that.
            if self.finishing.take().is_some() {
                self.scroll.set_offset(point(px(0.0), px(0.0)));
            }
        }
        for ask in pictures_in(&mut self.flow) {
            if ask == local {
                ask.clone_from(&path);
            }
        }
        self.changed(cx);
        self.finish_when_due(cx);
    }
}

/// Whether Meta takes the file as a picture on a screen.
fn is_picture(file: &FileRef) -> bool {
    let ending = Path::new(&file.name).extension();
    let ending = ending.map(|ending| ending.to_string_lossy().to_ascii_lowercase());
    ending.is_some_and(|ending| ["jpg", "jpeg", "png"].contains(&ending.as_str()))
}
