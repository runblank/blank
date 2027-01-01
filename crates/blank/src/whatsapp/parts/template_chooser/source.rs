//! Where a chooser reads the templates from.

use anyhow::Result;
use blank_protocol::{
    Values,
    call::{WhatsAppTemplate, WhatsAppTemplates, WhatsAppValues},
    whatsapp::{ListOf, Part, TemplateFound, TemplateOf, TemplatePage, ValuesOf},
};
use gpui::{App, Context, Entity, Task, Window};

use super::{ChooseFor, TemplateChooser};
use crate::store::{Store, StoreEvent};

/// What is being read. `None` while nothing can be read, such as without a workspace.
pub type Reading<T> = Option<Task<Result<T>>>;

/// A place to read templates from.
pub trait TemplateSource {
    /// A part of the list.
    fn templates(&self, asked: ListOf, cx: &App) -> Reading<TemplatePage>;
    /// One template as a whole.
    fn template(&self, asked: TemplateOf, cx: &App) -> Reading<Option<TemplateFound>>;
    /// The values one column of the list holds, for its filter.
    fn values(&self, asked: ValuesOf, cx: &App) -> Reading<Values>;
}

impl TemplateSource for Entity<Store> {
    fn templates(&self, asked: ListOf, cx: &App) -> Reading<TemplatePage> {
        self.read(cx).whatsapp_ask::<WhatsAppTemplates>(asked, cx)
    }

    fn template(&self, asked: TemplateOf, cx: &App) -> Reading<Option<TemplateFound>> {
        self.read(cx).whatsapp_ask::<WhatsAppTemplate>(asked, cx)
    }

    fn values(&self, asked: ValuesOf, cx: &App) -> Reading<Values> {
        self.read(cx).whatsapp_ask::<WhatsAppValues>(asked, cx)
    }
}

impl TemplateChooser {
    /// A chooser over the templates of the open workspace. It reads them again when they
    /// change.
    pub fn of_store(
        why: ChooseFor,
        store: &Entity<Store>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self::new(why, store.clone(), window, cx);
        let news = cx.subscribe_in(store, window, |this, _, event, window, cx| {
            if let StoreEvent::WhatsApp(news) = event
                && news.parts.contains(&Part::Templates)
            {
                this.read_again(window, cx);
            }
        });
        this._heard.push(news);
        this
    }
}
