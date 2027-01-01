//! The menu of the paper clip: everything that can be sent, in groups. What can't work with
//! this number or this person is not in it.

use blank_theme::ActiveTheme;
use blank_ui::{icons, sizes::CORNER_SMALL};
use gpui::{
    ClickEvent, Context, Div, EventEmitter, FocusHandle, KeyDownEvent, MouseDownEvent, Pixels,
    Point, Render, Stateful, Window, div, prelude::*, px, svg,
};

use crate::whatsapp::{
    Say, Show,
    parts::{MenuLine, popup_frame, popup_under, pressed_at},
};

/// What can be sent from the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Add {
    PhotoOrVideo,
    Document,
    Sticker,
    Template,
    Say(Say),
    Flow,
    Show(Show),
    Payment,
}

/// What the menu leaves out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    /// Only what WhatsApp takes in a group.
    pub group: bool,
    /// Only what a business may send without a template after 24 hours.
    pub few: bool,
    pub call_button: bool,
    /// They don't show their phone number.
    pub asks_number: bool,
    pub payment: bool,
}

type Row = (Add, &'static str, &'static [u8]);

/// The menu, with its button's height to open above or below it.
pub struct PlusMenu {
    offers: Offers,
    open: bool,
    focus: FocusHandle,
    closed_by: Option<Point<Pixels>>,
}

impl EventEmitter<Add> for PlusMenu {}

impl PlusMenu {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            offers: Offers::default(),
            open: false,
            focus: cx.focus_handle(),
            closed_by: None,
        }
    }

    /// Opens the menu with what can be sent now, or closes it when it is open.
    pub fn toggle(
        &mut self,
        offers: Offers,
        click: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let press = self.closed_by.take();
        let closed = press.is_some_and(|press| pressed_at(click) == Some(press));
        self.open = !self.open && !closed;
        self.offers = offers;
        if self.open {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        cx.notify();
    }

    fn groups(&self) -> Vec<(&'static str, Vec<Row>)> {
        let Offers {
            group,
            few,
            call_button,
            asks_number,
            payment,
        } = self.offers;
        let photo = (Add::PhotoOrVideo, "Photo or video", icons::IMAGE);
        let document = (Add::Document, "Document", icons::FILE_TEXT);
        let sticker = (Add::Sticker, "Sticker", icons::STICKER);
        if group {
            let template = (Add::Template, "Template", icons::COPY);
            return vec![("Send", vec![photo, document, sticker, template])];
        }
        let reply = (
            Add::Say(Say::Buttons),
            "Reply buttons",
            icons::MOUSE_POINTER_CLICK,
        );
        let link = (Add::Say(Say::Link), "Link button", icons::EXTERNAL_LINK);
        let call = (Add::Say(Say::CallButton), "Call button", icons::PHONE);
        let call = call_button.then_some(call);
        if few {
            let buttons = [reply, link].into_iter().chain(call).collect();
            return vec![("Send", vec![photo, document]), ("With buttons", buttons)];
        }
        let send = vec![
            photo,
            document,
            sticker,
            (Add::Say(Say::Location), "Location", icons::MAP_PIN),
            (Add::Say(Say::Contact), "Contact", icons::CONTACT_ROUND),
        ];
        let list = (Add::Say(Say::List), "List", icons::LIST);
        let cards = (Add::Say(Say::Cards), "Carousel", icons::GALLERY_HORIZONTAL);
        let buttons = [reply, list, link].into_iter().chain(call).chain([cards]);
        let who = match asks_number {
            true => (Add::Say(Say::AskNumber), "Phone number", icons::HASH),
            false => (Add::Say(Say::AskAddress), "Address", icons::HOUSE),
        };
        let ask = vec![
            (Add::Flow, "Flow", icons::LIST_CHECKS),
            (Add::Say(Say::AskLocation), "Location", icons::NAVIGATION),
            who,
        ];
        let mut sell = vec![
            (Add::Show(Show::Catalog), "Catalog", icons::STORE),
            (Add::Show(Show::OneProduct), "One product", icons::PACKAGE),
            (
                Add::Show(Show::SeveralProducts),
                "Several products",
                icons::LAYOUT_LIST,
            ),
            (
                Add::Show(Show::ProductCards),
                "Product cards",
                icons::GALLERY_HORIZONTAL,
            ),
        ];
        if payment {
            sell.push((Add::Payment, "Payment", icons::INDIAN_RUPEE));
        }
        vec![
            ("Send", send),
            ("With buttons", buttons.collect()),
            ("Ask for", ask),
            ("Sell", sell),
        ]
    }

    fn row(&self, row: Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let (add, words, icon) = row;
        let colors = cx.theme().colors;
        div()
            .id(format!("{add:?}"))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(9.0))
            .h(px(30.0))
            .px(px(9.0))
            .rounded(px(CORNER_SMALL))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |style| style.bg(colors.hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.close(cx);
                cx.emit(add);
            }))
            .child(
                svg()
                    .data(icon)
                    .flex_none()
                    .size(px(16.0))
                    .text_color(colors.soft),
            )
            .child(words)
    }
}

impl Render for PlusMenu {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.open {
            return div().into_any_element();
        }
        let groups = self.groups().into_iter().map(|(heading, rows)| {
            let rows = rows.into_iter().map(|row| self.row(row, cx));
            let rows: Vec<_> = rows.collect();
            div()
                .flex()
                .flex_col()
                .min_w(px(142.0))
                .child(MenuLine::Heading(heading.into()).draw(false, cx))
                .children(rows)
        });
        let groups: Vec<Div> = groups.collect();
        let frame = popup_frame(cx)
            .id("plus-menu")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.close(cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.closed_by = Some(event.position);
                this.close(cx);
            }))
            .flex()
            .gap(px(4.0))
            .pt(px(6.0))
            .px(px(6.0))
            .pb(px(8.0))
            .children(groups);
        popup_under(28.0, frame).into_any_element()
    }
}
