//! One connected number in Settings: where it is used, and what can be done with it.

use blank_protocol::{
    call,
    whatsapp::{ByName, Number, NumberState},
};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, icons, sizes::CORNER_CONTROL, whatsapp::blue_tick};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, Focusable, FontWeight, Render, SharedString,
    Subscription, Window, div, prelude::*, px, svg,
};

use super::attempt::DID_NOT_WORK;
use super::number_name::{Named, NumberName};
use super::setting_row;
use crate::whatsapp::{
    Frame, Place,
    parts::{Menu, MenuChoice, MenuEvent, MenuLine, written_phone},
};

/// The height of the button that opens the menu, and of a field in a row.
const BUTTON: f32 = 28.0;

/// What a person is doing with the number in its row.
enum Doing {
    Nothing,
    /// Giving it another name.
    Renaming {
        name: Entity<NumberName>,
        _named: Subscription,
    },
    /// Disconnecting it, which Blank asks about once.
    Disconnecting,
}

/// The row of one number.
pub(super) struct NumberRow {
    frame: Frame,
    pub(super) number: Number,
    /// The menu behind the three dots, made when it is opened for the first time.
    menu: Option<(Entity<Menu>, Subscription)>,
    doing: Doing,
    /// Why the last change did not work.
    failure: Option<SharedString>,
}

impl NumberRow {
    pub(super) fn new(number: Number, frame: Frame) -> Self {
        Self {
            frame,
            number,
            menu: None,
            doing: Doing::Nothing,
            failure: None,
        }
    }

    /// Closes what is open in the row. Returns whether anything was.
    pub(super) fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        if let Some((menu, _)) = &self.menu
            && menu.read(cx).is_open()
        {
            menu.update(cx, |menu, cx| menu.close(cx));
            return true;
        }
        let was_open = !matches!(self.doing, Doing::Nothing);
        self.doing = Doing::Nothing;
        cx.notify();
        was_open
    }

    /// What the menu offers. A number on the phone can be moved, and one that is only in
    /// Blank has settings of its own.
    fn choices(&self) -> Vec<MenuLine> {
        let mut lines = vec![MenuChoice::new("rename", "Rename")];
        if self.number.on_phone {
            lines.push(MenuChoice::new("move", "Use only in Blank"));
        } else {
            lines.push(MenuChoice::new("tick", "Blue tick"));
            lines.push(MenuChoice::new("username", "Username"));
            lines.push(MenuChoice::new("pin", "PIN and storage"));
        }
        lines.push(MenuChoice::new("disconnect", "Disconnect").dangerous());
        lines.into_iter().map(MenuLine::from).collect()
    }

    fn open_menu(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (menu, _) = self.menu.get_or_insert_with(|| {
            let menu = cx.new(|cx| Menu::new(BUTTON, window, cx).ends_with(BUTTON));
            let taken = cx.subscribe_in(&menu, window, |this, _, event, window, cx| {
                let MenuEvent::Taken(key) = event;
                this.take(key, window, cx);
            });
            (menu, taken)
        });
        let menu = menu.clone();
        let lines = self.choices();
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
        cx.notify();
    }

    fn take(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.number.name.clone();
        self.failure = None;
        match key {
            "rename" => self.rename(window, cx),
            "move" => self.frame.open(Place::MoveNumber { number }, cx),
            "tick" => self.frame.open(Place::BlueTick { number }, cx),
            "username" => self.frame.open(Place::Username { number }, cx),
            "pin" => self.frame.open(Place::PinAndStorage { number }, cx),
            "disconnect" => self.doing = Doing::Disconnecting,
            _ => {}
        }
        cx.notify();
    }

    fn rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (number, frame) = (self.number.name.clone(), self.frame.clone());
        let name = cx.new(|cx| NumberName::new(number, frame, window, cx));
        window.focus(&name.focus_handle(cx), cx);
        let named = cx.subscribe(&name, |this, _, Named(name), cx| {
            this.number.name = name.clone();
            this.doing = Doing::Nothing;
            cx.notify();
        });
        self.doing = Doing::Renaming {
            name,
            _named: named,
        };
    }

    fn disconnect(&mut self, cx: &mut Context<Self>) {
        self.doing = Doing::Nothing;
        cx.notify();
        let asked = ByName {
            name: self.number.name.clone(),
        };
        let store = self.frame.store().map(|store| store.read(cx));
        let told =
            store.and_then(|store| store.whatsapp_ask::<call::WhatsAppDisconnect>(asked, cx));
        cx.spawn(async move |this, cx| {
            let told = match told {
                Some(told) => told.await.is_ok(),
                None => false,
            };
            this.update(cx, |this, cx| {
                this.failure = (!told).then(|| DID_NOT_WORK.into());
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl NumberRow {
    /// What disconnecting the number does, while Blank asks about it.
    fn what_ends(&self) -> Option<String> {
        if !matches!(self.doing, Doing::Disconnecting) {
            return None;
        }
        let name = &self.number.name;
        let chats = match self.number.on_phone {
            true => "WhatsApp keeps working on its phone, and the chats so far stay in Blank.",
            false => "The chats so far stay in Blank.",
        };
        Some(format!(
            "Blank will stop sending and receiving for {name}. {chats}"
        ))
    }

    /// The buttons at the right of the row.
    fn buttons(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let cancel = |cx: &mut Context<Self>| {
            Button::new("number-cancel", "Cancel")
                .plain()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.dismiss(cx);
                }))
                .into_any_element()
        };
        match &self.doing {
            Doing::Nothing => {}
            Doing::Renaming { name, .. } => {
                let saving = name.read(cx).is_saving();
                let name = name.clone();
                let done = Button::new("number-done", "Done")
                    .working(saving)
                    .on_click(move |_, _, cx| name.update(cx, |name, cx| name.save(cx)));
                return vec![cancel(cx), done.into_any_element()];
            }
            Doing::Disconnecting => {
                let yes = Button::new("number-disconnect", "Disconnect")
                    .danger()
                    .on_click(cx.listener(|this, _, _, cx| this.disconnect(cx)));
                return vec![cancel(cx), yes.into_any_element()];
            }
        }
        let number = || self.number.name.clone();
        let opens = |id, label, place| {
            let button = self.frame.opens(id, label, place).plain();
            button.into_any_element()
        };
        let mut buttons = Vec::new();
        if self.number.state == NumberState::Disconnected {
            let again = Some(number());
            buttons.push(opens(
                "number-again",
                "Connect again",
                Place::Connect { again },
            ));
        } else if !self.number.on_phone {
            let (profile, chats, calls) = (number(), number(), number());
            buttons.extend([
                opens(
                    "number-profile",
                    "Profile",
                    Place::Profile { number: profile },
                ),
                opens("number-chats", "Chats", Place::NewChats { number: chats }),
                opens(
                    "number-calls",
                    "Calls",
                    Place::CallSettings { number: calls },
                ),
            ]);
        }
        buttons.push(self.dots(cx).into_any_element());
        buttons
    }

    /// The three dots, with the menu that opens under them.
    fn dots(&self, cx: &mut Context<Self>) -> Div {
        let colors = cx.theme().colors;
        let menu = self.menu.as_ref().map(|(menu, _)| menu.clone());
        let open = menu.as_ref().is_some_and(|menu| menu.read(cx).is_open());
        let button = div()
            .id("number-more")
            .flex()
            .items_center()
            .justify_center()
            .size(px(BUTTON))
            .rounded(px(CORNER_CONTROL))
            .cursor_pointer()
            .hover(move |style| style.bg(colors.pick))
            .when(open, |this| this.bg(colors.pick))
            .on_click(cx.listener(Self::open_menu))
            .child(
                svg()
                    .data(icons::ELLIPSIS)
                    .size(px(16.0))
                    .text_color(colors.soft),
            );
        div().relative().flex_none().child(button).children(menu)
    }
}

impl Render for NumberRow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors;
        let number = &self.number;
        let name = match &self.doing {
            Doing::Renaming { name, .. } => div().mb(px(4.0)).child(name.clone()),
            _ => div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(div().truncate().child(number.name.clone()))
                .children(number.blue_tick.then(|| blue_tick(px(15.0)))),
        };
        let place = if number.on_phone {
            "also on your phone"
        } else {
            "only in Blank"
        };
        let username = number.username.as_ref().map(|name| format!("@{name}"));
        let phone = div()
            .flex()
            .gap(px(10.0))
            .child(
                div()
                    .truncate()
                    .child(format!("{}, {place}", written_phone(&number.phone))),
            )
            .when(number.state == NumberState::Disconnected, |this| {
                let off = div().flex_none().text_color(colors.bad);
                this.child(off.child("Disconnected"))
            });
        let failure = self.failure.clone().map(|why| {
            div()
                .mt(px(4.0))
                .text_meta()
                .text_color(colors.bad)
                .child(why)
        });
        let words = div().flex_1().min_w_0().text_color(colors.soft).child(name);
        let words = match self.what_ends() {
            Some(what) => words.child(what),
            None => words.children(username).child(phone),
        };
        let words = words.children(failure);
        setting_row(14.0, cx)
            .child(words)
            .children(self.buttons(cx))
    }
}
