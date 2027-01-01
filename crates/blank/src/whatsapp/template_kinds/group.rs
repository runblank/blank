//! One group of templates beside all groups.

use blank_protocol::{
    Nothing, call,
    whatsapp::{Part, TemplateGroup as Group, TemplateOf, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::{
    Button, TextStyles, icons,
    sizes::{CONTROL_HEIGHT, CORNER_CONTAINER},
};
use blank_whatsapp::DeleteTemplateGroup;
use gpui::{
    AnyElement, App, Context, Div, Entity, FontWeight, IntoElement, MouseDownEvent, Render,
    SharedString, Stateful, Subscription, Task, Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateKey,
    parts::{
        Menu, MenuChoice, MenuEvent, Notice, SidePanel, amount::count, ask, popup_under,
        popup_words,
    },
    write::send::run,
};

/// The side panel of one group.
pub struct TemplateGroup {
    name: String,
    frame: Frame,
    /// The group of this name. The one before it shows until this one was read.
    found: Option<Group>,
    /// The menu under the dots. It needs a window, so it is made when it is first drawn.
    menu: Option<(Entity<Menu>, Subscription)>,
    /// The question before the group is deleted is open.
    asks: bool,
    reading: Option<Task<()>>,
    deleting: Option<Task<()>>,
    /// Why it wasn't deleted.
    refused: Option<SharedString>,
}

impl TemplateGroup {
    pub fn new(name: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            name,
            frame,
            found: None,
            menu: None,
            asks: false,
            reading: None,
            deleting: None,
            refused: None,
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

    fn delete(&mut self, cx: &mut Context<Self>) {
        self.asks = false;
        let Some(store) = self.frame.store() else {
            return;
        };
        let asked = self.name.clone();
        let with = DeleteTemplateGroup {
            name: asked.clone(),
        };
        let run = run::<DeleteTemplateGroup>(store, &with, cx);
        self.refused = None;
        self.deleting = Some(cx.spawn(async move |this, cx| {
            let refused = run.await.into_iter().next();
            this.update(cx, |this, cx| {
                this.deleting = None;
                cx.notify();
                // Another group may show by now.
                if this.name == asked {
                    match refused {
                        None => this.frame.close_side(cx),
                        Some(refusal) => this.refused = Some(refusal.why.into()),
                    }
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<Menu> {
        let (menu, _) = self.menu.get_or_insert_with(|| {
            let menu = cx.new(|cx| Menu::new(CONTROL_HEIGHT, window, cx));
            let heard = cx.subscribe(&menu, |this, _, MenuEvent::Taken(_), cx| {
                this.asks = true;
                cx.notify();
            });
            (menu, heard)
        });
        menu.clone()
    }

    /// The dots with what opens under them: the menu, and then the question.
    fn more(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let menu = self.menu(window, cx);
        let toggle = menu.clone();
        let dots = Button::new("group-more", "")
            .quiet()
            .icon_only(icons::ELLIPSIS)
            .disabled(self.deleting.is_some())
            .on_click(move |click, window, cx| {
                let delete = MenuChoice::new("delete", "Delete group").dangerous();
                toggle.update(cx, |menu, cx| {
                    menu.toggle(vec![delete.into()], click, window, cx);
                });
            });
        let question = self
            .asks
            .then(|| popup_under(CONTROL_HEIGHT, self.question(cx)));
        div().relative().child(dots).child(menu).children(question)
    }

    fn question(&self, cx: &mut Context<Self>) -> Div {
        let delete = Button::new("delete-group", "Delete group").plain().full();
        popup_words(cx)
            .child(
                div()
                    .mb(px(9.0))
                    .child("This deletes only the group. You keep the templates."),
            )
            .child(delete.on_click(cx.listener(|this, _, _, cx| this.delete(cx))))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.asks = false;
                cx.notify();
            }))
    }

    /// The templates of the group, each with how many of it were delivered. One that is there
    /// in several languages says which one it is.
    fn templates(&self, group: &Group, cx: &App) -> Stateful<Div> {
        let colors = cx.theme().colors;
        let row = |(at, (of, delivered)): (usize, &(TemplateOf, u64))| {
            let frame = self.frame.clone();
            let mut same = group
                .templates
                .iter()
                .filter(|(one, _)| one.name == of.name);
            let language = same.nth(1).map(|_| {
                div()
                    .flex_none()
                    .text_color(colors.soft)
                    .child(of.language.clone())
            });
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
                .gap(px(10.0))
                .child(div().min_w_0().truncate().child(of.name.clone()))
                .children(language)
                .child(
                    div()
                        .flex_1()
                        .text_right()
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
            self.refused = None;
            self.asks = false;
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Templates) && self.deleting.is_none() {
            self.read(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        let menu = self.menu.as_ref().map(|(menu, _)| menu.clone());
        if let Some(menu) = menu.filter(|menu| menu.read(cx).is_open()) {
            menu.update(cx, |menu, cx| menu.close(cx));
            return true;
        }
        std::mem::take(&mut self.asks)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.deleting.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }
}

impl Render for TemplateGroup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let more = self.more(window, cx);
        let Some(group) = &self.found else {
            return SidePanel::new(self.name.clone(), close);
        };
        let mut panel = SidePanel::new(group.name.clone(), close);
        if !group.about.is_empty() {
            panel = panel.about(group.about.clone());
        }
        if let Some(why) = &self.refused {
            panel = panel.notice(Notice::new(why.clone()));
        }
        let form = Place::TemplateGroupForm {
            group: Some(group.name.clone()),
            templates: Vec::new(),
        };
        panel
            .action(self.frame.opens("edit-group", "Edit", form).plain())
            .action(more)
            .child(figures(group, cx))
            .child(self.templates(group, cx))
    }
}
