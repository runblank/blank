//! Changing a number with one of the functions of WhatsApp.

use blank_whatsapp::{Function, Refusal};
use gpui::Context;

use super::attempt::DID_NOT_WORK;
use crate::whatsapp::Frame;

/// Runs a function of WhatsApp. `then` hears everything that stood in its way, which is
/// nothing when it was done.
pub(in crate::whatsapp) fn run<F: Function, V: 'static>(
    frame: &Frame,
    with: &F::With,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<Refusal>, &mut Context<V>) + 'static,
) where
    F::Gives: Send + 'static,
{
    let store = frame.store().map(|store| store.read(cx));
    let done = store.and_then(|store| store.whatsapp_do::<F>(with, cx));
    cx.spawn(async move |this, cx| {
        let done = match done {
            Some(done) => done.await.ok(),
            None => None,
        };
        let mut refused = match done {
            Some(done) => done.refused,
            None => vec![Refusal::new(DID_NOT_WORK)],
        };
        refused.retain(|refusal| !refusal.warns);
        this.update(cx, |this, cx| then(this, refused, cx)).ok();
    })
    .detach();
}
