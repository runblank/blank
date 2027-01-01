//! Who is in a group and who wants to join, beside its chat.

use std::time::Duration;

use blank_protocol::{
    call,
    whatsapp::{Group, GroupOf, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_ui::TextStyles;
use gpui::{
    ClipboardItem, Context, Entity, IntoElement, Render, Subscription, Task, Window, div,
    prelude::*, px,
};

use super::over_since;
use crate::whatsapp::{Frame, Place, PlaceView, chats::Files, parts::ask};

/// How wide the panel is.
const WIDTH: f32 = 286.0;
/// How wide the picture of the group is.
pub(super) const PICTURE: f32 = 60.0;
/// How long the button says that the link was copied.
const COPIED: Duration = Duration::from_millis(1400);

/// The side panel of one group.
pub struct GroupInfo {
    /// The group's id.
    pub(super) id: String,
    pub(super) frame: Frame,
    pub(super) group: Option<Group>,
    reading: Option<Task<()>>,
    /// Runs while the button says that the link was copied.
    pub(super) copied: Option<Task<()>>,
    /// Where the photo comes from.
    pub(super) files: Entity<Files>,
    _heard: Subscription,
}

impl GroupInfo {
    pub fn new(group: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()).filling(PICTURE, PICTURE));
        let heard = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            id: group,
            frame,
            group: None,
            reading: None,
            copied: None,
            files,
            _heard: heard,
        };
        this.read(cx);
        this
    }

    /// Reads the group. One that is gone closes the panel.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, id) = (self.frame.clone(), self.id.clone());
        self.reading =
            ask::<call::WhatsAppGroup, _>(&frame, GroupOf { id }, cx, |this, group, cx| {
                if group.is_none() {
                    this.frame.close_side(cx);
                }
                this.group = group;
                cx.notify();
            });
    }

    /// Puts the link on the clipboard.
    pub(super) fn copy(&mut self, link: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(link.to_string()));
        self.copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(COPIED).await;
            this.update(cx, |this, cx| {
                this.copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
}

impl PlaceView for GroupInfo {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::GroupInfo { group } = place else {
            return false;
        };
        if self.id != *group {
            self.id = group.clone();
            self.copied = None;
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Groups) {
            self.read(cx);
        }
    }
}

impl Render for GroupInfo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let panel = div()
            .id("group-info")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(WIDTH))
            .h_full()
            .min_h_0()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(colors.line)
            .text_body()
            .text_color(colors.ink);
        let Some(group) = self.group.clone() else {
            return panel;
        };
        let open = over_since(&group).is_none();
        panel
            .child(self.top(&group, open, cx))
            .children(open.then(|| self.link(&group, cx)))
            .child(self.people(&group, cx))
    }
}
