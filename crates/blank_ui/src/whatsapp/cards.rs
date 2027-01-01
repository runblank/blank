use blank_whatsapp::{ButtonKind, FileRef};
use gpui::{AnyElement, App, div, point, prelude::*, px};

use super::{
    Formatted,
    brush::Brush,
    bubble::{Bubble, CARD, button},
};
use crate::icons;

/// The room between two cards.
const BETWEEN: f32 = 6.0;

/// A card with a picture or a video, a text and its buttons.
pub(super) fn card(
    brush: &Brush,
    file: Option<&FileRef>,
    text: &str,
    buttons: impl Iterator<Item = (ButtonKind, String)>,
) -> Bubble {
    let bubble = Bubble::new(brush.zoom).card();
    let bubble = match file {
        Some(file) if file.mime.starts_with("video/") => bubble.part(brush.top_icon(icons::VIDEO)),
        _ => bubble.part(brush.top_picture(file)),
    };
    let bubble = if text.is_empty() {
        bubble
    } else {
        bubble.text(&Formatted::new(text))
    };
    buttons.fold(bubble, |bubble, (kind, words)| {
        bubble.button(button(Some(button_icon(kind)), &words, brush.zoom))
    })
}

/// The cards of a message side by side, from edge to edge of the screen. A tap on a card that
/// stands half outside brings it in.
pub(super) fn cards(brush: &Brush, cards: Vec<Bubble>, cx: &mut App) -> AnyElement {
    let zoom = brush.zoom;
    let message = brush.message;
    let step = zoom.px(CARD + BETWEEN);
    let (slide, due) = brush.touched.update(cx, |touched, _| {
        (touched.cards(message), touched.take_card())
    });
    if let Some(place) = due {
        // As far as there are cards: the box itself goes no further.
        slide.set_offset(point(-step * place as f32, px(0.0)));
    }
    div()
        .id(("cards", message))
        .track_scroll(&slide)
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .flex_none()
        .flex()
        .items_start()
        .gap(zoom.px(BETWEEN))
        .w(zoom.px(254.0))
        .mx(zoom.px(-10.0))
        .px(zoom.px(10.0))
        .children(cards.into_iter().enumerate().map(|(place, card)| {
            let slide = slide.clone();
            div()
                .id(("card", place))
                .flex_none()
                .child(card.draw())
                .on_click(move |_, window, _| {
                    let mut at = slide.offset();
                    at.x = -(step * place as f32).min(slide.max_offset().x);
                    slide.set_offset(at);
                    window.refresh();
                })
        }))
        .into_any_element()
}

/// The icon of a button.
pub(super) fn button_icon(kind: ButtonKind) -> &'static [u8] {
    match kind {
        ButtonKind::Reply | ButtonKind::StopPromotions => icons::REPLY,
        ButtonKind::Website => icons::EXTERNAL_LINK,
        ButtonKind::WhatsAppCall | ButtonKind::PhoneNumber | ButtonKind::CallPermission => {
            icons::PHONE
        }
        ButtonKind::Flow => icons::FILE_TEXT,
        ButtonKind::CopyCode => icons::COPY,
        ButtonKind::ShareContact => icons::CONTACT_ROUND,
    }
}
