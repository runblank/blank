//! One group of templates beside all groups.

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, TemplateGroup as Group, TemplateOf, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{TextStyles, sizes::CORNER_CONTAINER};
use gpui::{
    AnyElement, App, Context, Div, FontWeight, IntoElement, Render, Stateful, Task, Window, div,
    prelude::*, px,
};

use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateKey,
    parts::{SidePanel, amount::count, ask},
};

/// The side panel of one group.
pub struct TemplateGroup {
    name: String,
    frame: Frame,
    /// The group of this name. The one before it shows until this one was read.
    found: Option<Group>,
    reading: Option<Task<()>>,
}

impl TemplateGroup {
    pub fn new(name: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            name,
            frame,
            found: None,
            reading: None,
        };
        this.read(cx);
        this
    }

    /// Reads the group. One that is gone closes the panel.
    fn read(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        let came = |this: &mut Self, groups: Vec<Group>, cx: &mut Context<Self>| {
            this.found = groups.into_iter().find(|group| group.name == this.name);
            if this.found.is_none() {
                this.frame.close_side(cx);
            }
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppTemplateGroups, _>(&frame, Nothing {}, cx, came);
    }

    /// The templates of the group, each with how many of it were delivered.
    fn templates(&self, group: &Group, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let row = |(at, (of, delivered)): (usize, &(TemplateOf, u64))| {
            let frame = self.frame.clone();
            let template = TemplateKey {
                name: of.name.clone(),
                language: of.language.clone(),
            };
            div()
                .id(("group-template", at))
                .flex()
                .flex_none()
                .items_center()
                .h(px(32.0))
                .px(px(8.0))
                .rounded(px(CORNER_CONTAINER))
                .cursor_pointer()
                .hover(move |style| style.bg(colors.hover))
                .on_click(move |_, _, cx| {
                    let template = template.clone();
                    frame.open(Place::Template { template }, cx);
                })
                .child(div().flex_1().min_w_0().truncate().child(of.name.clone()))
                .child(
                    div()
                        .ml(px(10.0))
                        .text_color(colors.soft)
                        .child(count(*delivered)),
                )
                .into_any_element()
        };
        let rows: Vec<AnyElement> = group.templates.iter().enumerate().map(row).collect();
        div()
            .id("group-templates")
            .flex()
            .flex_col()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(12.0))
            .py(px(10.0))
            .children(rows)
    }
}

/// How often the templates of a group were sent, delivered and read.
fn figures(group: &Group, cx: &App) -> Div {
    let figures = [
        ("Sent", group.sent),
        ("Delivered", group.delivered),
        ("Read", group.read),
    ];
    let figures = figures.map(|(words, figure)| {
        let figure = div()
            .text_size(px(16.0))
            .line_height(px(22.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(count(figure));
        let words = div()
            .text_meta()
            .line_height(px(20.0))
            .text_color(cx.theme().colors.soft)
            .child(words);
        div().child(figure).child(words)
    });
    div()
        .flex()
        .flex_none()
        .gap(px(28.0))
        .pt(px(12.0))
        .px(px(20.0))
        .pb(px(2.0))
        .children(figures)
}

impl PlaceView for TemplateGroup {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::TemplateGroup { name } = place else {
            return false;
        };
        if self.name != *name {
            self.name = name.clone();
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Templates) {
            self.read(cx);
        }
    }
}

impl Render for TemplateGroup {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some(group) = &self.found else {
            return SidePanel::new(self.name.clone(), close);
        };
        let mut panel = SidePanel::new(group.name.clone(), close);
        if !group.about.is_empty() {
            panel = panel.about(group.about.clone());
        }
        let form = Place::TemplateGroupForm {
            group: Some(group.name.clone()),
        };
        panel
            .action(self.frame.opens("edit-group", "Edit", form).plain())
            .child(figures(group, cx))
            .child(self.templates(group, cx))
    }
}
