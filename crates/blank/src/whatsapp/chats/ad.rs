//! The ad somebody came from, over the first thing they wrote.

use blank_protocol::whatsapp::FromAd;
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::rules::address::is_full_address;
use gpui::{App, FontWeight, ImageSource, IntoElement, div, prelude::*, px};

use super::{
    Bubble,
    item::ChatItem,
    message::ChatMessage,
    pieces::{PICTURE_WIDTH, picture},
};

/// How high the picture of an ad stands.
const PICTURE_HEIGHT: f32 = 148.0;

/// The ad as the customer saw it: its picture, its title and words, and the way to it.
pub fn ad_card(ad: &FromAd, source: Option<ImageSource>, cx: &App) -> impl IntoElement + use<> {
    let colors = cx.theme().colors;
    let shown = ad.picture.as_ref();
    let picture = shown.map(|_| picture(source, PICTURE_WIDTH, PICTURE_HEIGHT, cx));
    let title = (!ad.title.is_empty()).then(|| {
        let title = div().font_weight(FontWeight::SEMIBOLD);
        title.child(ad.title.clone())
    });
    let words = (!ad.text.is_empty()).then(|| {
        let words = div().mt(px(1.0)).text_color(colors.soft);
        words.child(ad.text.clone())
    });
    let address = ad
        .address
        .clone()
        .filter(|address| is_full_address(address));
    let see = address.map(|address| {
        let see = div()
            .id("see-ad")
            .text_strong()
            .line_height(px(20.0))
            .text_color(colors.wait)
            .cursor_pointer()
            .on_click(move |_, _, cx| cx.open_url(&address))
            .child("See the ad");
        div().flex().mt(px(6.0)).child(see)
    });
    let card = div()
        .w(px(PICTURE_WIDTH))
        .children(picture)
        .children(title)
        .children(words)
        .children(see);
    Bubble::new("from-ad", false, "From your ad").child(card)
}

/// The message over which the ad stands: the first one of the customer since they came from
/// it. `None` while that one may still be among the older messages.
pub fn row_under_ad(ad: &FromAd, items: &[ChatItem], has_older: bool) -> Option<usize> {
    let came = |message: &ChatMessage| !message.mine && message.at >= ad.at;
    let mut messages = items.iter().map(ChatItem::message);
    let row = messages.position(|message| message.is_some_and(came))?;
    (row > 0 || !has_older || items[row].at() == ad.at).then_some(row)
}
