use std::rc::Rc;

use blank_whatsapp::{FileRef, Flow, Product};
use gpui::{
    App, Div, Entity, ImageSource, ObjectFit, SharedString, Stateful, Svg, Window, div, img,
    prelude::*,
};

use super::{Zoom, colors, phone::icon, touched::Touched};
use crate::icons;

/// Gives the picture behind a file, when it is there.
pub(super) type Pictures = Rc<dyn Fn(&FileRef) -> Option<ImageSource>>;

/// How amounts and moments are written. The app knows the clock and the currencies, so the
/// phone asks it for the words.
#[derive(Clone, Copy)]
pub struct Words {
    /// An amount in the smallest unit of the currency with this code: `₹18,400`.
    pub money: fn(i64, &str) -> String,
    /// The day of a moment in seconds since 1970: `January 5, 2027`.
    pub date: fn(i64) -> String,
    /// The time of that moment: `11:30 am`.
    pub time: fn(i64) -> String,
    /// How many days lie between today and the day of that moment. Less than 0 when it has
    /// passed.
    pub days_until: fn(i64) -> i64,
    /// The day so many days from today, as a form shows it: `Tue, Jan 5, 2027`.
    pub day: fn(i64) -> String,
}

/// Is told which screen of a flow a person goes to, or that they close it.
pub(super) type OnScreen = Rc<dyn Fn(Option<usize>, &mut Window, &mut App)>;

/// What every part of the chat needs to draw itself.
#[derive(Clone)]
pub(super) struct Brush {
    pub(super) zoom: Zoom,
    pub(super) business: SharedString,
    pub(super) words: Option<Words>,
    pub(super) pictures: Option<Pictures>,
    /// What a person sees who opens the catalog.
    pub(super) catalog: Rc<[Product]>,
    /// The flow that opens from a button in the chat.
    pub(super) flow: Option<Rc<Flow>>,
    /// Who decides which screen of the flow is open, when the phone doesn't.
    pub(super) on_screen: Option<OnScreen>,
    pub(super) touched: Entity<Touched>,
    /// Which message of the chat is drawn, counted from the top.
    pub(super) message: usize,
}

impl Brush {
    /// Makes a button open the sheet of this message, or of one of its cards.
    pub(super) fn opens(&self, card: usize, button: Div) -> Stateful<Div> {
        let (touched, message) = (self.touched.clone(), self.message);
        let id = SharedString::from(format!("opens-{message}-{card}"));
        self.taps(id, button, move |_, cx| {
            touched.update(cx, |touched, cx| touched.open(message, card, cx));
        })
    }

    /// Makes a part do something when it is tapped.
    pub(super) fn taps(
        &self,
        id: impl Into<SharedString>,
        part: Div,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        part.id(id.into())
            .cursor_pointer()
            .on_click(move |_, window, cx| act(window, cx))
    }

    /// The picture behind a file, when it is there.
    pub(super) fn source(&self, file: Option<&FileRef>) -> Option<ImageSource> {
        self.pictures.as_ref()?(file?)
    }

    /// A picture that fills its room, with these round corners at the top and at the bottom.
    /// An icon of the size `icon` stands there while the picture is missing.
    pub(super) fn picture(&self, file: Option<&FileRef>, corners: (f32, f32), icon: f32) -> Div {
        let (top, bottom) = (self.zoom.px(corners.0), self.zoom.px(corners.1));
        let room = div()
            .relative()
            .rounded_t(top)
            .rounded_b(bottom)
            .bg(colors::media());
        match self.source(file) {
            Some(source) => room.child(
                img(source)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .rounded_t(top)
                    .rounded_b(bottom),
            ),
            None => room
                .flex()
                .items_center()
                .justify_center()
                .child(self.missing(icons::IMAGE, icon)),
        }
    }

    /// The icon of something that isn't there yet.
    fn missing(&self, drawing: &[u8], size: f32) -> Svg {
        icon(drawing, size, colors::media_icon(), self.zoom)
    }

    /// The picture at the top of a message, a little apart from its edge.
    pub(super) fn top_picture(&self, file: Option<&FileRef>) -> Div {
        let high = match self.source(file) {
            Some(_) => 112.0,
            None => 92.0,
        };
        at_top(self.picture(file, (7.0, 7.0), 26.0), high, self.zoom)
    }

    /// An icon where a video, a document or a place stands at the top of a message.
    pub(super) fn top_icon(&self, drawing: &[u8]) -> Div {
        let room = div()
            .flex()
            .items_center()
            .justify_center()
            .rounded(self.zoom.px(7.0))
            .bg(colors::media())
            .child(self.missing(drawing, 26.0));
        at_top(room, 92.0, self.zoom)
    }
}

/// Puts a picture to the top of a message, where it stands a little over the words.
fn at_top(picture: Div, high: f32, zoom: Zoom) -> Div {
    picture
        .relative()
        .top(zoom.px(3.0))
        .mx(zoom.px(3.0))
        .h(zoom.px(high))
}
