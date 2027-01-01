//! One of the two templates that are compared: its name and its phone.

use blank_theme::ActiveTheme;
use gpui::{Context, Div, FontWeight, div, prelude::*, px};

use super::compare::CompareTemplates;

impl CompareTemplates {
    /// The half of the page for the template at `at`.
    pub(super) fn side(&self, at: usize, cx: &Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let side = &self.sides[at];
        let template = side.template.as_ref();
        let name = template.map_or("No template".to_string(), |template| template.name.clone());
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
            );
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
        half.child(phone)
    }
}
