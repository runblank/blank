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
    let asked = frame
        .store()
        .and_then(|store| store.read(cx).whatsapp_ask::<M>(with, cx));
    let Some(asked) = asked else {
        return;
    };
    cx.spawn(async move |this, cx| {
        if let Ok(answer) = asked.await {
            this.update(cx, |this, cx| then(this, answer, cx)).ok();
        }
    })
    .detach();
}
