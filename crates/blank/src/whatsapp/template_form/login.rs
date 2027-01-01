//! The fields of a login code. Its words are Meta's own, and only a little can be chosen.

use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use blank_whatsapp::{CodeText, rules::template::LONGEST_BUTTON};
use gpui::{Context, Div, Stateful, Window, div, prelude::*, px};

use super::{TemplateForm, words::MINUTES};
use crate::whatsapp::parts::{FormText, form_section, tick_mark};

/// The most digits of the minutes.
const MINUTES_DIGITS: usize = 2;

impl TemplateForm {
    /// The section of a login code.
    pub(super) fn login(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let code = &self.template.code;
        let (security, expires) = (code.security, code.expires_minutes.is_some());
        let security = self
            .tick("Add security recommendation", security, cx)
            .on_click(cx.listener(|this, _, _, cx| {
                let code = &mut this.template.code;
                code.security = !code.security;
                this.changed(cx);
            }));
        let words = "Add expiration time for the code";
        let expiry = self
            .tick(words, expires, cx)
            .on_click(cx.listener(|this, _, _, cx| {
                let code = &mut this.template.code;
                code.expires_minutes = match code.expires_minutes {
                    Some(_) => None,
                    None => CodeText::default().expires_minutes,
                };
                this.changed(cx);
            }));
        let minutes = expires.then(|| self.minutes(window, cx));
        let button = self.line(
            "code.button",
            |window, cx| FormText::counted(LONGEST_BUTTON, window, cx),
            window,
            cx,
        );
        form_section(false, cx)
            .child(
                self.cell("Body", MINUTES, cx)
                    .columns(4)
                    .child(div().flex().child(security))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(px(18.0))
                            .mt(px(4.0))
                            .child(expiry)
                            .children(minutes),
                    ),
            )
            .child(self.cell("Button text", "code.button", cx).child(button))
    }

    /// A line with a box to tick.
    pub(super) fn tick(
        &self,
        words: &'static str,
        ticked: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        div()
            .id(words)
            .flex()
            .items_center()
            .gap(px(9.0))
            .h(px(26.0))
            .cursor_pointer()
            .text_body()
            .child(tick_mark(ticked, cx))
            .child(words)
    }

    /// After how many minutes the code expires.
    fn minutes(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = self.line(
            MINUTES,
            |window, cx| {
                FormText::with_input(window, cx, |input| input.with_max_length(MINUTES_DIGITS))
                    .within_a_line()
            },
            window,
            cx,
        );
        div()
            .flex()
            .items_center()
            .gap(px(7.0))
            .text_body()
            .text_color(cx.theme().colors.soft)
            .child("Expires in")
            .child(div().w(px(42.0)).child(field))
            .child("minutes")
    }
}
