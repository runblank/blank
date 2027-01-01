//! One template beside the list: how it stands, what can be done, and how it looks on a phone.

mod actions;
mod stands;

use std::rc::Rc;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Account, ListOf, Part, TemplateFound, TemplateOf, WhatsAppNews},
};
use blank_whatsapp::{Template, TemplateKind};
use gpui::{App, Context, SharedString, Subscription, Task, Window, div, prelude::*, px};

use super::rows::{quality_name, state_mark};
use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateKey,
    chats::files::Files,
    parts::{Pictures, SidePanel, TemplateSource, template_phone},
};

/// The side panel of one template.
pub struct TemplatePanel {
    frame: Frame,
    /// The template that is wanted. The one before it shows until this one was read.
    template: TemplateKey,
    found: Option<TemplateFound>,
    /// The name customers see above a chat.
    business: SharedString,
    /// The pictures in the template.
    pictures: Pictures,
    /// Meta takes no more templates.
    is_full: bool,
    reading: Option<Task<()>>,
    around: Vec<Task<()>>,
    _pictured: Subscription,
}

impl TemplatePanel {
    pub fn new(template: TemplateKey, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let pictured = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            template,
            found: None,
            business: SharedString::default(),
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            is_full: false,
            reading: None,
            around: Vec::new(),
            _pictured: pictured,
        };
        this.read(cx);
        this.read_around(cx);
        this
    }

    /// Reads the template. It closes the panel when the template is gone.
    fn read(&mut self, cx: &mut Context<Self>) {
        let of = TemplateOf {
            name: self.template.name.clone(),
            language: self.template.language.clone(),
        };
        let store = self.frame.store();
        let Some(found) = store.and_then(|store| store.template(of, cx)) else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = found.await;
            this.update(cx, |this, cx| {
                this.reading = None;
                match found {
                    Ok(Some(found)) => this.found = Some(found),
                    Ok(None) => this.frame.close_side(cx),
                    Err(_) => tracing::warn!("a template could not be read"),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads what the panel shows besides the template.
    fn read_around(&mut self, cx: &mut Context<Self>) {
        let account = self.ask::<call::WhatsAppAccount>(Nothing {}, cx, |this, account| {
            this.business = account.as_ref().map(business_name).unwrap_or_default();
        });
        let counted = ListOf {
            count: 1,
            ..ListOf::default()
        };
        let counted = self.ask::<call::WhatsAppTemplates>(counted, cx, |this, page| {
            this.is_full = page.most > 0 && page.list.all >= page.most;
        });
        let asked = [account, counted];
        self.around = asked.into_iter().flatten().collect();
    }

    /// Asks the server for something and takes the answer.
    fn ask<M: blank_protocol::Method>(
        &self,
        with: M::Params,
        cx: &mut Context<Self>,
        take: impl FnOnce(&mut Self, M::Answer) + 'static,
    ) -> Option<Task<()>> {
        let answer = self.frame.store()?.read(cx).whatsapp_ask::<M>(with, cx)?;
        Some(cx.spawn(async move |this, cx| {
            let Ok(answer) = answer.await else {
                tracing::warn!("something beside a template could not be read");
                return;
            };
            this.update(cx, |this, cx| {
                take(this, answer);
                cx.notify();
            })
            .ok();
        }))
    }
}

/// The name customers see above a chat: that of the first number, or else the one at Meta.
fn business_name(account: &Account) -> SharedString {
    let numbers = account.numbers.iter();
    let mut shown = numbers.filter_map(|number| number.shown_name.as_ref());
    shown.next().unwrap_or(&account.business).clone().into()
}

/// The name of a kind that is not the usual one of its category.
fn special_kind(template: &Template) -> Option<&'static str> {
    let usual = matches!(
        template.kind,
        TemplateKind::Default | TemplateKind::CopyCode
    );
    (!usual).then(|| template.kind.name())
}

impl PlaceView for TemplatePanel {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::Template { template } = place else {
            return false;
        };
        if self.template != *template {
            self.template = template.clone();
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let told = |part| news.parts.contains(&part);
        if told(Part::Templates) {
            self.read(cx);
        }
        if told(Part::Templates) || told(Part::Standing) {
            self.read_around(cx);
        }
    }
}

impl Render for TemplatePanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some(found) = &self.found else {
            return SidePanel::new(self.template.name.clone(), close);
        };
        let template = &found.template;
        let mut panel = SidePanel::new(template.name.clone(), close).mark(state_mark(found.state));
        if let Some(quality) = quality_name(found.state, found.quality) {
            panel = panel.more(quality);
        }
        if let Some(kind) = special_kind(template) {
            panel = panel.more(kind);
        }
        panel = self.stands(found, panel, cx);
        panel = self.actions(found, panel, cx);
        panel.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .justify_center()
                .overflow_hidden()
                .py(px(12.0))
                .child(template_phone(
                    "template-phone",
                    self.business.clone(),
                    template,
                    Some(&self.pictures),
                    cx,
                )),
        )
    }
}
