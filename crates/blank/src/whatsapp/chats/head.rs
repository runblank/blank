//! The top of a chat: who it is with, and what can be done with the chat itself.

use blank_theme::ActiveTheme;
use blank_ui::{Button, icons};
use blank_whatsapp::FileRef;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, EventEmitter, FontWeight, HighlightStyle, IntoElement,
    MouseDownEvent, Pixels, Point, Render, SharedString, StyledText, Subscription, Window, div,
    prelude::*, px,
};

use crate::whatsapp::{
    call::button::CallButton,
    groups::group_picture,
    parts::{
        Menu, MenuChoice, MenuEvent, MenuLine, Pictures, popup_under, popup_words, pressed_at,
    },
};

/// Where the name has less room than this beside the buttons, the buttons stand under it.
const NAME_LEAST: f32 = 130.0;
/// How much the picture of a group and the gap after it take.
const PICTURE_ROOM: f32 = 42.0;
const BLOCK: &str = "block";
const UNBLOCK: &str = "unblock";

/// Who a chat is with and what can be done with it now.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Head {
    pub name: SharedString,
    /// The phone number, or the username when they don't show it. For a group its people.
    pub phone: SharedString,
    /// The number of the business the chat is on.
    pub number: SharedString,
    /// The number is only in Blank, so Blank can call.
    pub can_call: bool,
    /// Whether the chat itself has a menu.
    pub has_menu: bool,
    pub blocked: bool,
    /// They wrote in the last 24 hours. Meta only then lets a business block somebody.
    pub wrote_lately: bool,
    /// They have written at some time.
    pub wrote_ever: bool,
    pub group: Option<GroupHead>,
}

/// What stands at the top of a group's chat and of no other.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupHead {
    pub photo: Option<FileRef>,
    /// How many want to join and can be let in.
    pub asked: u32,
}

/// What somebody asked for at the top of a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadEvent {
    Block,
    Unblock,
    /// Show who is in the group, or hide it again.
    Info,
    /// Show who wants to join the group.
    Asked,
}

/// The top of a chat.
pub struct ChatHead {
    head: Head,
    call: Entity<CallButton>,
    pictures: Pictures,
    menu: Entity<Menu>,
    /// The question before a block is open.
    asks: bool,
    /// Where the press was that closed the question.
    closed_by: Option<Point<Pixels>>,
    _taken: Subscription,
}

impl EventEmitter<HeadEvent> for ChatHead {}

impl ChatHead {
    pub fn new(
        pictures: Pictures,
        call: Entity<CallButton>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let menu = cx.new(|cx| Menu::new(28.0, window, cx));
        let taken = cx.subscribe(&menu, |this, _, event, cx| {
            let MenuEvent::Taken(key) = event;
            if key == UNBLOCK {
                cx.emit(HeadEvent::Unblock);
            } else {
                this.asks = true;
            }
            cx.notify();
        });
        Self {
            head: Head::default(),
            call,
            pictures,
            menu,
            asks: false,
            closed_by: None,
            _taken: taken,
        }
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    pub fn set_head(&mut self, head: Head, cx: &mut Context<Self>) {
        if self.head != head {
            self.head = head;
            cx.notify();
        }
    }

    /// Closes what is open here. Returns whether there was anything.
    pub fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let menu = self.menu.read(cx).is_open();
        if menu {
            self.menu.update(cx, |menu, cx| menu.close(cx));
        }
        let call = self.call.update(cx, |call, cx| call.dismiss(cx));
        let open = menu || call || self.asks;
        self.asks = false;
        cx.notify();
        open
    }

    fn press_more(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let closed = self.closed_by.take();
        if closed.is_some_and(|place| pressed_at(click) == Some(place)) {
            return;
        }
        let choice = if self.head.blocked {
            MenuChoice::new(UNBLOCK, "Unblock").icon(icons::BAN)
        } else {
            let block = MenuChoice::new(BLOCK, "Block").icon(icons::BAN).dangerous();
            if self.head.wrote_lately {
                block
            } else if self.head.wrote_ever {
                block
                    .disabled(true)
                    .more("Only within 24 hours of their last message")
            } else {
                block.disabled(true)
            }
        };
        let lines = vec![MenuLine::Choice(choice)];
        self.menu
            .update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
    }

    /// The question before somebody is blocked.
    fn question(&self, cx: &mut Context<Self>) -> AnyElement {
        let number = self.head.number.clone();
        let words = format!("They can't message or call {number}, and you can't message them.");
        let at = words.find(number.as_ref()).unwrap_or_default();
        let strong = HighlightStyle {
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let words = StyledText::new(words).with_highlights([(at..at + number.len(), strong)]);
        popup_words(cx)
            .child(div().mb(px(9.0)).child(words))
            .child(
                Button::new("block", "Block")
                    .plain()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.asks = false;
                        cx.emit(HeadEvent::Block);
                        cx.notify();
                    })),
            )
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.asks = false;
                this.closed_by = Some(event.position);
                cx.notify();
            }))
            .into_any_element()
    }
}

impl Render for ChatHead {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let question = self.asks.then(|| popup_under(28.0, self.question(cx)));
        let group = self.head.group.clone();
        let asked = group.as_ref().map_or(0, |group| group.asked);
        let photo = group.as_ref().map(|group| {
            let photo = group.photo.as_ref();
            group_picture(
                photo.and_then(|photo| (self.pictures)(photo, cx)),
                32.0,
                16.0,
                cx,
            )
        });
        let least = match photo.is_some() {
            true => NAME_LEAST + PICTURE_ROOM,
            false => NAME_LEAST,
        };
        let who = div()
            .flex()
            .flex_grow(1.0)
            .flex_basis(px(least))
            .min_w_0()
            .items_center()
            .gap(px(10.0))
            .children(photo)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(17.0))
                            .line_height(px(21.0))
                            .font_weight(FontWeight(650.0))
                            .child(self.head.name.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.0))
                            .line_height(px(16.0))
                            .text_color(colors.soft)
                            .child(self.head.phone.clone()),
                    ),
            );
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .when(self.head.can_call && !self.head.blocked, |this| {
                this.child(self.call.clone())
            })
            .when(self.head.has_menu, |this| {
                this.child(
                    div()
                        .relative()
                        .child(
                            Button::new("more", "More")
                                .quiet()
                                .icon_only(icons::ELLIPSIS)
                                .on_click(cx.listener(Self::press_more)),
                        )
                        .child(self.menu.clone())
                        .children(question),
                )
            })
            .when(asked > 0, |this| {
                let words = match asked {
                    1 => "1 wants to join".to_string(),
                    asked => format!("{asked} want to join"),
                };
                this.child(
                    Button::new("asked", words)
                        .plain()
                        .waiting()
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(HeadEvent::Asked))),
                )
            })
            .when(group.is_some(), |this| {
                this.child(
                    Button::new("group-info", "Group info")
                        .plain()
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(HeadEvent::Info))),
                )
            });
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap_x(px(10.0))
            .gap_y(px(6.0))
            .min_h(px(56.0))
            .py(px(9.0))
            .pl(px(22.0))
            .pr(px(14.0))
            .border_b_1()
            .border_color(colors.line)
            .child(who)
            .child(buttons)
    }
}
