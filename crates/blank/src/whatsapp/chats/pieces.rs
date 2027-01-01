//! The pieces a message is put together from: a picture, a file, a contact, the message it
//! answers, the buttons under it.

use blank_theme::ActiveTheme;
use blank_ui::icons;
use gpui::{
    AnyElement, App, Div, FontWeight, ImageSource, ObjectFit, Pixels, SharedString, Stateful,
    Window, div, img, prelude::*, px, rgb, svg,
};

/// How wide a picture, a video or a place stands in a bubble.
pub const PICTURE_WIDTH: f32 = 232.0;

/// A picture of `width` by `height`, filled to its edges. An empty one while its file is not
/// here yet.
pub fn picture(source: Option<ImageSource>, width: f32, height: f32, cx: &App) -> Div {
    div()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .mt(px(1.0))
        .mb(px(5.0))
        .rounded(px(5.0))
        .overflow_hidden()
        .bg(cx.theme().colors.bone)
        .children(source.map(|source| {
            img(source)
                .size_full()
                .rounded(px(5.0))
                .object_fit(ObjectFit::Cover)
        }))
}

/// Makes the bubble it stands in at least `width` wide, as far as the chat has room for that.
pub fn room(width: f32) -> Div {
    let width = div().w(px(width)).h_0();
    div().h_0().overflow_hidden().child(width)
}

/// A video: a dark field with the sign to play it.
pub fn video() -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .w(px(PICTURE_WIDTH))
        .h(px(132.0))
        .mt(px(1.0))
        .mb(px(5.0))
        .rounded(px(5.0))
        .bg(rgb(0x1f2a33))
        .child(
            svg()
                .data(icons::PLAY)
                .size(px(28.0))
                .text_color(gpui::white()),
        )
}

/// A name with a line under it, after a square or a round sign.
fn two_lines(sign: Div, name: SharedString, under: SharedString, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_w(px(214.0))
        .pt(px(3.0))
        .pb(px(2.0))
        .child(sign)
        .child(
            div()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::MEDIUM).child(name))
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.0))
                        .text_color(cx.theme().colors.soft)
                        .child(under),
                ),
        )
}

fn sign(mine: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .bg(if mine { colors.bg } else { colors.fill })
        .text_color(colors.soft)
}

/// A document: its name and its size.
pub fn file(name: SharedString, size: SharedString, mine: bool, cx: &App) -> Div {
    let sign = sign(mine, cx).rounded(px(5.0)).child(
        svg()
            .data(icons::FILE_TEXT)
            .size(px(18.0))
            .text_color(cx.theme().colors.soft),
    );
    two_lines(sign, name, size, cx)
}

/// Somebody's contact: the first letters of their name, the name and the phone number.
pub fn contact(name: SharedString, phone: SharedString, mine: bool, cx: &App) -> Div {
    let sign = sign(mine, cx)
        .rounded_full()
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(first_letters(&name));
    two_lines(sign, name, phone, cx)
}

/// The first letters of the first two words of a name.
pub fn first_letters(name: &str) -> String {
    name.split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .collect()
}

/// The message this one answers: who wrote it and its words, each on one line.
pub fn quote(who: SharedString, words: SharedString, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .max_w(px(420.0))
        .mt(px(1.0))
        .mb(px(6.0))
        .pt(px(4.0))
        .pb(px(5.0))
        .px(px(9.0))
        .border_l(px(3.0))
        .border_color(colors.main)
        .rounded(px(4.0))
        .bg(colors.bg)
        .child(
            div()
                .truncate()
                .text_size(px(12.0))
                .line_height(px(16.0))
                .font_weight(FontWeight::SEMIBOLD)
                .child(who),
        )
        .child(
            div()
                .truncate()
                .line_height(px(17.0))
                .text_color(colors.soft)
                .child(words),
        )
}

/// A button as the customer has it under the message. `first` has more room above it.
pub fn button_line(icon: &'static [u8], words: SharedString, first: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex()
        .items_center()
        .gap(px(7.0))
        .mt(px(if first { 8.0 } else { 4.0 }))
        .pt(px(if first { 8.0 } else { 6.0 }))
        .border_t_1()
        .border_color(colors.edge)
        .text_color(colors.wait)
        .font_weight(FontWeight::MEDIUM)
        .child(
            svg()
                .data(icon)
                .flex_none()
                .size(px(14.0))
                .text_color(colors.wait),
        )
        .child(div().min_w_0().child(words))
}

/// The small words at the end of a message, such as how to stop offers.
pub fn footer(words: SharedString, cx: &App) -> Div {
    div()
        .mt(px(4.0))
        .text_size(px(11.0))
        .line_height(px(14.0))
        .text_color(cx.theme().colors.soft)
        .child(words)
}

/// Blue words that do something, under a line.
pub fn link_line(id: &'static str, words: &'static str, cx: &App) -> Stateful<Div> {
    let colors = cx.theme().colors;
    div()
        .id(id)
        .mt(px(6.0))
        .pt(px(6.0))
        .border_t_1()
        .border_color(colors.edge)
        .text_color(colors.wait)
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .child(words)
}

/// How wide what was asked gets at most, beside the answer.
const WIDEST_ASKED: f32 = 220.0;

/// Lines of what somebody filled in: what was asked at the left, their answer at the right.
pub fn answers(lines: Vec<(SharedString, AnyElement)>, window: &Window, cx: &App) -> Div {
    let soft = cx.theme().colors.soft;
    let widest = lines
        .iter()
        .map(|(asked, _)| words_width(asked, window))
        .fold(px(0.0), Pixels::max)
        .ceil()
        .min(px(WIDEST_ASKED));
    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .mt(px(5.0))
        .mb(px(2.0))
        .children(lines.into_iter().map(|(asked, answer)| {
            div()
                .flex()
                .gap(px(18.0))
                .child(div().flex_none().w(widest).text_color(soft).child(asked))
                .child(div().flex_1().min_w_0().child(answer))
        }))
}

/// How wide words stand on one line in the size of a message.
fn words_width(words: &SharedString, window: &Window) -> Pixels {
    let run = window.text_style().to_run(words.len());
    let one_line = SharedString::from(words.replace('\n', " "));
    window
        .text_system()
        .shape_line(one_line, px(13.0), &[run], None)
        .width()
}
