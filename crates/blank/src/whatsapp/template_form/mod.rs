//! Making and changing a template.

mod asking;
mod beside;
pub mod library;
pub mod ready;
pub mod use_ready;

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use blank_theme::ActiveTheme;
use blank_whatsapp::{Template, rules::template::settle};
use gpui::{App, Context, Div, IntoElement, Render, Window, div, prelude::*, px};

use self::beside::Beside;
use crate::whatsapp::{
    Frame, PlaceView, TemplateStart,
    parts::{form_page, template_phone},
};

/// The width of the band with the phone.
const PHONE_BAND: f32 = 334.0;

/// The form of a template.
///
/// Every change goes into `template` first. What the fields, the mistakes and the phone show
/// follows from it.
pub struct TemplateForm {
    frame: Frame,
    template: Template,
    beside: Beside,
}

impl TemplateForm {
    pub fn new(_start: TemplateStart, frame: Frame, cx: &mut Context<Self>) -> Self {
        let template = Template {
            language: "English".to_string(),
            ..Template::default()
        };
        let mut this = Self {
            frame,
            template,
            beside: Beside::default(),
        };
        this.read_business(cx);
        this
    }

    /// The template as Meta would get it: a kind has only the parts it can have.
    fn finished(&self) -> Template {
        let mut template = self.template.clone();
        settle(&mut template);
        template
    }

    fn phone(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        phone_band(
            template_phone(
                "template-phone",
                self.beside.business.clone(),
                &self.finished(),
                None,
                cx,
            ),
            cx,
        )
    }
}

/// The band at the right of a form, with the phone in it.
fn phone_band(phone: impl IntoElement, cx: &App) -> Div {
    let colors = cx.theme().colors;
    div()
        .flex_none()
        .w(px(PHONE_BAND))
        .h_full()
        .py(px(12.0))
        .overflow_hidden()
        .border_l_1()
        .border_color(colors.line)
        .bg(colors.band)
        .child(phone)
}

impl PlaceView for TemplateForm {
    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Number) {
            self.read_business(cx);
        }
    }
}

impl Render for TemplateForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .child(form_page())
            .child(self.phone(cx))
    }
}
