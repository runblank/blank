//! A dialog over the dimmed window.

use std::rc::Rc;

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons};
use gpui::{
    AnyElement, App, BoxShadow, Deferred, Div, FocusHandle, FontWeight, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, RenderOnce, SharedString, Stateful, Window, anchored, deferred,
    div, point, prelude::*, px,
};

/// Closes what is open.
pub type Close = Rc<dyn Fn(&mut Window, &mut App)>;

/// The room that stays free around a dialog in a small window.
const ROOM: f32 = 8.0;

/// A dialog: a title with a cross, what it is about, and buttons at the bottom. It lies over
/// the whole window wherever it is made. The cross, Esc and a press beside it close it.
///
/// Focus its handle, or a field inside, when you open it, so that it gets the keys.
#[derive(IntoElement)]
pub struct Dialog {
    title: SharedString,
    focus: FocusHandle,
    close: Close,
    width: f32,
    height: Option<f32>,
    lift: f32,
    bar: Option<AnyElement>,
    body: Vec<AnyElement>,
    footer: Vec<AnyElement>,
}

impl Dialog {
    /// A large dialog, 1040 wide and 672 high.
    pub fn new(
        title: impl Into<SharedString>,
        focus: &FocusHandle,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            focus: focus.clone(),
            close: Rc::new(close),
            width: 1040.0,
            height: Some(672.0),
            lift: 0.0,
            bar: None,
            body: Vec::new(),
            footer: Vec::new(),
        }
    }

    /// Makes it this wide and high.
    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = width;
        self.height = Some(height);
        self
    }

    /// Stands it higher than the middle of the window, as if it were `lift` taller at the
    /// bottom.
    pub fn lift(mut self, lift: f32) -> Self {
        self.lift = lift;
        self
    }

    /// Makes it a small one, for a question: 460 wide, as high as what it says, a little
    /// above the middle, and without lines between its parts.
    pub fn small(mut self) -> Self {
        self.width = 460.0;
        self.height = None;
        self.lift = 120.0;
        self
    }

    /// Puts something between the title and the line under it, such as a search field.
    pub fn bar(mut self, bar: impl IntoElement) -> Self {
        self.bar = Some(bar.into_any_element());
        self
    }

    /// Adds something to the line at the bottom. A `div().flex_1()` puts what follows at the
    /// right.
    pub fn footer(mut self, child: impl IntoElement) -> Self {
        self.footer.push(child.into_any_element());
        self
    }

    fn header(&self, cx: &App) -> Div {
        let close = self.close.clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(52.0))
            .pt(px(4.0))
            .pl(px(20.0))
            .pr(px(14.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(17.0))
                    .line_height(px(22.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(cx.theme().colors.ink)
                    .child(self.title.clone()),
            )
            .child(
                Button::new("dialog-close", "")
                    .quiet()
                    .icon_only(icons::X)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
    }
}

impl ParentElement for Dialog {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.body.extend(elements);
    }
}

/// Lays what has the frame of a dialog over the dimmed window. A press beside it closes it.
pub fn over_window(frame: Stateful<Div>, close: Close, window: &Window, cx: &App) -> Deferred {
    let whole = window.viewport_size();
    let dimmed = div()
        .id("dialog-dimmed")
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .w(whole.width)
        .h(whole.height)
        .bg(cx.theme().colors.dimmed)
        .on_mouse_down(MouseButton::Left, move |_: &MouseDownEvent, window, cx| {
            close(window, cx);
        })
        .child(frame.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()));
    deferred(anchored().position(point(px(0.0), px(0.0))).child(dimmed)).with_priority(1)
}

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors;
        let whole = window.viewport_size();
        let lines = self.height.is_some();
        let has_footer = lines || !self.footer.is_empty();
        let header = self.header(cx);
        let (by_press, by_key) = (self.close.clone(), self.close);
        let body = div()
            .flex()
            .flex_col()
            .min_h_0()
            .when(lines, |this| {
                this.flex_1()
                    .border_t_1()
                    .border_b_1()
                    .border_color(colors.line)
            })
            .children(self.body);
        let footer = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(52.0))
            .pl(px(20.0))
            .pr(px(14.0))
            .children(self.footer);
        let frame = div()
            .id("dialog")
            .occlude()
            .flex()
            .flex_col()
            .w(px(self.width))
            .max_w(whole.width - px(2.0 * ROOM))
            .max_h(whole.height - px(2.0 * ROOM))
            .when_some(self.height, |this, height| this.h(px(height)))
            .mb(px(self.lift))
            .rounded(px(10.0))
            .border_1()
            .border_color(colors.edge)
            .bg(colors.bg)
            .shadow(vec![
                BoxShadow::new(px(0.0), px(18.0), colors.shade).blur_radius(px(50.0)),
            ])
            .overflow_hidden()
            .text_body()
            .text_color(colors.ink)
            .track_focus(&self.focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    by_key(window, cx);
                }
            })
            .child(header)
            .children(self.bar)
            .child(body)
            .when(has_footer, |this| this.child(footer));
        over_window(frame, by_press, window, cx)
    }
}
