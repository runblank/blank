//! Asking the workspace for what a place shows.

use blank_protocol::call::Method;
use gpui::{Context, Task};

use crate::whatsapp::Frame;

/// Asks one of the calls of WhatsApp. `then` hears the answer, as long as the task is kept: put
/// it where the next question for the same thing takes its place, so that an old answer never
/// comes after a new one. When nothing can be read, what was shown stays.
pub fn ask<M: Method, V: 'static>(
    frame: &Frame,
    with: M::Params,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, M::Answer, &mut Context<V>) + 'static,
) -> Option<Task<()>>
where
    M::Answer: Send + 'static,
{
    let asked = frame.store()?.read(cx).whatsapp_ask::<M>(with, cx)?;
    Some(cx.spawn(async move |this, cx| match asked.await {
        Ok(answer) => {
            this.update(cx, |this, cx| then(this, answer, cx)).ok();
        }
        Err(_) => tracing::warn!("{} could not be read", M::NAME),
    }))
}
