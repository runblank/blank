//! The templates in the form of a group.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use gpui::{AnyElement, Context, Div, div, prelude::*, px};

use super::group_form::TemplateGroupForm;
use crate::whatsapp::TemplateKey;

impl TemplateGroupForm {
    /// The templates one under the other. The one the phone shows is marked.
    pub(super) fn rows(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.templates.iter().enumerate();
        let rows: Vec<AnyElement> = rows.map(|(at, key)| self.row(at, key, cx)).collect();
        div().flex().flex_col().children(rows)
    }

    fn row(&self, at: usize, template: &TemplateKey, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors;
        let shown = self.shown.is(template);
        let leaves = self.leaves(template).map(|group| {
            div()
                .ml(px(10.0))
                .text_color(colors.soft)
                .child(format!("Leaves {group}"))
        });
        let remove = Button::new(("remove-template", at), format!("Remove {}", template.name))
            .quiet()
            .icon_only(icons::X)
            .soft()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.remove(at, cx);
            }));
        let key = template.clone();
        div()
            .id(("template", at))
            .flex()
            .items_center()
            .h(px(36.0))
            .px(px(8.0))
            .border_b_1()
            .border_color(colors.line)
            .cursor_pointer()
            .when(shown, |row| row.bg(colors.pick))
            .when(!shown, |row| row.hover(move |row| row.bg(colors.hover)))
            .on_click(cx.listener(move |this, _, _, cx| this.show(Some(key.clone()), cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(template.name.clone()),
            )
            .children(leaves)
            .child(div().ml(px(6.0)).child(remove))
            .into_any_element()
    }

    fn remove(&mut self, at: usize, cx: &mut Context<Self>) {
        if at >= self.templates.len() {
            return;
        }
        let gone = self.templates.remove(at);
        if self.shown.is(&gone) {
            self.show(self.templates.first().cloned(), cx);
        }
        self.templates_changed(cx);
    }
}
