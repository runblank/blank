//! Sending the link of a group to people.

use blank_protocol::{
    call,
    whatsapp::{Group, GroupOf, Part, WhatsAppNews},
};
use blank_ui::Button;
use gpui::{App, Context, FocusHandle, IntoElement, Render, Task, Window, div, prelude::*};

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
    reading: Option<Task<()>>,
}

impl SendGroupLink {
    pub fn new(group: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            id: group,
            frame,
            focus: cx.focus_handle(),
            group: None,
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
    fn keyboard(&self, _cx: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Groups) {
            self.read(cx);
        }
    }
}

impl Render for SendGroupLink {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let group = self.group.as_ref();
        let title = group.map_or(String::new(), |group| {
            format!("Send the link to {}", group.line.name)
        });
        let (frame, close) = (self.frame.clone(), self.frame.clone());
        Dialog::new(title, &self.focus, move |_, cx| frame.close_dialog(cx))
            .footer(div().flex_1())
            .footer(
                Button::new("link-cancel", "Cancel")
                    .plain()
                    .on_click(move |_, _, cx| close.close_dialog(cx)),
            )
    }
}
