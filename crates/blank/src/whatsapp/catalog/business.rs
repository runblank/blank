//! What the law wants customers to see of the business.

use blank_protocol::{Nothing, call, whatsapp::BusinessDetails as Written};
use blank_theme::ActiveTheme;
use blank_ui::{PickListEvent, TextStyles, whatsapp::Page};
use blank_whatsapp::{Refusal, SetBusinessDetails, rules::selling::check_details};
use gpui::{
    AnyElement, App, Context, FocusHandle, IntoElement, Render, SharedString, Stateful,
    Subscription, Task, Window, div, prelude::*, px,
};

use super::business_fields::{BusinessFields, KIND};
use crate::whatsapp::{
    Frame, PlaceView,
    links::form::{Form, Progress},
    parts::{ask, form_page, phone, phone_side, tick_mark},
};

/// The form of the business details.
pub struct BusinessDetails {
    frame: Frame,
    /// What the business says now, once that is read.
    written: Option<Option<Written>>,
    progress: Progress,
    /// Made when the window first draws what the business says.
    fields: Option<(BusinessFields, Vec<Subscription>)>,
    _reading: Option<Task<()>>,
}

impl BusinessDetails {
    pub fn new(frame: Frame, cx: &mut Context<Self>) -> Self {
        let came = |this: &mut Self, written, cx: &mut Context<Self>| {
            this.written = Some(written);
            cx.notify();
        };
        let reading = ask::<call::WhatsAppBusinessDetails, _>(&frame, Nothing {}, cx, came);
        Self {
            frame,
            written: None,
            progress: Progress::default(),
            fields: None,
            _reading: reading,
        }
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(written) = &self.written else {
            return;
        };
        let fields = BusinessFields::new(written.as_ref(), window, cx);
        let texts = fields.texts.iter().map(|(name, field)| {
            let name = *name;
            cx.subscribe(field, move |this, field, event, cx| {
                let filled = !field.read(cx).text(cx).is_empty();
                this.touched(name, filled, *event, cx);
            })
        });
        let mut heard: Vec<Subscription> = texts.collect();
        heard.push(
            cx.subscribe(&fields.kind, |this, _, event: &PickListEvent, cx| {
                if matches!(event, PickListEvent::Picked(_)) {
                    this.progress.mistakes.forget(KIND);
                    this.check(cx);
                }
            }),
        );
        self.fields = Some((fields, heard));
    }

    /// The box to tick when the business is registered.
    fn registered(&self, ticked: bool, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        div()
            .id("registered")
            .flex()
            .items_center()
            .gap(px(9.0))
            .h(px(26.0))
            .cursor_pointer()
            .text_body()
            .text_color(cx.theme().colors.ink)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some((fields, _)) = &mut this.fields {
                    fields.registered = !fields.registered;
                }
                cx.notify();
            }))
            .child(tick_mark(ticked, cx))
            .child("It is registered")
    }
}

impl Form for BusinessDetails {
    type Saves = SetBusinessDetails;

    fn frame(&self) -> &Frame {
        &self.frame
    }

    fn progress(&mut self) -> &mut Progress {
        &mut self.progress
    }

    fn made(&self) -> &Progress {
        &self.progress
    }

    fn wrong(&self, cx: &App) -> Vec<Refusal> {
        check_details(&self.filled(cx))
    }

    fn field(&self, name: &str, cx: &App) -> Option<FocusHandle> {
        self.fields.as_ref()?.0.focus(name, cx)
    }

    fn mark(&self, cx: &mut Context<Self>) {
        if let Some((fields, _)) = &self.fields {
            fields.mark(&self.progress.mistakes, cx);
        }
    }

    fn filled(&self, cx: &App) -> SetBusinessDetails {
        let fields = self.fields.as_ref();
        fields.map_or_else(SetBusinessDetails::default, |(fields, _)| fields.filled(cx))
    }

    fn saved(&mut self, cx: &mut Context<Self>) {
        self.frame.back(cx);
    }
}

impl PlaceView for BusinessDetails {
    fn buttons(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let off = self.fields.is_none();
        self.save_button("Save", off, cx)
    }

    fn waits(&self, _cx: &App) -> Option<&Frame> {
        self.progress.is_saving().then_some(&self.frame)
    }

    fn refused(&self, _cx: &App) -> Option<SharedString> {
        self.progress.why()
    }

    fn has_words(&self) -> bool {
        true
    }
}

impl Render for BusinessDetails {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fields.is_none() {
            self.make(window, cx);
        }
        let row = div().flex().flex_1().min_w_0().min_h_0();
        let Some((fields, _)) = &self.fields else {
            return row;
        };
        let ticked = fields.asks_registered(cx).then_some(fields.registered);
        let registered = ticked.map(|ticked| self.registered(ticked, cx));
        let mistakes = &self.progress.mistakes;
        let form = form_page()
            .child(fields.business(registered, mistakes, cx))
            .children(fields.people(mistakes, cx));
        // The page names the business itself, so nothing stands for it above.
        let phone = phone("business-phone", "").page(Page::Details(fields.shown(cx)));
        row.child(form).child(phone_side(phone, cx))
    }
}
