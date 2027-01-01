//! What stands inside a bubble: one message of any kind, as Blank's own chat shows it.

use blank_theme::ActiveTheme;
use blank_ui::whatsapp::Formatted;
use blank_whatsapp::Content;
use gpui::{AnyElement, App, FontWeight, InteractiveText, SharedString, div, prelude::*};

use super::pieces::quote;

/// The message that is answered: who wrote it and its words on one line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quoted {
    pub who: SharedString,
    pub words: SharedString,
}

/// What a message needs from the chat around it to draw itself.
pub struct Around {
    pub quoted: Option<Quoted>,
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

/// Blank's own words where a message can't be shown.
fn instead(text: &'static str, cx: &App) -> AnyElement {
    div()
        .text_color(cx.theme().colors.soft)
        .child(text)
        .into_any_element()
}
