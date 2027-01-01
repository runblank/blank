//! Asking the workspace for something and hearing the answer in a view.

use std::time::Duration;

use blank_protocol::call::Method;
use gpui::Context;

use crate::whatsapp::Frame;

/// How long after a try that failed Meta is asked again.
pub const TRY_AGAIN: Duration = Duration::from_secs(15);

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

/// Asks like [`ask`] for something that is read from Meta, again and again until it comes or
/// the view is gone.
pub fn ask_until_it_comes<M: Method, V: 'static>(
    frame: &Frame,
    with: M::Params,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, M::Answer, &mut Context<V>) + 'static,
) where
    M::Params: Clone,
    M::Answer: Send + 'static,
{
    let frame = frame.clone();
    cx.spawn(async move |this, cx| {
        loop {
            let asked = this.update(cx, |_, cx| {
                let store = frame.store()?;
                store.read(cx).whatsapp_ask::<M>(with.clone(), cx)
            });
            let Ok(asked) = asked else {
                return;
            };
            if let Some(asked) = asked
                && let Ok(answer) = asked.await
            {
                this.update(cx, |this, cx| then(this, answer, cx)).ok();
                return;
            }
            cx.background_executor().timer(TRY_AGAIN).await;
        }
    })
    .detach();
}
