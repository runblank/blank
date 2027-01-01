//! Offers: what Meta may change in them, their price and who gets them.

pub mod agreement;
pub mod changed;
mod compared;
pub mod estimates;
pub mod example;
pub mod highest_price;
pub mod price_fields;
pub mod results;
pub mod sign_up;
pub mod sign_up_fields;
pub mod sign_up_form;
pub mod sign_ups;
mod terms;
mod website;

use blank_protocol::{
    Nothing,
    call::{self, Method},
    whatsapp::{Agreement, Offers, Part, WhatsAppNews},
};
use blank_theme::ActiveTheme;
use blank_whatsapp::{MetaMay, OfferChanges, Refusal, SetOffers};
use gpui::{
    AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, IntoElement, Render,
    SharedString, Subscription, Task, Window, div, prelude::*, px,
};

use self::example::Example;
use crate::whatsapp::{
    Frame, Place, PlaceView,
    links::form::{Form, Progress},
    parts::{FormCell, Switch, Switched, When, ask, form_page, form_section},
    template_form::by_meta::CHANGES,
};

/// The settings of all offers.
pub struct OffersView {
    frame: Frame,
    /// How the business stands with Meta's service for offers, once it was read.
    offers: Option<Offers>,
    /// A switch for each change Meta can make, and the one for what Meta is told.
    switches: Option<([Entity<Switch>; 6], Entity<Switch>)>,
    progress: Progress,
    example: Entity<Example>,
    /// What to do before the results of the website can be counted is open.
    connects: bool,
    reading: Option<Task<()>>,
    /// Meta is asked how things stand, or told something.
    asking: Option<Task<()>>,
    _switched: Vec<Subscription>,
}

impl OffersView {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let example = cx.new(|cx| Example::new(&frame, cx));
        let mut this = Self {
            frame,
            offers: None,
            switches: None,
            progress: Progress::default(),
            example,
            connects: false,
            reading: None,
            asking: None,
            _switched: Vec::new(),
        };
        this.read(cx);
        this
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        let asked = ask::<call::WhatsAppOffers, _>(&self.frame, Nothing {}, cx, Self::take);
        self.reading = asked;
    }

    /// Asks Meta for something that changes how things stand, and takes that.
    fn ask_meta<M: Method<Answer = Offers>>(&mut self, with: M::Params, cx: &mut Context<Self>) {
        let store = self.frame.store().map(|store| store.read(cx));
        let Some(asked) = store.and_then(|store| store.whatsapp_ask::<M>(with, cx)) else {
            return;
        };
        self.asking = Some(cx.spawn(async move |this, cx| {
            let offers = asked.await;
            this.update(cx, |this, cx| {
                this.asking = None;
                match offers {
                    Ok(offers) => this.take(offers, cx),
                    Err(_) => tracing::warn!("{} did not work", M::NAME),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Takes how things stand now. A switch that a person has turned stays as it is.
    fn take(&mut self, offers: Offers, cx: &mut Context<Self>) {
        if self.changes(cx).is_none() {
            let mut changes = offers.changes;
            let changes = CHANGES.map(|(_, find)| *find(&mut changes));
            let changes = changes.map(|on| cx.new(|cx| Switch::new(on, cx)));
            let shares = cx.new(|cx| Switch::new(offers.shares_taps, cx));
            let all = changes.iter().chain([&shares]);
            let turned = |this: &mut Self, _, _: &Switched, cx: &mut Context<Self>| {
                this.check(cx);
                this.show(cx);
            };
            self._switched = all.map(|switch| cx.subscribe(switch, turned)).collect();
            self.switches = Some((changes, shares));
        }
        self.offers = Some(offers);
        self.show(cx);
        cx.notify();
    }

    /// What Meta may change, as the switches stand.
    fn allowed(&self, cx: &App) -> OfferChanges {
        let mut allowed = OfferChanges::default();
        if let Some((switches, _)) = &self.switches {
            for (switch, (_, find)) in switches.iter().zip(CHANGES) {
                *find(&mut allowed) = switch.read(cx).is_on();
            }
        }
        allowed
    }

    /// Shows on the phone what Meta may do.
    fn show(&self, cx: &mut Context<Self>) {
        let offers = self.offers.as_ref();
        let accepted = offers.is_some_and(|offers| offers.terms_accepted_at.is_some());
        let changes = match accepted {
            true => self.allowed(cx),
            false => OfferChanges::default(),
        };
        let website = offers.and_then(|offers| offers.website.clone());
        let example = &self.example;
        example.update(cx, |example, cx| example.show(changes, website, cx));
    }
}

impl Form for OffersView {
    type Saves = SetOffers;

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn progress(&mut self) -> &mut Progress {
        &mut self.progress
    }

    fn made(&self) -> &Progress {
        &self.progress
    }

    fn wrong(&self, _cx: &App) -> Vec<Refusal> {
        Vec::new()
    }

    fn field(&self, _name: &str, _cx: &App) -> Option<FocusHandle> {
        None
    }

    fn mark(&self, _cx: &mut Context<Self>) {}

    fn filled(&self, cx: &App) -> SetOffers {
        let shares = self.switches.as_ref().map(|(_, shares)| shares);
        SetOffers {
            meta_may: Some(MetaMay::from(self.allowed(cx))),
            share_taps: shares.map(|shares| shares.read(cx).is_on()),
            ..SetOffers::default()
        }
    }

    fn changes(&self, cx: &App) -> Option<SetOffers> {
        let was = self.offers.as_ref()?;
        let filled = self.filled(cx);
        let same = self.allowed(cx) == was.changes && filled.share_taps == Some(was.shares_taps);
        (!same).then_some(filled)
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.frame.back(cx);
    }
}

impl PlaceView for OffersView {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let offers = self.offers.as_ref();
        match offers.is_some_and(|offers| offers.terms_accepted_at.is_some()) {
            true => self.save_button("Save", false, cx),
            false => Vec::new(),
        }
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Offers) {
            self.read(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        std::mem::take(&mut self.connects)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        (self.progress.is_saving() || self.asking.is_some()).then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.progress.why()
    }
}

/// One line of the settings: what it is, how it stands, and what can be done about it.
fn row(
    title: &'static str,
    stands: Option<SharedString>,
    control: Option<AnyElement>,
    cx: &App,
) -> Div {
    let stands = stands.map(|words| div().text_color(cx.theme().colors.soft).child(words));
    let words = div().flex_1().min_w_0().line_height(px(20.0));
    div()
        .col_span(4)
        .flex()
        .items_center()
        .min_h(px(30.0))
        .child(
            words
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .children(stands),
        )
        .children(control)
}

impl OffersView {
    /// What Meta may change, each with its switch.
    fn by_meta(&self, switches: &[Entity<Switch>; 6], cx: &App) -> Div {
        let switches = CHANGES.iter().zip(switches).map(|((name, _), switch)| {
            div()
                .flex()
                .items_center()
                .min_h(px(30.0))
                .child(div().flex_1().min_w_0().child(*name))
                .child(switch.clone())
        });
        let changes = FormCell::new("Automatic changes by Meta").columns(4).child(
            div()
                .grid()
                .grid_cols(2)
                .gap_x(px(40.0))
                .gap_y(px(4.0))
                .children(switches),
        );
        form_section(true, cx).child(changes)
    }

    /// What else there is to offers, each with how it stands.
    fn service(&self, offers: &Offers, shares: &Entity<Switch>, cx: &mut Context<Self>) -> Div {
        let (signed, button) = match &offers.agreement {
            Agreement::None => ("Needs an agreement with Meta".to_string(), Some("Sign")),
            Agreement::Waiting { name, .. } => {
                (format!("Waiting for {name} to sign"), Some("Open"))
            }
            Agreement::Signed { name, at } => {
                let day = When::at(*at).full_date();
                (format!("Agreement signed by {name} on {day}"), None)
            }
        };
        let sign = button.map(|words| {
            let button = self
                .frame
                .opens("offers-sign", words, Place::PriceAgreement);
            button.plain().into_any_element()
        });
        let chooses = match offers.meta_chooses {
            true => "On",
            false => "Meta hasn't turned this on for your business yet.",
        };
        let shares = shares.clone().into_any_element();
        let website = self.website(offers, cx);
        form_section(false, cx)
            .child(row(
                "Share reads and taps with Meta",
                None,
                Some(shares),
                cx,
            ))
            .child(website)
            .child(row("Highest price", Some(signed.into()), sign, cx))
            .child(row(
                "Campaigns where Meta chooses the people",
                Some(chooses.into()),
                None,
                cx,
            ))
    }
}

impl Render for OffersView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let (Some(offers), Some((switches, shares))) = (self.offers.clone(), self.switches.clone())
        else {
            return row;
        };
        let sections = match offers.terms_accepted_at {
            Some(_) => vec![
                self.by_meta(&switches, cx),
                self.service(&offers, &shares, cx),
            ],
            None => vec![self.terms(cx)],
        };
        row.child(form_page().children(sections))
            .child(self.example.clone())
    }
}
