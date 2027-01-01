//! The pictures, videos and documents in a template: the one above the message and those of its
//! cards. Each is handed over to the workspace as soon as it is chosen.

use std::{collections::BTreeSet, rc::Rc};

use blank_whatsapp::{FileRef, Header, Template, TemplateKind, rules::files::FileRule};
use gpui::{Context, Entity, SharedString, Window, prelude::*};

use super::{TemplateForm, submit::did_not_work};
use crate::whatsapp::{
    chats::files::Files,
    parts::{FileField, FormCell, Pictures},
    write::upload::{UploadEvent, Uploads, choose_file, local_file},
};

/// What the rules call the field for the file above the message.
const ABOVE: &str = "header.file";

/// Every place for a file in a template, with what the rules call its field.
fn places(template: &mut Template) -> Vec<(String, &mut Option<FileRef>)> {
    let above = match &mut template.header {
        Header::Image { file }
        | Header::Video { file }
        | Header::Gif { file }
        | Header::Document { file } => Some((ABOVE.to_string(), file)),
        Header::None | Header::Text { .. } | Header::Location { .. } => None,
    };
    let cards = match &mut template.kind {
        TemplateKind::Carousel(carousel) => carousel.cards.as_mut_slice(),
        _ => &mut [],
    };
    let cards = cards.iter_mut().enumerate();
    let cards = cards.map(|(place, card)| (format!("kind.cards.{place}.file"), &mut card.file));
    above.into_iter().chain(cards).collect()
}

/// What Meta takes in the field `at`.
fn rule(template: &Template, at: &str) -> Option<&'static FileRule> {
    match &template.kind {
        TemplateKind::Carousel(carousel) if at != ABOVE => Some(FileRule::card(carousel.video)),
        _ => FileRule::header(&template.header),
    }
}

impl TemplateForm {
    /// The field that says which file it is, when one stands above the message.
    pub(super) fn header_file(&mut self, cx: &mut Context<Self>) -> Option<FormCell> {
        let label = match &self.template.header {
            Header::Image { .. } => "Sample image",
            Header::Video { .. } => "Sample video",
            Header::Gif { .. } => "Sample GIF",
            Header::Document { .. } => "Sample document",
            Header::None | Header::Text { .. } | Header::Location { .. } => return None,
        };
        Some(self.file_cell(label, ABOVE.to_string(), cx))
    }

    /// The field for the file at `at`.
    pub(super) fn file_cell(
        &mut self,
        label: &'static str,
        at: String,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let name = places(&mut self.template)
            .into_iter()
            .find(|(known, _)| *known == at)
            .and_then(|(_, file)| Some(file.as_ref()?.name.clone()));
        let place = at.clone();
        let choose = cx.listener(move |this, _, window, cx| {
            this.choose_file(place.clone(), window, cx);
        });
        let field = FileField::new(SharedString::from(format!("choose-{at}")), choose)
            .name(name)
            .bad(self.mistakes.is_bad(&at));
        self.cell(label, &at, cx).child(field)
    }

    fn choose_file(&mut self, at: String, window: &mut Window, cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        self.choosing = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(file) = asked.await.and_then(|path| local_file(&path)) else {
                return;
            };
            this.update_in(cx, |this, window, cx| this.take_file(&at, file, window, cx))
                .ok();
        }));
    }

    /// Puts a file of this computer into the template, and hands it over when Meta takes it.
    fn take_file(&mut self, at: &str, file: FileRef, window: &mut Window, cx: &mut Context<Self>) {
        let rule = rule(&self.template, at);
        let mut all = places(&mut self.template).into_iter();
        let place = all.find(|(known, _)| known == at);
        let Some(((_, place), rule)) = place.zip(rule) else {
            return;
        };
        *place = Some(file.clone());
        drop(all);
        self.mistakes.reached(at);
        // The workspace doesn't have it yet, so the draft is not kept with it.
        self.on_its_way.extend(file.path.clone());
        self.stop_uploads(cx);
        self.check();
        cx.notify();
        if rule.wrong(&file).is_some() {
            return;
        }
        let uploads = self.uploads(window, cx);
        uploads.update(cx, |uploads, cx| uploads.start(&file, cx));
    }

    /// What hands files over to the workspace.
    fn uploads(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Uploads> {
        let store = self.frame.store().cloned();
        let (uploads, _) = self.uploads.get_or_insert_with(|| {
            let uploads = cx.new(|_| Uploads::new(store));
            let heard = cx.subscribe_in(&uploads, window, |this, _, event, window, cx| {
                this.uploaded(event, window, cx);
            });
            (uploads, heard)
        });
        uploads.clone()
    }

    fn uploaded(&mut self, event: &UploadEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (local, file) = match event {
            UploadEvent::Arrived(local, file) => (local, Some(file.clone())),
            UploadEvent::Failed(local) => (local, None),
        };
        if !self.on_its_way.remove(local) {
            return;
        }
        let arrived = file.is_some();
        for (_, place) in places(&mut self.template) {
            if path_of(place) == Some(local) {
                place.clone_from(&file);
            }
        }
        self.changed(cx);
        if !arrived {
            self.submit_due = false;
            self.refused = did_not_work();
        } else if self.submit_due && self.on_its_way.is_empty() {
            self.submit_due = false;
            self.submit(window, cx);
        }
    }

    /// Forgets the files on their way that are in the template no more.
    pub(super) fn stop_uploads(&mut self, cx: &mut Context<Self>) {
        self.submit_due = false;
        let all = places(&mut self.template);
        let (stay, gone) = std::mem::take(&mut self.on_its_way)
            .into_iter()
            .partition(|path| all.iter().any(|(_, file)| path_of(file) == Some(path)));
        self.on_its_way = stay;
        let Some((uploads, _)) = &self.uploads else {
            return;
        };
        let gone: BTreeSet<String> = gone;
        for path in gone {
            let file = FileRef {
                path: Some(path),
                ..FileRef::default()
            };
            uploads.update(cx, |uploads, _| uploads.stop(&file));
        }
    }

    /// Takes the files out of `template` that the workspace doesn't have yet.
    pub(super) fn without_uploads(&self, template: &mut Template) {
        for (_, file) in places(template) {
            file.take_if(|file| {
                let path = file.path.as_ref();
                path.is_some_and(|path| self.on_its_way.contains(path))
            });
        }
    }

    /// The pictures of the files that the workspace has.
    pub(super) fn pictures(&self) -> Pictures {
        let (files, on_its_way) = (self.files.clone(), self.on_its_way.clone());
        Rc::new(move |file, cx| {
            let path = file.path.as_ref();
            let waits = path.is_some_and(|path| on_its_way.contains(path));
            (!waits).then(|| Files::picture(&files, file, cx)).flatten()
        })
    }
}

/// Where a file lies.
fn path_of(file: &Option<FileRef>) -> Option<&String> {
    file.as_ref()?.path.as_ref()
}
