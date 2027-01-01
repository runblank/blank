//! The button that copies the address of the catalog, with the numbers that show it.

use std::time::Duration;

use blank_protocol::{
    Nothing, call,
    whatsapp::{CatalogNumber, CatalogSetup, Part, WhatsAppNews},
};
use blank_ui::{Button, icons, sizes::CONTROL_HEIGHT};
use gpui::{
    App, ClickEvent, ClipboardItem, Context, Entity, IntoElement, MouseDownEvent, Pixels, Point,
    Render, Subscription, Task, Window, div, prelude::*, px,
};

use crate::whatsapp::{
    Frame,
    parts::{Menu, MenuChoice, MenuEvent, ask, popup_frame, popup_under, pressed_at},
};

/// How long the button says that the address was copied.
const COPIED: Duration = Duration::from_millis(1400);

/// The button and what opens under it.
pub(super) struct CopyLink {
    frame: Frame,
    numbers: Vec<CatalogNumber>,
    reading: Option<Task<()>>,
    menu: Entity<Menu>,
    /// It says instead of the menu that no number shows the catalog.
    none: bool,
    /// Where the press was that closed these words, so that it doesn't open them again.
    closed_by: Option<Point<Pixels>>,
    /// Runs while the button says "Copied".
    copied: Option<Task<()>>,
    _taken: Subscription,
}

impl CopyLink {
    pub(super) fn new(frame: Frame, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let menu = cx.new(|cx| Menu::new(CONTROL_HEIGHT, window, cx));
        let taken = cx.subscribe(&menu, |this, _, event, cx| {
            let MenuEvent::Taken(number) = event;
            this.copy(number, cx);
        });
        let mut this = Self {
            frame,
            numbers: Vec::new(),
            reading: None,
            menu,
            none: false,
            closed_by: None,
            copied: None,
            _taken: taken,
        };
        this.read(cx);
        this
    }

    pub(super) fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Catalog) {
            self.read(cx);
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let came = |this: &mut Self, setup: Option<CatalogSetup>, cx: &mut Context<Self>| {
            this.numbers = setup.map(|setup| setup.numbers).unwrap_or_default();
            cx.notify();
        };
        self.reading = ask::<call::WhatsAppCatalogSetup, _>(&self.frame, Nothing {}, cx, came);
    }

    /// The address that opens the catalog in a chat with a number.
    fn address(&self, number: &CatalogNumber, cx: &App) -> Option<String> {
        if let Some(address) = &number.address {
            return Some(address.clone());
        }
        let standing = self.frame.store()?.read(cx).whatsapp()?;
        let mut numbers = standing.numbers.iter();
        let phone = &numbers.find(|known| known.name == number.number)?.phone;
        let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
        Some(format!("https://wa.me/c/{digits}"))
    }

    fn open(&mut self, click: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let press = self.closed_by.take();
        let showing = self.numbers.iter().filter(|number| number.shows);
        let lines: Vec<_> = showing
            .filter_map(|number| {
                let address = self.address(number, cx)?;
                let address = address.trim_start_matches("https://").to_string();
                let choice = MenuChoice::new(number.number.clone(), number.number.clone());
                Some(choice.more(address).into())
            })
            .collect();
        if lines.is_empty() {
            let closed = press.is_some() && pressed_at(click) == press;
            self.none = !self.none && !closed;
            cx.notify();
            return;
        }
        let menu = &self.menu;
        menu.update(cx, |menu, cx| menu.toggle(lines, click, window, cx));
    }

    fn copy(&mut self, name: &str, cx: &mut Context<Self>) {
        let number = self.numbers.iter().find(|number| number.number == name);
        let Some(address) = number.and_then(|number| self.address(number, cx)) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(address));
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

    /// Closes what is open under the button. Returns whether there was something.
    pub(super) fn close(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menu.read(cx).is_open();
        if open {
            self.menu.update(cx, |menu, cx| menu.close(cx));
        }
        cx.notify();
        std::mem::take(&mut self.none) || open
    }

    fn pressed_outside(&mut self, press: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.none = false;
        self.closed_by = Some(press.position);
        cx.notify();
    }

    /// What opens under the button when no number shows the catalog.
    fn none(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let words = "None of your numbers shows the catalog. You can turn it on in Set up.";
        let words = popup_frame(cx)
            .id("no-catalog-link")
            .w(px(252.0))
            .pt(px(8.0))
            .px(px(10.0))
            .pb(px(10.0))
            .line_height(px(19.0))
            .on_mouse_down_out(cx.listener(Self::pressed_outside))
            .child(words);
        popup_under(CONTROL_HEIGHT, words)
    }
}

impl Render for CopyLink {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = match self.copied {
            Some(_) => Button::new("copy-catalog-link", "Copied").icon(icons::CHECK),
            None => Button::new("copy-catalog-link", "Copy link"),
        };
        let button = button
            .plain()
            .on_click(cx.listener(|this, click, window, cx| this.open(click, window, cx)));
        let none = self.none.then(|| self.none(cx));
        div()
            .relative()
            .flex_none()
            .child(button)
            .child(self.menu.clone())
            .children(none)
    }
}
