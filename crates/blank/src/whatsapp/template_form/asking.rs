//! Asking the workspace for something and hearing the answer in a view.

use blank_protocol::call::Method;
use gpui::Context;

use crate::whatsapp::Frame;

/// Asks one of the calls of WhatsApp. `then` hears the answer. Nothing happens when none comes:
/// what was shown stays.
pub fn ask<M: Method, V: 'static>(
    frame: &Frame,
    with: M::Params,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, M::Answer, &mut Context<V>) + 'static,
) where
    M::Answer: Send + 'static,
{
    try_to_ask::<M, V>(frame, with, cx, |this, answer, cx| {
        if let Some(answer) = answer {
            then(this, answer, cx);
        }
    });
}

/// Asks like [`ask`]. `then` hears also that it couldn't be answered, as `None`.
pub fn try_to_ask<M: Method, V: 'static>(
    frame: &Frame,
    with: M::Params,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Option<M::Answer>, &mut Context<V>) + 'static,
) where
    M::Answer: Send + 'static,
{
    let asked = frame
        .store()
        .and_then(|store| store.read(cx).whatsapp_ask::<M>(with, cx));
    let Some(asked) = asked else {
        return;
    };
    cx.spawn(async move |this, cx| {
        let answer = asked.await.ok();
        this.update(cx, |this, cx| then(this, answer, cx)).ok();
    })
    .detach();
}
