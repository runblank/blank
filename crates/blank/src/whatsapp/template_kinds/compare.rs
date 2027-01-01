//! Comparing two templates.

use gpui::{Context, IntoElement, Render, SharedString, Task, Window, div, prelude::*};

use super::shown::ShownTemplate;
use crate::whatsapp::{Frame, PlaceView, TemplateKey, links::one::read_shown_name};

/// One of the two templates.
pub(super) struct Side {
    pub template: Option<TemplateKey>,
    pub shown: ShownTemplate,
}

/// Two templates side by side.
pub struct CompareTemplates {
    frame: Frame,
    pub(super) sides: [Side; 2],
    /// The name customers see above a chat.
    pub(super) business: SharedString,
    _naming: Option<Task<()>>,
}

impl CompareTemplates {
    pub fn new(
        first: Option<TemplateKey>,
        second: Option<TemplateKey>,
        frame: Frame,
        cx: &mut Context<Self>,
    ) -> Self {
        let naming = read_shown_name(&frame, None, cx, |this: &mut Self, name, cx| {
            this.business = name.into();
            cx.notify();
        });
        let side = |cx: &mut Context<Self>| Side {
            template: None,
            shown: ShownTemplate::new(&frame, cx),
        };
        let mut this = Self {
            sides: [side(cx), side(cx)],
            frame,
            business: SharedString::default(),
            _naming: naming,
        };
        for (at, template) in [first, second].into_iter().enumerate() {
            this.show(at, template, cx);
        }
        this
    }

    fn show(&mut self, at: usize, template: Option<TemplateKey>, cx: &mut Context<Self>) {
        let side = &mut self.sides[at];
        side.template.clone_from(&template);
        let mine: fn(&mut Self) -> &mut ShownTemplate = match at {
            0 => |this| &mut this.sides[0].shown,
            _ => |this| &mut this.sides[1].shown,
        };
        side.shown.show(&self.frame, template, mine, cx);
    }
}

impl PlaceView for CompareTemplates {}

impl Render for CompareTemplates {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sides = [0, 1].map(|at| self.side(at, cx));
        div().flex().flex_1().min_w_0().min_h_0().children(sides)
    }
}
