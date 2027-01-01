//! One ad greeting beside the list: how it is put into an ad, and how it looks there.

use blank_protocol::whatsapp::{AdGreeting, Part, WhatsAppNews};
use blank_theme::ActiveTheme;
use blank_ui::{Button, TextStyles, whatsapp::Phone};
use blank_whatsapp::{Content, LinkKind, RemoveLink};
use gpui::{
    App, Context, Div, IntoElement, Render, SharedString, Task, Window, div, prelude::*, px,
};

use super::{
    one::{read_one, read_shown_name},
    rows::Greetings,
};
use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{Notice, NoticeSign, SidePanel, phone},
    write::send::run,
};

/// What a person does in Meta's Ads Manager to put the greeting into an ad.
const STEPS: [&str; 3] = [
    "In Ads Manager, open the ad and go to Message Template.",
    "Choose Partner App, then Blank.",
    "Choose this greeting, look at the preview and press Save.",
];

/// The side panel of one ad greeting.
pub struct GreetingPanel {
    name: String,
    frame: Frame,
    greeting: Option<AdGreeting>,
    /// The name customers see above the chat.
    business: String,
    reading: Option<Task<()>>,
    _reading_name: Option<Task<()>>,
    deleting: Option<Task<()>>,
    /// Why it wasn't deleted.
    refused: Option<SharedString>,
}

impl GreetingPanel {
    pub fn new(name: String, frame: Frame, cx: &mut Context<Self>) -> Self {
        let shown = read_shown_name(&frame, None, cx, |this: &mut Self, name, cx| {
            this.business = name;
            cx.notify();
        });
        let mut this = Self {
            name,
            frame,
            greeting: None,
            business: String::new(),
            reading: None,
            _reading_name: shown,
            deleting: None,
            refused: None,
        };
        this.read(cx);
        this
    }

    /// Reads the greeting. One that is gone closes the panel.
    fn read(&mut self, cx: &mut Context<Self>) {
        let (frame, name) = (self.frame.clone(), self.name.clone());
        self.reading = read_one::<Greetings, _>(&frame, &name, cx, |this, greeting, cx| {
            if greeting.is_none() {
                return this.frame.close_side(cx);
            }
            this.greeting = greeting;
            cx.notify();
        });
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store() else {
            return;
        };
        let asked = self.name.clone();
        let with = RemoveLink {
            kind: LinkKind::AdGreeting,
            name: asked.clone(),
        };
        let run = run::<RemoveLink>(store, &with, cx);
        self.refused = None;
        self.deleting = Some(cx.spawn(async move |this, cx| {
            let refused = run.await.into_iter().next();
            this.update(cx, |this, cx| {
                this.deleting = None;
                cx.notify();
                // Another greeting may show by now.
                if this.name == asked {
                    match refused {
                        None => this.frame.close_side(cx),
                        Some(refusal) => this.refused = Some(refusal.why.into()),
                    }
                }
            })
            .ok();
        }));
        cx.notify();
    }

    /// Adds the buttons to the panel. Meta lets nobody change what a running ad uses.
    fn actions(&self, panel: SidePanel, running: bool, cx: &mut Context<Self>) -> SidePanel {
        let busy = self.deleting.is_some();
        let form = Place::GreetingForm {
            greeting: Some(self.name.clone()),
        };
        let edit = self.frame.opens("greeting-edit", "Edit", form);
        let copy = Place::CopyGreeting {
            greeting: self.name.clone(),
        };
        let copy = self.frame.opens("greeting-copy", "Duplicate", copy);
        let delete = Button::new("greeting-delete", "Delete").plain();
        let delete = delete.on_click(cx.listener(|this, _, _, cx| this.delete(cx)));
        panel
            .action(edit.plain().disabled(running || busy))
            .action(copy.plain())
            .action(delete.disabled(running || busy))
    }
}

impl PlaceView for GreetingPanel {
    fn turn(&mut self, place: &Place, cx: &mut Context<Self>) -> bool {
        let Place::Greeting { name } = place else {
            return false;
        };
        if self.name != *name {
            self.name = name.clone();
            self.refused = None;
            self.read(cx);
        }
        true
    }

    fn heard(&mut self, news: &WhatsAppNews, cx: &mut Context<Self>) {
        if news.parts.contains(&Part::Links) && self.deleting.is_none() {
            self.read(cx);
        }
    }
}

impl Render for GreetingPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = self.frame.clone();
        let close = move |_: &mut Window, cx: &mut App| frame.close_side(cx);
        let Some(greeting) = self.greeting.clone() else {
            return SidePanel::new(self.name.clone(), close);
        };
        let running = greeting.ad_running;
        let mut panel = SidePanel::new(greeting.name, close);
        if let Some(why) = &self.refused {
            panel = panel.notice(Notice::new(why.clone()));
        }
        let stands = if running {
            let why = "A running ad uses this greeting. You can change or delete it once the ad \
                       has stopped.";
            let notice = Notice::new(why).sign(NoticeSign::Clock).narrow();
            div().mt(px(10.0)).child(notice)
        } else {
            steps(cx)
        };
        let phone = greeting_phone(
            &self.business,
            &greeting.text,
            &greeting.questions,
            &greeting.first_message,
        );
        self.actions(panel, running, cx)
            .child(stands.flex_none().mx(px(20.0)))
            .child(div().flex_1().min_h_0().py(px(12.0)).child(phone))
    }
}

/// The steps in Ads Manager, each with its number.
fn steps(cx: &App) -> Div {
    let steps = STEPS.iter().zip(1..).map(|(step, number)| {
        let number = div()
            .flex_none()
            .w(px(20.0))
            .text_color(cx.theme().colors.hint)
            .child(format!("{number}"));
        let step = div().flex_1().min_w_0().child(*step);
        div().flex().child(number).child(step)
    });
    div()
        .flex()
        .flex_col()
        .gap(px(9.0))
        .mt(px(14.0))
        .text_body()
        .line_height(px(19.0))
        .children(steps)
}

/// What a person sees first who comes from the ad.
pub fn greeting_phone(
    business: &str,
    text: &str,
    questions: &[String],
    first_message: &str,
) -> Phone {
    let text = text.trim().to_string();
    let says = (!text.is_empty()).then_some(Content::Text { text });
    phone("greeting-phone", business.to_string())
        .says(says)
        .questions(questions.iter().cloned())
        .typed(first_message.trim().to_string())
}
