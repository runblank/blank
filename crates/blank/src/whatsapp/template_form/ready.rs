//! One ready template beside the library.

use blank_protocol::{Nothing, call, whatsapp::ReadyTemplate as Ready};
use blank_whatsapp::ButtonKind;
use gpui::{Context, IntoElement, Render, Window, div, prelude::*, px};

use super::{
    asking::{ask, ask_until_it_comes},
    beside::business_name,
    draft::named,
};
use crate::whatsapp::{
    Frame, Place, PlaceView, TemplateStart,
    parts::{Notice, NoticeSign, SidePanel, template_phone},
};

/// Up to how many people a day Meta takes no template with a form.
const TOO_FEW_FOR_FORMS: u32 = 250;

/// The side panel of one ready template.
pub struct ReadyTemplate {
    name: String,
    frame: Frame,
    ready: Option<Ready>,
    /// The name customers see over the phone's chat.
    business: String,
    /// Meta lets the business use templates with a form. Missing until that was read.
    takes_forms: Option<bool>,
}

impl ReadyTemplate {
    pub fn new(name: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        ask::<call::WhatsAppAccount, _>(&frame, Nothing {}, cx, |this, account, cx| {
            if let Some(account) = account {
                this.business = business_name(&account);
                let people = account.people_a_day;
                this.takes_forms = Some(people.is_none_or(|most| most > TOO_FEW_FOR_FORMS));
                cx.notify();
            }
        });
        let asked = named(&name);
        ask_until_it_comes::<call::WhatsAppReadyTemplates, _>(
            &frame,
            asked,
            cx,
            |this, found, cx| {
                let mut rows = found.rows.into_iter();
                this.ready = rows.find(|ready| ready.template.name == this.name);
                cx.notify();
            },
        );
        Self {
            name,
            frame,
            ready: None,
            business: String::new(),
            takes_forms: None,
        }
    }
}

/// What it is for and for whom, such as "Payment reminder, Financial services".
fn about(ready: &Ready) -> String {
    let words = [&ready.use_case].into_iter().chain(&ready.industries);
    let words: Vec<&str> = words.map(String::as_str).collect();
    words.join(", ")
}

impl PlaceView for ReadyTemplate {}

impl Render for ReadyTemplate {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let panel = SidePanel::new(self.name.clone(), move |_, cx| frame.close_side(cx));
        let Some(ready) = &self.ready else {
            return panel;
        };
        let mut buttons = ready.template.buttons.iter();
        let has_form = buttons.any(|button| button.kind == ButtonKind::Flow);
        let refused = has_form && self.takes_forms == Some(false);
        let name = self.name.clone();
        let start = TemplateStart::Ready(name.clone());
        let take = self
            .frame
            .opens("use-ready", "Use", Place::UseReady { name })
            .disabled(has_form && self.takes_forms != Some(true));
        let customize = self
            .frame
            .opens(
                "customize-ready",
                "Customize",
                Place::TemplateForm { start },
            )
            .plain();
        let phone = template_phone(
            "ready-phone",
            self.business.clone(),
            &ready.template,
            None,
            cx,
        );
        let mut panel = panel.more(about(ready));
        if refused {
            let words = "You can use templates with a form once Meta lets you write to more than \
                         250 people a day.";
            panel = panel.notice(Notice::new(words).sign(NoticeSign::Clock));
        }
        panel.action(take).action(customize).child(
            div()
                .flex_1()
                .min_h_0()
                .py(px(12.0))
                .overflow_hidden()
                .child(phone),
        )
    }
}
