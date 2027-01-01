//! One template beside the list: how it stands, what can be done, and how it looks on a phone.

mod actions;
mod figures;
mod groups;
mod stands;

use std::rc::Rc;

use blank_protocol::{
    Nothing, call,
    whatsapp::{
        ListOf, Part, PricesOf, TemplateFound, TemplateGroup, TemplateOf, TemplateState,
        WhatsAppNews,
    },
};
use blank_whatsapp::{Template, TemplateKind};
use gpui::{App, Context, Entity, SharedString, Subscription, Task, Window, div, prelude::*, px};

use super::rows::{quality_name, shown_name, state_mark};
use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateKey,
    chats::files::Files,
    flows::behind_button::FlowBehindButton,
    parts::{Menu, Notice, Pictures, SidePanel, TemplateSource, template_phone},
    template_form::beside::business_name,
};

/// Over how many days Meta's price is asked for.
const PRICE_DAYS: u32 = 28;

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
    /// The flow its button opens.
    flow: Entity<FlowBehindButton>,
    /// Offers go out only once somebody accepted Meta's terms for them.
    sends_offers: bool,
    /// What Meta takes for an offer, in the smallest unit of a currency.
    meta_price: Option<(i64, String)>,
    /// Meta takes no more templates.
    is_full: bool,
    /// The menu under the dots, which also offers the groups.
    menu: Option<Entity<Menu>>,
    /// The groups the menu offers.
    groups: Vec<TemplateGroup>,
    offering: Option<Task<()>>,
    /// What was asked last was not done, and why.
    refused: Option<SharedString>,
    reading: Option<Task<()>>,
    around: Vec<Task<()>>,
    doing: Option<Task<()>>,
    _heard: Option<Subscription>,
    _pictured: Subscription,
}

impl TemplatePanel {
    pub fn new(template: TemplateKey, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let pictured = cx.observe(&files, |_, _, cx| cx.notify());
        let flow = cx.new(|cx| FlowBehindButton::new(frame.clone(), cx));
        cx.observe(&flow, |_, _, cx| cx.notify()).detach();
        let mut this = Self {
            frame,
            flow,
            template,
            found: None,
            business: SharedString::default(),
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            sends_offers: false,
            meta_price: None,
            is_full: false,
            menu: None,
            groups: Vec::new(),
            offering: None,
            refused: None,
            reading: None,
            around: Vec::new(),
            doing: None,
            _heard: None,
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
                    Ok(Some(found)) => {
                        let template = &found.template;
                        this.flow.update(cx, |flow, cx| flow.follow(template, cx));
                        this.found = Some(found);
                    }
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
            let business = account.as_ref().map(business_name);
            this.business = business.unwrap_or_default().into();
        });
        let offers = self.ask::<call::WhatsAppOffers>(Nothing {}, cx, |this, offers| {
            this.sends_offers = offers.terms_accepted_at.is_some();
        });
        let price = PricesOf {
            template: None,
            days: PRICE_DAYS,
        };
        let price = self.ask::<call::WhatsAppPrices>(price, cx, |this, prices| {
            this.meta_price = prices.map(|prices| (prices.meta, prices.currency));
        });
        let counted = ListOf {
            count: 1,
            ..ListOf::default()
        };
        let counted = self.ask::<call::WhatsAppTemplates>(counted, cx, |this, page| {
            this.is_full = page.most > 0 && page.list.all >= page.most;
        });
        let asked = [account, offers, price, counted];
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

/// The name of a kind that is not the usual one of its category.
fn special_kind(template: &Template) -> Option<&'static str> {
    let usual = matches!(
        template.kind,
        TemplateKind::Default | TemplateKind::CopyCode
    );
    (!usual).then(|| template.kind.name())
}

impl PlaceView for TemplatePanel {
    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.menu.as_ref().filter(|menu| menu.read(cx).is_open());
        let Some(menu) = open.cloned() else {
            return false;
        };
        menu.update(cx, |menu, cx| menu.close(cx));
        true
    }

    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::Template { template } = place else {
            return false;
        };
        if self.template != *template {
            self.template = template.clone();
            self.refused = None;
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let told = |part| news.parts.contains(&part);
        if told(Part::Templates) {
            self.read(cx);
        }
        if told(Part::Templates) || told(Part::Offers) || told(Part::Standing) {
            self.read_around(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.doing.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }
}

impl Render for TemplatePanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let menu = self.menu(window, cx);
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some(found) = &self.found else {
            let name = shown_name(&self.template.name, TemplateState::Draft);
            return SidePanel::new(name, close);
        };
        let template = &found.template;
        let name = shown_name(&template.name, found.state);
        let mut panel = SidePanel::new(name, close).mark(state_mark(found.state));
        if let Some(quality) = quality_name(found.state, found.quality) {
            panel = panel.more(quality);
        }
        if let Some(kind) = special_kind(template) {
            panel = panel.more(kind);
        }
        panel = self.stands(found, panel, cx);
        if let Some(why) = &self.refused {
            panel = panel.notice(Notice::new(why.clone()));
        }
        panel = self.actions(found, panel, menu, cx);
        let figures = self.figures(found, cx);
        let over = if figures.is_some() { 10.0 } else { 12.0 };
        let (business, pictures) = (self.business.clone(), Some(&self.pictures));
        let phone = template_phone("template-phone", business, template, pictures, cx);
        panel.children(figures).child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .justify_center()
                .overflow_hidden()
                .pt(px(over))
                .pb(px(12.0))
                .child(self.flow.read(cx).play_on(phone, cx)),
        )
    }
}
