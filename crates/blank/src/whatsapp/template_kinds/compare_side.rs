//! One of the two templates that are compared: its name, its figures and its phone.

use blank_theme::ActiveTheme;
use blank_ui::Button;
use gpui::{AnyElement, Context, Div, FontWeight, IntoElement, div, prelude::*, px};

use super::compare::CompareTemplates;
use crate::whatsapp::parts::{StateMark, StateTone, amount::count};

/// The height of one line of the figures.
const LINE: f32 = 20.0;

impl CompareTemplates {
    /// The half of the page for the template at `at`.
    pub(super) fn side(&self, at: usize, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let side = &self.sides[at];
        let template = side.template.as_ref();
        let name = template.map_or("No template".to_string(), |template| template.name.clone());
        let words = match template {
            Some(_) => "Change",
            None => "Choose",
        };
        let change = Button::new(("change-template", at), words).plain();
        let change = change.on_click(cx.listener(move |this, _, window, cx| {
            this.choose(at, window, cx);
        }));
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name),
            )
            .child(change);
        let half = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .pt(px(14.0))
            .px(px(26.0))
            .when(at > 0, |half| half.border_l_1().border_color(colors.line))
            .child(top);
        if template.is_none() {
            return half;
        }
        let phone = side
            .shown
            .phone(("compared", at), self.business.clone(), cx);
        let phone = div().flex_1().min_h_0().py(px(12.0)).child(phone);
        half.child(self.lines(at, cx)).child(phone)
    }

    /// What is known about the template at `at`, one line under the other.
    fn lines(&self, at: usize, cx: &Context<Self>) -> Div {
        let figures = self.figures.as_ref().map(|figures| &figures[at]);
        let sent = figures.map(|figures| figures.sent).or(self.sides[at].sent);
        let reason = figures.and_then(|figures| figures.top_reason.clone());
        let lines: [(&str, Option<AnyElement>); 3] = [
            ("Sent", sent.map(|sent| count(sent).into_any_element())),
            (
                "Blocked by",
                self.is_blocked_less(at).map(|less| {
                    let mark = match less {
                        true => StateMark::new(StateTone::Good, "Fewer people"),
                        false => StateMark::new(StateTone::Bad, "More people"),
                    };
                    mark.into_any_element()
                }),
            ),
            (
                "Main reason for blocking",
                reason.map(IntoElement::into_any_element),
            ),
        ];
        let soft = cx.theme().colors.soft;
        let column = || div().flex().flex_col().gap(px(5.0));
        let line = || div().flex().items_center().h(px(LINE)).whitespace_nowrap();
        let mut names = column().flex_none().text_color(soft);
        let mut values = column().flex_1().min_w_0();
        for (name, value) in lines {
            names = names.child(line().child(name));
            values = values.child(line().children(value));
        }
        div()
            .flex()
            .flex_none()
            .gap(px(20.0))
            .mt(px(10.0))
            .mb(px(2.0))
            .child(names)
            .child(values)
    }

    /// Whether fewer people blocked the template at `at` than the other one. `None` while Meta
    /// hasn't said it about both.
    fn is_blocked_less(&self, at: usize) -> Option<bool> {
        let [first, second] = self.figures.as_ref()?;
        let first_is_less = first.blocked_of_1000? <= second.blocked_of_1000?;
        Some(first_is_less == (at == 0))
    }
}
