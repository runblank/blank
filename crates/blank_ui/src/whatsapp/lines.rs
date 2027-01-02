use blank_theme::ActiveTheme;
use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, IntoElement, RenderOnce, SharedString, Window,
    div, prelude::*, px, svg,
};

use crate::icons;

/// How high the bars of a voice message are. It is the same picture for every message.
const WAVE: [f32; 25] = [
    5.0, 9.0, 14.0, 8.0, 12.0, 17.0, 10.0, 6.0, 13.0, 18.0, 11.0, 7.0, 15.0, 9.0, 12.0, 6.0, 10.0,
    16.0, 8.0, 5.0, 11.0, 14.0, 7.0, 9.0, 4.0,
];

/// A file in one of Blank's own chats: its icon, its name and a small line, such as its size.
/// `mine` is for a message from the business, which stands on another ground.
pub fn file_line(
    name: impl Into<SharedString>,
    small: impl Into<SharedString>,
    mine: bool,
    cx: &App,
) -> Div {
    let picture = svg()
        .data(icons::FILE_TEXT)
        .size(px(18.0))
        .text_color(cx.theme().colors.soft);
    with_lines(
        square(mine, cx).rounded(px(5.0)).child(picture),
        name,
        small,
        cx,
    )
}

/// A contact in one of Blank's own chats: the letters of a person, the name and the number.
pub fn contact_line(
    letters: impl Into<SharedString>,
    name: impl Into<SharedString>,
    small: impl Into<SharedString>,
    mine: bool,
    cx: &App,
) -> Div {
    let picture = square(mine, cx)
        .rounded_full()
        .text_color(cx.theme().colors.soft)
        .text_size(px(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(letters.into());
    with_lines(picture, name, small, cx)
}

fn square(mine: bool, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(34.0))
        .bg(if mine { colors.bg } else { colors.fill })
}

fn with_lines(
    picture: Div,
    name: impl Into<SharedString>,
    small: impl Into<SharedString>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.0))
        .min_w(px(214.0))
        .pt(px(3.0))
        .pb(px(2.0))
        .child(picture)
        .child(
            div()
                .min_w_0()
                .child(div().font_weight(FontWeight::MEDIUM).child(name.into()))
                .child(
                    div()
                        .text_size(px(12.0))
                        .text_color(cx.theme().colors.soft)
                        .child(small.into()),
                ),
        )
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A voice message in one of Blank's own chats: the button that plays it, its wave and how
/// long it is.
#[derive(IntoElement)]
pub struct VoiceLine {
    id: ElementId,
    length: SharedString,
    heard: Option<f32>,
    on_click: Option<OnClick>,
}

impl VoiceLine {
    pub fn new(id: impl Into<ElementId>, length: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            length: length.into(),
            heard: None,
            on_click: None,
        }
    }

    /// It plays right now, and this much of it was heard, from 0 to 1.
    pub fn plays(mut self, heard: f32) -> Self {
        self.heard = Some(heard);
        self
    }

    /// What a click on its button does.
    pub fn on_click(mut self, act: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(act));
        self
    }
}

impl RenderOnce for VoiceLine {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let drawing = if self.heard.is_some() {
            icons::SQUARE
        } else {
            icons::PLAY
        };
        let heard = self.heard.unwrap_or(0.0) * WAVE.len() as f32;
        let bars = WAVE.iter().enumerate().map(|(at, high)| {
            let color = if (at as f32) < heard {
                colors.main
            } else {
                colors.mark
            };
            div().w(px(3.0)).h(px(*high)).rounded(px(2.0)).bg(color)
        });
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .w(px(268.0))
            .max_w_full()
            .mt(px(7.0))
            .mb(px(4.0))
            .child(
                div()
                    .id(self.id)
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.0))
                    .rounded_full()
                    .border_1()
                    .border_color(colors.edge)
                    .bg(colors.bg)
                    .hover(|button| button.bg(colors.btn_over))
                    .cursor_pointer()
                    .when_some(self.on_click, |button, act| button.on_click(act))
                    .child(svg().data(drawing).size(px(13.0)).text_color(colors.ink)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(20.0))
                    .children(bars),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.0))
                    .text_color(colors.soft)
                    .child(self.length),
            )
    }
}
