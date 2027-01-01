//! Choosing a template for a form that lies under the dialog.

use std::rc::Rc;

use blank_whatsapp::Template;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable, IntoElement, Render, Subscription,
    Window, prelude::*,
};

use crate::whatsapp::{
    Frame, Place, PlaceView,
    parts::{ChooseFor, ChooserEvent, Dialog, TemplateChooser},
};

/// Takes the template that was chosen.
type Take = Rc<dyn Fn(Template, &mut App)>;

/// The dialog in which one template is chosen and not sent.
pub struct PickTemplate {
    frame: Frame,
    why: ChooseFor,
    take: Option<Take>,
    /// Made when it is first drawn, because it belongs to a window.
    chooser: Option<(Entity<TemplateChooser>, Subscription)>,
    focus: FocusHandle,
}

impl PickTemplate {
    pub fn new(why: ChooseFor, frame: Frame, cx: &mut Context<Self>) -> Self {
        Self {
            frame,
            why,
            take: None,
            chooser: None,
            focus: cx.focus_handle(),
        }
    }

    /// Opens the dialog. `take` hears which template was taken.
    pub fn open(
        why: ChooseFor,
        frame: &Frame,
        take: impl Fn(Template, &mut App) + 'static,
        cx: &mut App,
    ) {
        let dialog = cx.new(|cx| Self {
            take: Some(Rc::new(take)),
            ..Self::new(why, frame.clone(), cx)
        });
        frame.open_dialog(Place::PickTemplate, dialog, cx);
    }

    fn make(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let why = self.why.clone();
        let chooser = cx.new(|cx| TemplateChooser::of_store(why, &store, window, cx));
        let heard = cx.subscribe(&chooser, |this, _, event, cx| {
            this.frame.close_dialog(cx);
            if let (ChooserEvent::Taken(taken), Some(take)) = (event, this.take.clone()) {
                let template = taken.template.clone();
                cx.defer(move |cx| take(template, cx));
            }
        });
        if self.focus.is_focused(window) {
            let focus = chooser.focus_handle(cx);
            window.focus(&focus, cx);
        }
        self.chooser = Some((chooser, heard));
    }
}

impl PlaceView for PickTemplate {
    fn keyboard(&self, cx: &App) -> Option<FocusHandle> {
        let chooser = self.chooser.as_ref();
        let inside = chooser.map(|(chooser, _)| chooser.focus_handle(cx));
        Some(inside.unwrap_or_else(|| self.focus.clone()))
    }
}

impl Render for PickTemplate {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.chooser.is_none() {
            self.make(window, cx);
        }
        let drawn: AnyElement = match &self.chooser {
            Some((chooser, _)) => chooser.clone().into_any_element(),
            None => {
                let frame = self.frame.clone();
                let close = move |_: &mut Window, cx: &mut App| frame.close_dialog(cx);
                Dialog::new("Choose a template", &self.focus, close).into_any_element()
            }
        };
        drawn
    }
}
