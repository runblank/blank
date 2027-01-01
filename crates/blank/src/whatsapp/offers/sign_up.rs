//! One sign-up link beside the list: its address, its code and what people see who open it.

use blank_protocol::whatsapp::{Part, SignupLink, WhatsAppNews};
use blank_ui::{
    Button,
    sizes::CONTROL_HEIGHT,
    whatsapp::{Phone, Said, SignUp},
};
use blank_whatsapp::{Content, QrCode, SaveSignupLink, rules::links::PROMO_CODE};
use gpui::{
    App, Context, Div, Entity, IntoElement, MouseDownEvent, Render, SharedString, Task, Window,
    div, prelude::*, px,
};

use super::sign_ups::stands;
use crate::{
    list_choices::grouped,
    whatsapp::{
        Frame, Place, PlaceView,
        links::{
            address::Address,
            code::code_box,
            one::{read_one, read_shown_name},
        },
        offers::sign_ups::SignUps,
        parts::{Notice, SidePanel, phone, popup_frame, popup_under},
        write::send::run,
    },
};

/// What stands beside a link that is off.
const IS_OFF: &str = "This link is off. People who open it see an error in WhatsApp.";

/// The side panel of one sign-up link.
pub struct SignUpPanel {
    name: String,
    frame: Frame,
    link: Option<SignupLink>,
    /// The name customers see above a chat.
    business: String,
    address: Entity<Address>,
    /// The code of the address is open under its button.
    shows_code: bool,
    /// What was asked last was not done, and why.
    refused: Option<SharedString>,
    reading: Option<Task<()>>,
    naming: Option<Task<()>>,
    turning: Option<Task<()>>,
}

impl SignUpPanel {
    pub fn new(name: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            name,
            frame,
            link: None,
            business: String::new(),
            address: cx.new(|_| Address::default()),
            shows_code: false,
            refused: None,
            reading: None,
            naming: None,
            turning: None,
        };
        this.read(cx);
        this
    }

    /// Reads the link. One that is gone closes the panel.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, name) = (self.frame.clone(), self.name.clone());
        self.reading = read_one::<SignUps, _>(&frame, &name, cx, |this, link, cx| {
            let Some(link) = link else {
                return this.frame.close_side(cx);
            };
            let address = &this.address;
            address.update(cx, |address, cx| address.set(&link.address, cx));
            let (frame, number) = (this.frame.clone(), Some(link.number.clone()));
            this.naming = read_shown_name(&frame, number, cx, |this, business, cx| {
                this.business = business;
                cx.notify();
            });
            this.link = Some(link);
            cx.notify();
        });
    }

    /// Opens the sign-up for people, or closes it. The link itself stays.
    fn turn_on(&mut self, on: bool, cx: &mut Context<Self>) {
        let (Some(link), Some(store)) = (&self.link, self.frame.store()) else {
            return;
        };
        let with = SaveSignupLink {
            on,
            ..as_saved(link)
        };
        let run = run::<SaveSignupLink>(store, &with, cx);
        let asked = self.name.clone();
        self.refused = None;
        self.turning = Some(cx.spawn(async move |this, cx| {
            let refused = run.await.into_iter().next();
            this.update(cx, |this, cx| {
                this.turning = None;
                cx.notify();
                // Another link may show by now.
                if this.name == asked {
                    this.refused = refused.map(|refusal| refusal.why.into());
                    this.read(cx);
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn close_code(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        std::mem::take(&mut self.shows_code)
    }

    /// The button for the code of the address, with the code under it while it is open.
    fn code(&self, link: &SignupLink, cx: &mut Context<Self>) -> Div {
        let code = QrCode::of(&link.address);
        let button = Button::new("sign-up-code", "QR code")
            .plain()
            .disabled(code.is_none())
            .on_click(cx.listener(|this, _, _, cx| {
                this.shows_code = true;
                cx.notify();
            }));
        let code = code.filter(|_| self.shows_code).map(|code| {
            let popup = popup_frame(cx)
                .px(px(9.0))
                .pt(px(8.0))
                .pb(px(23.0))
                .child(code_box(&code, cx))
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    this.close_code(cx);
                }));
            popup_under(CONTROL_HEIGHT, popup)
        });
        div().relative().child(button).children(code)
    }
}

/// A link with everything in it as it stands, to save it with something changed.
pub(super) fn as_saved(link: &SignupLink) -> SaveSignupLink {
    let link = link.clone();
    SaveSignupLink {
        was: Some(link.name.clone()),
        name: link.name,
        number: link.number,
        sign_up_for: link.sign_up_for,
        message: link.message,
        code: link.code.unwrap_or_default(),
        save_in: link.save_in,
        privacy_policy: link.privacy_policy,
        on: link.on,
        website: link.website.unwrap_or_default(),
    }
}

/// The phone of somebody who opens the link, or who `signed` up already.
pub(super) fn sign_up_phone(business: &str, link: &SaveSignupLink, signed: bool) -> Phone {
    let phone = phone("sign-up-phone", business.to_string());
    if !signed {
        return phone.signs_up(SignUp {
            text: link.sign_up_for.clone(),
            website: link.website.clone(),
        });
    }
    let code = link.code.trim();
    let text = match code.is_empty() {
        true => link.message.clone(),
        false => link.message.replace(&format!("{{{{{PROMO_CODE}}}}}"), code),
    };
    phone.says([Said::SignedUp, Said::from(Content::Text { text })])
}

impl PlaceView for SignUpPanel {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::SignUpLink { name } = place else {
            return false;
        };
        if self.name != *name {
            self.name = name.clone();
            self.refused = None;
            self.shows_code = false;
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Links) {
            self.read(cx);
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) -> bool {
        self.close_code(cx)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.turning.as_ref().map(|_| &self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.refused.clone()
    }
}

impl Render for SignUpPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some(link) = &self.link else {
            return SidePanel::new(self.name.clone(), close);
        };
        let people = match link.signed_up {
            1 => format!("1 person in {}", link.save_in),
            many => format!("{} people in {}", grouped(many), link.save_in),
        };
        let mut panel = SidePanel::new(link.name.clone(), close)
            .mark(stands(link.on))
            .more(people);
        if !link.on {
            panel = panel.notice(Notice::new(IS_OFF));
        }
        if let Some(why) = &self.refused {
            panel = panel.notice(Notice::new(why.clone()));
        }
        let form = Place::SignUpForm {
            link: Some(link.name.clone()),
        };
        let busy = self.turning.is_some();
        let (words, on) = match link.on {
            true => ("Turn off", false),
            false => ("Turn on", true),
        };
        let edit = self.frame.opens("sign-up-edit", "Edit", form).plain();
        let turn = Button::new("sign-up-turn", words).plain().working(busy);
        let address = div().flex_none().mt(px(12.0)).mx(px(20.0));
        let phone = sign_up_phone(&self.business, &as_saved(link), false);
        panel
            .action(edit.disabled(busy))
            .action(turn.on_click(cx.listener(move |this, _, _, cx| this.turn_on(on, cx))))
            .action(self.code(link, cx))
            .child(address.child(self.address.clone()))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .justify_center()
                    .overflow_hidden()
                    .py(px(12.0))
                    .child(phone),
            )
    }
}
