//! What stands inside a bubble: one message of any kind, as Blank's own chat shows it.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::whatsapp::Formatted;
use blank_whatsapp::{Content, FileRef};
use gpui::{
    AnyElement, App, FontWeight, ImageSource, InteractiveText, SharedString, Window, div,
    prelude::*, px,
};

use super::{
    map::place,
    pieces::{PICTURE_WIDTH, file, picture, quote, video},
    voice::Voice,
};
use crate::whatsapp::parts::amount::file_size;

/// What somebody asked for with a press inside a message.
#[derive(Clone, Debug, PartialEq)]
pub enum Pressed {
    /// Open this file.
    Open(FileRef),
    /// Play this voice message, or stop it while it plays.
    Play(FileRef),
}

/// What happens then.
pub type OnPressed = Rc<dyn Fn(Pressed, &mut Window, &mut App)>;

/// The message that is answered: who wrote it and its words on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quoted {
    pub who: SharedString,
    pub words: SharedString,
}

/// What a message needs from the chat around it to draw itself.
pub struct Around<'a> {
    /// The business sent it.
    pub mine: bool,
    pub quoted: Option<Quoted>,
    /// The share of a voice message that has been heard, while it plays.
    pub played: Option<f32>,
    /// The picture of a file, once it is here.
    pub picture: &'a dyn Fn(&FileRef) -> Option<ImageSource>,
    pub pressed: OnPressed,
}

/// Draws what `content` holds, one piece below the other. Lines that nobody wrote, such as a
/// block, are not in a bubble and give nothing here.
pub fn said(content: &Content, around: &Around, cx: &App) -> Vec<AnyElement> {
    let mut pieces: Vec<AnyElement> = Vec::new();
    if let Some(quoted) = &around.quoted {
        pieces.push(quote(quoted.who.clone(), quoted.words.clone(), cx).into_any_element());
    }
    match content {
        Content::Text { text } => pieces.push(words(text, cx)),
        Content::Photo { file, text } => {
            pieces.push(photo(file, around, cx));
            pieces.extend(written(text, cx));
        }
        Content::Video { file, text } => {
            pieces.push(opens(video(), "video", file, around));
            pieces.extend(written(text, cx));
        }
        Content::Document { file, text } => {
            pieces.push(document(file, around, cx));
            pieces.extend(written(text, cx));
        }
        Content::Sticker { file } => pieces.extend((around.picture)(file).map(|source| {
            gpui::img(source)
                .size(px(112.0))
                .object_fit(gpui::ObjectFit::Contain)
                .into_any_element()
        })),
        Content::Voice { file, seconds } => {
            let (file, pressed) = (file.clone(), around.pressed.clone());
            let play = Voice::new(u64::from(*seconds), move |_, window, cx| {
                pressed(Pressed::Play(file.clone()), window, cx);
            });
            pieces.push(play.played(around.played).into_any_element());
        }
        Content::Location(spot) => {
            pieces.push(place(&spot.name, &spot.address, cx).into_any_element());
        }
        Content::Deleted => pieces.push(instead("They deleted this message.", cx)),
        Content::Unsupported => pieces.push(instead(
            "Blank can't show this kind of message. Open it on your phone.",
            cx,
        )),
        _ => {}
    }
    pieces
}

/// What somebody wrote, as WhatsApp shows it, with links that open.
fn words(text: &str, cx: &App) -> AnyElement {
    let written = Formatted::new(text).with_links();
    let styled = || written.styled(FontWeight::SEMIBOLD, cx.theme().colors.wait);
    // Takes the width of the words on one line, so that words over several lines fill the
    // bubble to its widest and not only to their longest line.
    let width = div().h_0().overflow_hidden().whitespace_nowrap();
    let links = written.link_ranges();
    let addresses: Vec<String> = links
        .iter()
        .filter_map(|link| written.text().get(link.clone()))
        .map(str::to_string)
        .collect();
    let said = InteractiveText::new("words", styled()).on_click(links, move |index, _, cx| {
        if let Some(address) = addresses.get(index) {
            cx.open_url(address);
        }
    });
    div()
        .child(width.child(styled()))
        .child(said)
        .into_any_element()
}

/// What somebody wrote under a picture, when they wrote something.
fn written(text: &str, cx: &App) -> Option<AnyElement> {
    (!text.trim().is_empty()).then(|| words(text, cx))
}

/// Blank's own words where a message can't be shown.
fn instead(text: &'static str, cx: &App) -> AnyElement {
    div()
        .text_color(cx.theme().colors.soft)
        .child(text)
        .into_any_element()
}

/// A piece that opens its file when it is pressed.
fn opens(piece: gpui::Div, id: &'static str, file: &FileRef, around: &Around) -> AnyElement {
    let (file, pressed) = (file.clone(), around.pressed.clone());
    piece
        .id(id)
        .cursor_pointer()
        .on_click(move |_, window, cx| pressed(Pressed::Open(file.clone()), window, cx))
        .into_any_element()
}

fn photo(file: &FileRef, around: &Around, cx: &App) -> AnyElement {
    let drawn = picture((around.picture)(file), PICTURE_WIDTH, 148.0, cx);
    opens(drawn, "photo", file, around)
}

fn document(given: &FileRef, around: &Around, cx: &App) -> AnyElement {
    let size = file_size(given.size).into();
    let drawn = file(given.name.clone().into(), size, around.mine, cx);
    opens(drawn, "document", given, around)
}
