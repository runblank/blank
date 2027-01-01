//! Choosing a template for a page that lies under the chooser.

use blank_core::Filter;
use gpui::{Context, SharedString, Subscription, Window, prelude::*};

use crate::whatsapp::{
    Frame, Place, TemplateKey,
    parts::{ChooseFor, ChooserEvent, Pictures, TemplateChooser},
};

/// Opens the chooser without the templates called `others_than`. `take` hears which one was
/// taken, as long as the subscription is kept.
pub fn pick_template<V: 'static>(
    frame: &Frame,
    (business, pictures): (SharedString, Pictures),
    others_than: Vec<String>,
    take: impl Fn(&mut V, TemplateKey, &mut Context<V>) + 'static,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Option<Subscription> {
    let store = frame.store()?.clone();
    let others = Filter {
        column: "other_than".to_string(),
        keep: others_than,
        from: None,
        to: None,
    };
    let why = ChooseFor {
        business,
        pictures: Some(pictures),
        only: vec![others],
        ..ChooseFor::default()
    };
    let chooser = cx.new(|cx| TemplateChooser::of_store(why, &store, window, cx));
    let under = frame.clone();
    let heard = cx.subscribe(&chooser, move |this, _, event, cx| {
        under.close_dialog(cx);
        if let ChooserEvent::Taken(taken) = event {
            let template = TemplateKey {
                name: taken.template.name.clone(),
                language: taken.template.language.clone(),
            };
            take(this, template, cx);
        }
    });
    let chat = String::new();
    frame.open_dialog(Place::ChooseTemplate { chat }, chooser, cx);
    Some(heard)
}
