//! Text inside a thread's emails.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    App, Bounds, Context, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Render, SharedString, Style, TextAlign, TextRun, Window, WrappedLine, div,
    prelude::*, px, relative,
};

/// Text that wraps at the width it is given and keeps its own line breaks.
pub struct MailText {
    content: SharedString,
}

impl MailText {
    /// Text showing `text`.
    pub fn new(text: impl Into<String>, _cx: &mut Context<Self>) -> Self {
        Self {
            content: text.into().into(),
        }
    }

    /// Changes the text shown.
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        let text: SharedString = text.into().into();
        if self.content != text {
            self.content = text;
            cx.notify();
        }
    }
}

impl Render for MailText {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        div()
            .id(("mail-text", cx.entity_id()))
            .relative()
            .w_full()
            .min_w_0()
            .text_body()
            .text_color(colors.ink)
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .opacity(0.0)
                    .child(self.content.clone()),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .child(MailTextElement { text: cx.entity() }),
            )
    }
}

struct MailTextElement {
    text: gpui::Entity<MailText>,
}

struct Prepaint {
    lines: Vec<WrappedLine>,
    bounds: Bounds<Pixels>,
    line_height: Pixels,
}

impl Element for MailTextElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let text = self.text.read(cx).content.clone();
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.pixel_snap(
            style
                .line_height
                .to_pixels(font_size.into(), window.rem_size()),
        );
        let colors = cx.theme().colors;
        let runs = [TextRun {
            len: text.len(),
            font: style.font(),
            color: colors.ink,
            background_color: None,
            underline: None,
            strikethrough: None,
        }];
        let lines = window
            .text_system()
            .shape_text(
                text.clone(),
                font_size,
                &runs,
                Some(bounds.size.width),
                None,
            )
            .map(|lines| lines.into_iter().collect())
            .unwrap_or_default();
        Prepaint {
            lines,
            bounds,
            line_height,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let lines = std::mem::take(&mut prepaint.lines);
        let bounds = prepaint.bounds;
        let line_height = prepaint.line_height;
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            let mut y = bounds.top();
            for line in &lines {
                line.paint(
                    gpui::point(bounds.left(), y),
                    line_height,
                    TextAlign::Left,
                    Some(bounds),
                    window,
                    cx,
                )
                .ok();
                y += line_height * ((line.wrap_boundaries().len() + 1) as f32);
            }
        });
    }
}
