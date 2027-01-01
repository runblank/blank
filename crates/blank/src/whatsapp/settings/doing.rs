//! Changing a number by the name of the function that does it.

use blank_core::Json;
use blank_protocol::{call, whatsapp::DoOf};
use blank_whatsapp::Refusal;
use gpui::Context;

use super::attempt::DID_NOT_WORK;
use crate::whatsapp::Frame;

/// Runs a function of WhatsApp by its name. `then` hears everything that stood in its way,
/// which is nothing when it was done.
pub(super) fn run<V: 'static>(
    frame: &Frame,
    name: &str,
    with: Json,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<Refusal>, &mut Context<V>) + 'static,
) {
    let asked = DoOf {
        name: name.to_string(),
        with,
    };
    let done = frame
        .store()
        .and_then(|store| store.read(cx).whatsapp_ask::<call::WhatsAppDo>(asked, cx));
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
