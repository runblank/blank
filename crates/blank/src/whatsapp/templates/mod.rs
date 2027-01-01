//! The Templates tab: every template, with search and filters.

mod bar;
mod find_place;
mod list;
mod notices;
pub mod panel;
mod reading;
mod rows;

use blank_protocol::whatsapp::{Part, WhatsAppNews};
use blank_ui::icons;
use gpui::{AnyElement, App, Context, Entity, FocusHandle, Focusable, Render, Window, prelude::*};

use crate::whatsapp::{Frame, Place, PlaceView, TemplateKey, TemplateStart};

use list::TemplateList;

/// All templates.
pub struct TemplatesView {
    frame: Frame,
    /// The template whose panel stands beside the list.
    beside: Option<TemplateKey>,
    /// It needs a window, so it is made when it is first drawn.
    list: Option<Entity<TemplateList>>,
}

impl TemplatesView {
    pub fn new(frame: Frame, _cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            beside: None,
            list: None,
        }
    }

    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<TemplateList> {
        if let Some(list) = &self.list {
            return list.clone();
        }
        let (frame, beside) = (self.frame.clone(), self.beside.clone());
        let list = cx.new(|cx| TemplateList::new(frame, beside, window, cx));
        // The keys go through the rows from the start.
        window.focus(&list.focus_handle(cx), cx);
        self.list = Some(list.clone());
        list
    }
}

impl PlaceView for TemplatesView {
    fn buttons(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.frame
                .opens(
                    "create-template",
                    "Create template",
                    Place::TemplateForm {
                        start: TemplateStart::New,
                    },
                )
                .icon(icons::PLUS)
                .into_any_element(),
        ]
    }

    fn beside(&mut self, side: Option<&Place>, cx: &mut Context<Self>) {
        self.beside = match side {
            Some(Place::Template { template }) => Some(template.clone()),
            _ => None,
        };
        if let Some(list) = &self.list {
            let beside = self.beside.clone();
            list.update(cx, |list, cx| list.stand_beside(beside, cx));
        }
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Templates)
            && let Some(list) = &self.list
        {
            list.update(cx, |list, cx| list.read(false, cx));
        }
    }

    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        self.list.as_ref().map(|list| list.focus_handle(cx))
    }
}

impl Render for TemplatesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.list(window, cx)
    }
}
