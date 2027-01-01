//! One campaign beside the list: how it went, whom it did not reach, and its message.

pub mod chosen;
mod chosen_actions;
mod figures;
mod reasons;
mod stands;

use std::rc::Rc;

use blank_protocol::{
    Nothing, call,
    whatsapp::{Account, ByName, Campaign, Part, TemplateFound, WhatsAppNews},
};
use gpui::{
    App, Context, Div, IntoElement, Render, SharedString, Subscription, Task, Window, div,
    prelude::*, px,
};

use self::chosen_actions::More;
use super::rows::state_mark;
use crate::whatsapp::{
    Frame, Place, PlaceView,
    chats::Files,
    parts::{Notice, Pictures, SidePanel, TemplateSource, ask, sent_phone, template_phone},
};

/// The side panel of one campaign.
pub struct CampaignPanel {
    frame: Frame,
    /// The campaign that is wanted. The one before it shows until this one was read.
    campaign: String,
    shown: Option<Shown>,
    /// The names customers see above a chat.
    account: Option<Account>,
    /// Offers go out only once somebody accepted Meta's terms for them.
    sends_offers: bool,
    /// The pictures in its message.
    pictures: Pictures,
    /// What was asked last was not done, and why.
    refused: Option<SharedString>,
    reading: Option<Task<()>>,
    /// Something changed while the campaign was being read, so it has to be read again.
    stale: bool,
    around: Vec<Task<()>>,
    /// The rest is being sent, or something else is done with it.
    sending: Option<Task<()>>,
    /// What is under the dots of a campaign where Meta chooses who gets it.
    more: Option<More>,
    _pictured: Subscription,
}

/// A campaign with its template, when that is still there.
struct Shown {
    campaign: Campaign,
    template: Option<TemplateFound>,
}

impl CampaignPanel {
    pub fn new(campaign: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let files = cx.new(|_| Files::new(frame.store().cloned()));
        let pictured = cx.observe(&files, |_, _, cx| cx.notify());
        let mut this = Self {
            frame,
            campaign,
            shown: None,
            account: None,
            sends_offers: false,
            pictures: Rc::new(move |file, cx| Files::picture(&files, file, cx)),
            refused: None,
            reading: None,
            stale: false,
            around: Vec::new(),
            sending: None,
            more: None,
            _pictured: pictured,
        };
        this.read(cx);
        this.read_around(cx);
        this
    }

    /// Reads the campaign and its template. It closes the panel when the campaign is gone.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.stale = false;
        let asked = ByName {
            name: self.campaign.clone(),
        };
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let asked = store
            .read(cx)
            .whatsapp_ask::<call::WhatsAppCampaign>(asked, cx);
        let Some(asked) = asked else {
            return;
        };
        self.reading = Some(cx.spawn(async move |this, cx| {
            let found = asked.await;
            let campaign = found.as_ref().ok().and_then(Option::as_ref);
            let of = campaign.and_then(|campaign| campaign.line.template.clone());
            let template = of.and_then(|of| cx.update(|cx| store.template(of, cx)));
            let template = match template {
                Some(template) => template.await.ok().flatten(),
                None => None,
            };
            this.update(cx, |this, cx| {
                this.reading = None;
                match found {
                    Ok(Some(campaign)) => this.shown = Some(Shown { campaign, template }),
                    Ok(None) => this.frame.close_side(cx),
                    Err(_) => tracing::warn!("a campaign could not be read"),
                }
                if this.stale {
                    this.read(cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads what the panel shows besides the campaign.
    fn read_around(&mut self, cx: &mut Context<Self>) {
        let frame = self.frame.clone();
        let account = ask::<call::WhatsAppAccount, _>(&frame, Nothing {}, cx, |this, found, cx| {
            this.account = found;
            cx.notify();
        });
        let offers = ask::<call::WhatsAppOffers, _>(&frame, Nothing {}, cx, |this, found, cx| {
            this.sends_offers = found.terms_accepted_at.is_some();
            cx.notify();
        });
        self.around = [account, offers].into_iter().flatten().collect();
    }

    /// The name customers see above the messages of a number.
    fn business(&self, number: &str) -> String {
        let Some(account) = &self.account else {
            return String::new();
        };
        let mut numbers = account.numbers.iter();
        let found = numbers.find(|found| found.number.name == number);
        let shown = found.and_then(|found| found.shown_name.as_ref());
        shown.unwrap_or(&account.business).clone()
    }

    /// The message on a phone: its template, or what the first person got when that is gone.
    fn phone(&self, shown: &Shown, cx: &App) -> Div {
        let business = self.business(&shown.campaign.line.number);
        let (id, pictures) = ("campaign-phone", Some(&self.pictures));
        let phone = match (&shown.template, &shown.campaign.message) {
            (Some(found), _) => Some(template_phone(id, business, &found.template, pictures, cx)),
            (None, Some(sent)) => Some(sent_phone(
                id,
                business,
                sent.as_ref().clone(),
                pictures,
                cx,
            )),
            (None, None) => None,
        };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .justify_center()
            .overflow_hidden()
            .py(px(12.0))
            .children(phone)
    }
}

impl PlaceView for CampaignPanel {
    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.close_more(cx)
    }

    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::Campaign { campaign } = place else {
            return false;
        };
        if self.campaign != *campaign {
            self.campaign = campaign.clone();
            (self.refused, self.sending) = (None, None);
            self.close_more(cx);
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        let told = |part| news.parts.contains(&part);
        if told(Part::Offers) || told(Part::Standing) {
            self.read_around(cx);
        }
        if !told(Part::Campaigns) && !told(Part::Templates) {
            return;
        }
        // While a campaign goes out this comes twice a second.
        if self.reading.is_some() {
            self.stale = true;
        } else {
            self.read(cx);
        }
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.sending.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }
}

impl Render for CampaignPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let actions = self.chosen_actions(window, cx);
        let Some(shown) = &self.shown else {
            return SidePanel::new(self.campaign.clone(), close);
        };
        let line = &shown.campaign.line;
        let mut panel = SidePanel::new(line.name.clone(), close).mark(state_mark(line));
        let figures = match &shown.campaign.meta_chooses {
            Some(chooses) => {
                panel = match self.chosen_notice(shown, chooses) {
                    Some(notice) => panel.notice(notice),
                    None => panel,
                };
                self.chosen_figures(shown, chooses, cx)
            }
            None => {
                panel = self.stands(shown, panel, cx);
                self.figures(shown, cx)
            }
        };
        if let Some(why) = &self.refused {
            panel = panel.notice(Notice::new(why.clone()));
        }
        actions
            .into_iter()
            .fold(panel, SidePanel::action)
            .children(figures)
            .children(self.reasons(&shown.campaign, cx))
            .child(self.phone(shown, cx))
    }
}
