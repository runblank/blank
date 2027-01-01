//! The picture, the video or the document above the message of a template. It is handed over
//! to the workspace as soon as it is chosen.

use std::rc::Rc;

use blank_whatsapp::{FileRef, Header, rules::files::FileRule};
use gpui::{Context, Entity, Window, prelude::*};

use super::{TemplateForm, submit::did_not_work};
use crate::whatsapp::{
    chats::files::Files,
    parts::{FileField, FormCell, Pictures},
    write::upload::{UploadEvent, Uploads, choose_file, local_file},
};

/// What the rules call the field for the file.
const AT: &str = "header.file";

/// The place for the file, when one stands above the message.
fn place(header: &mut Header) -> Option<&mut Option<FileRef>> {
    match header {
        Header::Image { file }
        | Header::Video { file }
        | Header::Gif { file }
        | Header::Document { file } => Some(file),
        Header::None | Header::Text { .. } | Header::Location { .. } => None,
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
        let name = self.template.header.file().map(|file| file.name.clone());
        let choose = cx.listener(|this, _, window, cx| this.choose_file(window, cx));
        let field = FileField::new("template-file", choose)
            .name(name)
            .bad(self.mistakes.is_bad(AT));
        Some(self.cell(label, AT, cx).child(field))
    }

    fn choose_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        self.choosing = Some(cx.spawn_in(window, async move |this, cx| {
            let Some(file) = asked.await.and_then(|path| local_file(&path)) else {
                return;
            };
            this.update_in(cx, |this, window, cx| this.take_file(file, window, cx))
                .ok();
        }));
    }

    /// Puts a file of this computer above the message, and hands it over when Meta takes it.
    fn take_file(&mut self, file: FileRef, window: &mut Window, cx: &mut Context<Self>) {
        let rule = FileRule::header(&self.template.header);
        let Some((place, rule)) = place(&mut self.template.header).zip(rule) else {
            return;
        };
        *place = Some(file.clone());
        self.stop_upload(cx);
        self.mistakes.reached(AT);
        // The workspace doesn't have it yet, so the draft is not kept with it.
        self.on_its_way.clone_from(&file.path);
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
        if self.on_its_way.as_ref() != Some(local) {
            return;
        }
        self.on_its_way = None;
        let arrived = file.is_some();
        if let Some(place) = place(&mut self.template.header) {
            *place = file;
        }
        self.changed(cx);
        let waits = std::mem::take(&mut self.submit_due);
        if !arrived {
            self.refused = did_not_work();
        } else if waits {
            self.submit(window, cx);
        }
    }

    /// Forgets a file that is still on its way.
    pub(super) fn stop_upload(&mut self, cx: &mut Context<Self>) {
        self.submit_due = false;
        let Some(path) = self.on_its_way.take() else {
            return;
        };
        let file = FileRef {
            path: Some(path),
            ..FileRef::default()
        };
        if let Some((uploads, _)) = &self.uploads {
            uploads.update(cx, |uploads, _| uploads.stop(&file));
        }
    }

    /// The header as the workspace can keep it: without a file it doesn't have.
    pub(super) fn header_to_send(&self, mut header: Header) -> Header {
        if self.on_its_way.is_some()
            && let Some(place) = place(&mut header)
        {
            *place = None;
        }
        header
    }

    /// The pictures of the files that the workspace has.
    pub(super) fn pictures(&self) -> Pictures {
        let (files, on_its_way) = (self.files.clone(), self.on_its_way.clone());
        Rc::new(move |file, cx| {
            let here = file.path != on_its_way;
            here.then(|| Files::picture(&files, file, cx)).flatten()
        })
    }
}
