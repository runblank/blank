//! A template that a phone shows beside something else, read by its name.

use std::rc::Rc;

use blank_protocol::{call, whatsapp::TemplateOf};
use blank_ui::whatsapp::Phone;
use blank_whatsapp::Template;
use gpui::{App, Context, ElementId, SharedString, Subscription, Task, prelude::*};

use crate::whatsapp::{
    Frame, TemplateKey,
    chats::files::Files,
    parts::{Pictures, ask, phone, template_phone},
};

/// The template on a phone.
pub struct ShownTemplate {
    key: Option<TemplateKey>,
    /// The template of this name. The one before it shows until this one was read.
    template: Option<Template>,
    pub pictures: Pictures,
    reading: Option<Task<()>>,
    _pictured: Subscription,
}

impl ShownTemplate {
    /// A phone without a template.
    pub fn new<V: 'static>(frame: &Frame, cx: &mut Context<V>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let pictured = cx.observe(&files, |_, _, cx| cx.notify());
        Self {
            key: None,
            template: None,
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            reading: None,
            _pictured: pictured,
        }
    }

    /// Whether this is the template that is shown.
    pub fn is(&self, template: &TemplateKey) -> bool {
        self.key.as_ref() == Some(template)
    }

    /// Shows another template once it was read, or none. `mine` finds this in the view that
    /// holds it.
    pub fn show<V: 'static>(
        &mut self,
        frame: &Frame,
        template: Option<TemplateKey>,
        mine: fn(&mut V) -> &mut Self,
        cx: &mut Context<V>,
    ) {
        cx.notify();
        self.key = template;
        let Some(key) = &self.key else {
            self.template = None;
            self.reading = None;
            return;
        };
        let of = TemplateOf {
            name: key.name.clone(),
            language: key.language.clone(),
        };
        self.reading = ask::<call::WhatsAppTemplate, _>(frame, of, cx, move |this, found, cx| {
            mine(this).template = found.map(|found| found.template);
            cx.notify();
        });
    }

    /// The phone that shows it, with the name of the business above it.
    pub fn phone(&self, id: impl Into<ElementId>, business: SharedString, cx: &App) -> Phone {
        match &self.template {
            Some(template) => template_phone(id, business, template, Some(&self.pictures), cx),
            None => phone(id, business),
        }
    }
}
