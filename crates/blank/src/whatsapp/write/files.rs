//! The files in the windows, and what stands above a message: nothing, words or a file.

use std::path::PathBuf;

use blank_whatsapp::{Content, Header, rules::message::LONGEST_HEADER};
use gpui::{Context, Div, Entity, SharedString, Window, prelude::*};

use super::{
    fields::{counted, halves},
    say::SayDialog,
    upload::{UploadEvent, Uploads, choose_file, local_file},
};
use crate::whatsapp::parts::{FileField, FormCell};

/// What can stand above a message, by its name in the list of choices.
const HEADERS: [&str; 5] = ["None", "Text", "Image", "Video", "Document"];

impl SayDialog {
    /// What stands above the message: a choice, and beside it the words or the file.
    pub(super) fn header(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let header = match &self.written.content {
            Content::Buttons { header, .. } | Content::Link { header, .. } => header.clone(),
            _ => Header::None,
        };
        let chosen = match &header {
            Header::Text { .. } => "Text",
            Header::Image { .. } => "Image",
            Header::Video { .. } => "Video",
            Header::Document { .. } => "Document",
            _ => "None",
        };
        let choices = HEADERS.map(|name| (SharedString::from(name), SharedString::from(name)));
        let list = self.pick(
            "header",
            choices,
            chosen.into(),
            Self::set_header,
            window,
            cx,
        );
        let left = FormCell::new("Header").close().child(list);
        let right = match &header {
            Header::Text { .. } => {
                let look = counted(LONGEST_HEADER);
                Some(self.cell("Header text", "header.text", look, window, cx))
            }
            Header::Image { .. } => Some(self.file_field("Photo", "header", cx)),
            Header::Video { .. } => Some(self.file_field("Video", "header", cx)),
            Header::Document { .. } => Some(self.file_field("Document", "header", cx)),
            _ => None,
        };
        halves(left, right).items_end()
    }

    fn set_header(&mut self, chosen: &str, cx: &mut Context<Self>) {
        let (Content::Buttons { header, .. } | Content::Link { header, .. }) =
            &mut self.written.content
        else {
            return;
        };
        *header = match chosen {
            "Text" => Header::Text {
                text: String::new(),
            },
            "Image" => Header::Image { file: None },
            "Video" => Header::Video { file: None },
            "Document" => Header::Document { file: None },
            _ => Header::None,
        };
        self.mistakes.forget("header");
        self.fill_again(cx);
    }

    /// A field that holds the file known as `place`.
    pub(super) fn file_field(
        &mut self,
        label: &'static str,
        place: &str,
        cx: &mut Context<Self>,
    ) -> FormCell {
        let at = format!("{place}.file");
        let file = self.written.file(place).and_then(|file| file.as_ref());
        let name = file.map(|file| file.name.clone());
        let place = place.to_string();
        let choose = cx.listener(move |this, _, _, cx| this.choose(place.clone(), cx));
        FormCell::new(label)
            .close()
            .mistakes(self.mistakes.at(&at))
            .child(
                FileField::new(format!("choose-{at}"), choose)
                    .empty("No file yet")
                    .name(name)
                    .bad(self.mistakes.is_bad(&at)),
            )
    }

    fn choose(&mut self, place: String, cx: &mut Context<Self>) {
        let asked = choose_file(cx);
        self.choosing = Some(cx.spawn(async move |this, cx| {
            let path = asked.await;
            this.update(cx, |this, cx| {
                if let Some(path) = path {
                    this.take_file(&place, path, cx);
                }
            })
            .ok();
        }));
    }

    /// Puts a file of this computer into its place, and hands it over when it can be sent.
    fn take_file(&mut self, place: &str, path: PathBuf, cx: &mut Context<Self>) {
        let Some(file) = local_file(&path) else {
            return;
        };
        let Some(slot) = self.written.file(place) else {
            return;
        };
        *slot = Some(file.clone());
        let at = format!("{place}.file");
        self.mistakes.reached(&at);
        self.changed(cx);
        let fits = !self.mistakes.is_bad(&at);
        self.uploads.update(cx, |uploads, cx| {
            uploads.look(&file, cx);
            if fits {
                uploads.start(&file, cx);
            }
        });
    }

    /// Takes what came of handing a file over.
    pub(super) fn uploaded(
        &mut self,
        _: Entity<Uploads>,
        event: &UploadEvent,
        cx: &mut Context<Self>,
    ) {
        let (local, file) = match event {
            UploadEvent::Arrived(local, file) => (local, Some(file)),
            UploadEvent::Failed(local) => (local, None),
        };
        for slot in self.written.files() {
            let here = slot.as_ref().and_then(|slot| slot.path.as_ref());
            if here == Some(local) {
                *slot = file.cloned();
            }
        }
        self.changed(cx);
        if file.is_none() {
            self.failed(cx);
        }
    }
}
