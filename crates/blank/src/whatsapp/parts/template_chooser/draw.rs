//! How a chooser looks.

use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, whatsapp::with_samples};
use blank_whatsapp::SentTemplate;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, FontWeight, KeyDownEvent, Render, Stateful, Window,
    div, prelude::*, px,
};

use super::{
    ChooserEvent, TemplateChooser,
    keys::{is, named},
    row::template_row,
    slots::special_with,
    template_with,
};
use crate::whatsapp::parts::{
    Dialog, FindKey, Notice, amount::count, list_count, sent_phone, template_phone,
};

impl TemplateChooser {
    /// The search field and the filters, and at the right how many there are.
    fn bar(&self, cx: &mut Context<Self>) -> Div {
        let shown = self.pages.read(cx).is_shown();
        let all = self.active.filter(|_| !shown).zip(self.total);
        let words = all.map(|(active, total)| match self.is_plain(cx) {
            true => format!("{} active", count(active)),
            false => format!("{} of {}", count(total), count(active)),
        });
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(42.0))
            .pl(px(20.0))
            .pr(px(20.0))
            .pb(px(8.0))
            .child(
                // A search field without words leaves Enter to whoever holds it.
                div()
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "enter" {
                            cx.stop_propagation();
                            this.key(FindKey::Enter, window, cx);
                        }
                    }))
                    .child(self.find.clone()),
            )
            .child(self.filters.clone())
            .children(words.map(|words| list_count(words, cx)))
    }

    fn list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let search = self.find.read(cx).words(cx).to_string();
        let mut lines: Vec<AnyElement> = Vec::new();
        for (words, rows) in self.groups(cx) {
            lines.extend(words.map(|words| {
                div()
                    .flex_none()
                    .pt(px(12.0))
                    .pb(px(5.0))
                    .px(px(20.0))
                    .text_meta()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.soft)
                    .child(words)
                    .into_any_element()
            }));
            for line in rows {
                let template = named(line);
                let chosen = self.chosen.as_ref().is_some_and(|chosen| is(line, chosen));
                let row = template_row(line, &search, cx)
                    .id(lines.len())
                    .cursor_pointer()
                    .when(chosen, |row| row.bg(colors.pick))
                    .when(!chosen, |row| row.hover(move |row| row.bg(colors.hover)))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        window.focus(&this.list_focus, cx);
                        this.choose(template.clone(), window, cx);
                    }));
                lines.push(row.into_any_element());
            }
        }
        if self.total == Some(0) {
            let words = div().p(px(26.0)).line_height(px(20.0));
            let words = words.text_color(colors.soft);
            lines.push(words.child("Nothing found.").into_any_element());
        }
        div()
            .id("templates")
            .track_focus(&self.list_focus)
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let key = match event.keystroke.key.as_str() {
                    "up" => FindKey::Up,
                    "down" => FindKey::Down,
                    "enter" => FindKey::Enter,
                    _ => return,
                };
                cx.stop_propagation();
                this.key(key, window, cx);
            }))
            .children(lines)
    }

    /// The name of the chosen template, what stands in the way and a field for each value.
    fn middle(&self, cx: &App) -> Stateful<Div> {
        let notice = self.refused.iter().find(|refusal| refusal.at.is_none());
        let notice = notice.map(|refusal| {
            let notice = Notice::new(refusal.why.clone()).narrow();
            div().mb(px(2.0)).child(notice)
        });
        div()
            .id("template-values")
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(14.0))
            .w(px(216.0))
            .px(px(18.0))
            .py(px(16.0))
            .border_l_1()
            .border_color(cx.theme().colors.line)
            .overflow_y_scroll()
            .children(self.open.as_ref().map(|template| {
                div()
                    .flex_none()
                    .line_height(px(20.0))
                    .font_weight(FontWeight(550.0))
                    .child(template.name.clone())
            }))
            .children(notice)
            .when(!self.values.read(cx).is_empty(), |this| {
                this.child(self.values.clone())
            })
    }

    /// The template as it will arrive, with its samples where a value is missing.
    fn phone(&self, cx: &App) -> Div {
        let colors = cx.theme().colors;
        let phone = self.open.as_ref().map(|template| {
            let fields = self.values.read(cx);
            let (values, products) = (fields.shown(cx), fields.products(cx));
            let special = special_with(template, &values, &products);
            let special = special.filter(|_| self.why.sending.is_some());
            let template = template_with(template, &values);
            let (business, pictures) = (self.why.business.clone(), self.why.pictures.as_ref());
            match special {
                None => template_phone("chosen-template", business, &template, pictures, cx),
                special => {
                    let sent = SentTemplate {
                        special,
                        ..with_samples(&template)
                    };
                    sent_phone("chosen-template", business, sent, pictures, cx)
                }
            }
        });
        div()
            .flex_none()
            .w(px(292.0))
            .py(px(12.0))
            .border_l_1()
            .border_color(colors.line)
            .bg(colors.band)
            .overflow_hidden()
            .children(phone)
    }
}

impl Render for TemplateChooser {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sending = self.why.sending.is_some();
        let chooser = cx.entity();
        let close = cx.listener(|_, _: &ClickEvent, _, cx| cx.emit(ChooserEvent::Closed));
        let take = cx.listener(|this, _: &ClickEvent, _, cx| this.take(cx));
        let words = if sending { "Send" } else { "Use template" };
        let dialog = Dialog::new("Choose a template", &self.focus, move |_, cx| {
            chooser.update(cx, |_, cx| cx.emit(ChooserEvent::Closed));
        });
        let dialog = match &self.from {
            Some(from) => dialog
                .footer(div().text_color(cx.theme().colors.soft).child("From"))
                .footer(div().w(px(112.0)).child(from.clone())),
            None => dialog,
        };
        dialog
            .bar(self.bar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(self.list(cx))
                            .child(self.pages.clone()),
                    )
                    .when(sending, |this| this.child(self.middle(cx)))
                    .child(self.phone(cx)),
            )
            .footer(div().flex_1())
            .footer(
                Button::new("chooser-cancel", "Cancel")
                    .plain()
                    .on_click(close),
            )
            .footer(
                Button::new("chooser-take", words)
                    .disabled(!self.is_ready())
                    .on_click(take),
            )
    }
}
