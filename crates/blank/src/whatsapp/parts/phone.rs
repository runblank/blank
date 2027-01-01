//! The phone beside a form or a list, filled the same way on every screen.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::whatsapp::{Phone, Said, Words, first_letters, with_samples};
use blank_whatsapp::{FileRef, Flow, FlowPartKind, SentSpecial, SentTemplate, Template};
use gpui::{App, Div, ElementId, ImageSource, SharedString, div, prelude::*, px};

use super::{
    amount::money,
    side_panel::SIDE_PANEL_WIDTH,
    when::{When, day_after, day_begins},
};

/// How wide the choice under a phone is.
const CHOICE_WIDTH: f32 = 268.0;

/// From when to when a booking is that only shows how one looks, in hours of the day.
const BEGINS: i64 = 10;
const ENDS: i64 = 11;
const HOUR: i64 = 60 * 60;

/// Gives the picture behind a file, when it is there.
pub type Pictures = Rc<dyn Fn(&FileRef, &App) -> Option<ImageSource>>;

/// A customer's phone with the chat of `business` open. It writes days and times as all of
/// Blank does.
pub fn phone(id: impl Into<ElementId>, business: impl Into<SharedString>) -> Phone {
    let business = business.into();
    let letters = first_letters(&business);
    Phone::new(id, business, letters).words(Words {
        money,
        date: |at| When::at(at).full_date(),
        time: |at| When::at(at).time(),
        days_until: |at| {
            let today = day_begins(When::now().day());
            let days = day_begins(When::at(at).day()) - today;
            // A day on which the clock changes is an hour shorter or longer.
            (days + 12 * 60 * 60).div_euclid(24 * 60 * 60)
        },
        day: |days| day_after(When::now().day(), days),
    })
}

/// The column beside a form in which `phone` shows what is filled in.
pub fn phone_side(phone: Phone, cx: &App) -> Div {
    side(cx).py(px(14.0)).child(phone)
}

/// That column with a choice of what the phone shows under it.
pub fn phone_side_over(phone: Phone, choice: impl IntoElement, cx: &App) -> Div {
    side(cx)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .pt(px(14.0))
        .pb(px(8.0))
        .child(div().flex_1().min_h_0().child(phone))
        .child(
            div()
                .flex_none()
                .w(px(CHOICE_WIDTH))
                .mx_auto()
                .child(choice),
        )
}

fn side(cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .w(px(SIDE_PANEL_WIDTH))
        .h_full()
        .border_l_1()
        .border_color(colors.line)
        .bg(colors.band)
        .overflow_hidden()
}

/// Finds the pictures on the screens of a flow, for [`Phone::pictures`].
pub fn pictures_of(
    flow: &Flow,
    pictures: &Pictures,
    cx: &App,
) -> impl Fn(&FileRef) -> Option<ImageSource> + use<> {
    let parts = flow.screens.iter().flat_map(|screen| &screen.parts);
    let images = parts.filter(|part| part.kind == FlowPartKind::Image && !part.ask.is_empty());
    let files = images.map(|part| FileRef {
        path: Some(part.ask.clone()),
        ..FileRef::default()
    });
    among(found_pictures(files, Some(pictures), cx))
}

/// The picture behind each of the files that has one.
fn found_pictures(
    files: impl Iterator<Item = FileRef>,
    pictures: Option<&Pictures>,
    cx: &App,
) -> Vec<(FileRef, ImageSource)> {
    files
        .filter_map(|file| {
            let picture = pictures?(&file, cx)?;
            Some((file, picture))
        })
        .collect()
}

/// Gives a file's picture out of those that were found.
fn among(found: Vec<(FileRef, ImageSource)>) -> impl Fn(&FileRef) -> Option<ImageSource> {
    move |file| {
        let mut found = found.iter();
        found
            .find(|(other, _)| other == file)
            .map(|(_, source)| source.clone())
    }
}

/// That phone with `template` in it, and its samples in the places of its variables.
pub fn template_phone(
    id: impl Into<ElementId>,
    business: impl Into<SharedString>,
    template: &Template,
    pictures: Option<&Pictures>,
    cx: &App,
) -> Phone {
    let mut sent = with_samples(template);
    if let Some(SentSpecial::Booking(booking)) = &mut sent.special {
        let day = day_begins(When::at(booking.starts).day());
        booking.starts = day + BEGINS * HOUR;
        booking.ends = Some(day + ENDS * HOUR);
    }
    sent_phone(id, business, sent, pictures, cx)
}

/// That phone with a template as one person gets it.
pub fn sent_phone(
    id: impl Into<ElementId>,
    business: impl Into<SharedString>,
    sent: SentTemplate,
    pictures: Option<&Pictures>,
    cx: &App,
) -> Phone {
    let cards = match &sent.special {
        Some(SentSpecial::Carousel { cards }) => cards.as_slice(),
        _ => &[],
    };
    let files = cards.iter().filter_map(|card| card.file.as_ref());
    let files = sent.header.file().into_iter().chain(files);
    let pictures = found_pictures(files.cloned(), pictures, cx);
    phone(id, business)
        .pictures(among(pictures))
        .says([Said::from(sent)])
}
