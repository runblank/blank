//! The Links tab: links with their codes, ad greetings and sign-up links.

pub mod finder;
pub mod greeting;
pub mod greeting_form;
pub mod link;
pub mod link_form;
pub mod list;
pub mod new_chats;
pub mod rows;

use blank_ui::icons;
use gpui::{AnyElement, Context, Empty, IntoElement, Render, Window};

use crate::whatsapp::{Frame, LinksPart, Place, PlaceView};

/// All links, ad greetings or sign-up links.
pub struct LinksView {
    part: LinksPart,
    frame: Frame,
}

impl LinksView {
    pub fn new(part: LinksPart, frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self { part, frame }
    }
}

impl PlaceView for LinksView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        let button = match self.part {
            LinksPart::Links => {
                let form = Place::LinkForm { link: None };
                self.frame.opens("create-link", "Create link", form)
            }
            LinksPart::Greetings => {
                let form = Place::GreetingForm { greeting: None };
                self.frame.opens("create-greeting", "Create greeting", form)
            }
            LinksPart::SignUps => {
                let form = Place::SignUpForm { link: None };
                self.frame
                    .opens("create-sign-up", "Create sign-up link", form)
            }
        };
        vec![button.icon(icons::PLUS).into_any_element()]
    }

    fn go(&mut self, place: &Place, cx: &mut Context<Self>) {
        if let Place::Links { part } = place {
            self.part = *part;
            cx.notify();
        }
    }
}

impl Render for LinksView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}
