//! What goes out with the words in the box: a file, or the message that is answered.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use blank_whatsapp::{Content, FileRef, rules::files::Attached};
use gpui::{
    App, ClickEvent, Div, FontWeight, ImageSource, ObjectFit, Window, div, img, prelude::*, px, svg,
};

use crate::whatsapp::{chats::Quoted, parts::amount::file_size};

/// What a file goes out as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    File(Attached),
    /// A voice message this many seconds long.
    Voice(u32),
}

/// A file in the box.
#[derive(Clone)]
pub struct Attachment {
    pub kind: Kind,
    pub file: FileRef,
}

impl Attachment {
    /// A file as it goes out by its name. What can't go out is taken for a document, whose
    /// rule then says so.
    pub fn of(file: FileRef) -> Self {
        let kind = Attached::of(&file.name).unwrap_or(Attached::Document);
        Self {
            kind: Kind::File(kind),
            file,
        }
    }

    /// Whether words can stand beside it.
    pub fn takes_words(&self) -> bool {
        !matches!(self.kind, Kind::Voice(_) | Kind::File(Attached::Sticker))
    }

    /// The message with this file and these words.
    pub fn content(&self, text: String) -> Content {
        let file = self.file.clone();
        match self.kind {
            Kind::Voice(seconds) => Content::Voice { file, seconds },
            Kind::File(Attached::Photo) => Content::Photo { file, text },
            Kind::File(Attached::Video) => Content::Video { file, text },
            Kind::File(Attached::Document) => Content::Document { file, text },
            Kind::File(Attached::Sticker) => Content::Sticker { file },
        }
    }
}

/// A row over the words with a cross at its right.
fn row(
    id: &'static str,
    what: impl IntoElement,
    off: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.0))
        .pt(px(8.0))
        .pr(px(8.0))
        .pl(px(12.0))
        .child(what)
        .child(
            Button::new(id, "")
                .quiet()
                .soft()
                .icon_only(icons::X)
                .on_click(off),
        )
}

/// The message that is answered.
pub fn answers_row(
    quoted: &Quoted,
    off: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors;
    let quote = div()
        .flex_1()
        .min_w_0()
        .pt(px(4.0))
        .pb(px(5.0))
        .px(px(9.0))
        .border_l(px(3.0))
        .border_color(colors.main)
        .rounded(px(4.0))
        .bg(colors.fill)
        .child(
            div()
                .truncate()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(quoted.who.clone()),
        )
        .child(
            div()
                .truncate()
                .line_height(px(17.0))
                .text_color(colors.soft)
                .child(quoted.words.clone()),
        );
    row("cancel-reply", quote, off)
}

/// The file that goes out.
pub fn file_row(
    attachment: &Attachment,
    picture: Option<ImageSource>,
    off: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors;
    let sign = match attachment.kind {
        Kind::File(Attached::Photo | Attached::Sticker) => icons::IMAGE,
        Kind::File(Attached::Video) => icons::VIDEO,
        _ => icons::FILE_TEXT,
    };
    let square = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(44.0))
        .rounded(px(5.0))
        .overflow_hidden()
        .bg(colors.fill);
    let square = match picture {
        Some(picture) => square.child(
            img(picture)
                .size_full()
                .rounded(px(5.0))
                .object_fit(ObjectFit::Cover),
        ),
        None => square.child(svg().data(sign).size(px(16.0)).text_color(colors.soft)),
    };
    let file = &attachment.file;
    let words = div()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .truncate()
                .font_weight(FontWeight::MEDIUM)
                .child(file.name.clone()),
        )
        .child(
            div()
                .truncate()
                .text_size(px(12.0))
                .text_color(colors.soft)
                .child(file_size(file.size)),
        );
    let what = div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(8.0))
        .child(square)
        .child(words);
    row("remove-file", what, off)
}
