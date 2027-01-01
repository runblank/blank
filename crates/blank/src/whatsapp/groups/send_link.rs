//! Sending the link of a group to people.

use blank_protocol::{
    call,
    whatsapp::{Group, GroupOf, Part, WhatsAppNews},
};
use blank_ui::Button;
use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Task, Window, div,
    prelude::*, px,
};

use super::link_people::LinkPeople;
use crate::whatsapp::{
    Frame, PlaceView,
    parts::{Dialog, ask},
};

/// The window that chooses who gets the link.
pub struct SendGroupLink {
    /// The group's id.
    id: String,
    frame: Frame,
    focus: FocusHandle,
    group: Option<Group>,
    /// It needs a window, so it is made when it is first drawn.
    people: Option<Entity<LinkPeople>>,
    reading: Option<Task<()>>,
}

impl SendGroupLink {
    pub fn new(group: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            id: group,
            frame,
            focus: cx.focus_handle(),
            group: None,
            people: None,
            reading: None,
        };
        this.read(cx);
        this
    }

    /// Reads the group. One that is gone closes the window.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, id) = (self.frame.clone(), self.id.clone());
        let came = |this: &mut Self, group: Option<Group>, cx: &mut Context<Self>| {
            let Some(group) = group else {
                return this.frame.close_dialog(cx);
            };
            this.group = Some(group);
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppGroup, _>(&frame, GroupOf { id }, cx, came);
    }
}

impl PlaceView for SendGroupLink {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let people = self.people.as_ref();
        Some(people.map_or_else(|| self.focus.clone(), |people| people.focus_handle(cx)))
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Groups) {
            self.read(cx);
            if let Some(people) = &self.people {
                people.update(cx, LinkPeople::read);
            }
        }
    }
}

impl Render for SendGroupLink {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.people.is_none() {
            let (id, frame) = (self.id.clone(), self.frame.clone());
            let people = cx.new(|cx| LinkPeople::new(id, frame, window, cx));
            window.focus(&people.focus_handle(cx), cx);
            self.people = Some(people);
        }
        let people = self.people.clone();
        let find = people.as_ref().map(|people| people.read(cx).find.clone());
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(42.0))
            .px(px(20.0))
            .pb(px(8.0))
            .children(find);
        let group = self.group.as_ref();
        let title = group.map_or(String::new(), |group| {
            format!("Send the link to {}", group.line.name)
        });
        let (frame, close) = (self.frame.clone(), self.frame.clone());
        Dialog::new(title, &self.focus, move |_, cx| frame.close_dialog(cx))
            .bar(bar)
            .child(div().flex().flex_1().min_h_0().children(people))
            .footer(div().flex_1())
            .footer(
                Button::new("link-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| close.close_dialog(cx)),
            )
    }
}
