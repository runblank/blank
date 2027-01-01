//! Signing in to a payment company, which somebody does in the browser.

use blank_client::open_in_browser;
use blank_protocol::{call::Method, whatsapp::DoneOr};
use blank_whatsapp::Refusal;
use gpui::{Context, Task};

use crate::whatsapp::{Frame, settings::attempt::DID_NOT_WORK};

/// Asks one of the calls that give the page to sign in on, and opens that page. There is none
/// for a UPI ID. `then` hears everything that stood in its way, which is nothing when it was
/// done, as long as the task is kept.
pub(super) fn sign_in<M: Method<Answer = DoneOr>, V: 'static>(
    frame: &Frame,
    with: M::Params,
    cx: &mut Context<V>,
    then: impl FnOnce(&mut V, Vec<Refusal>, &mut Context<V>) + 'static,
) -> Task<()> {
    let store = frame.store().map(|store| store.read(cx));
    let asked = store.and_then(|store| store.whatsapp_ask::<M>(with, cx));
    cx.spawn(async move |this, cx| {
        let answer = match asked {
            Some(asked) => asked.await.ok(),
            None => None,
        };
        let refused = match answer.map(|answer| (answer.done, answer.refused)) {
            Some((Some(done), _)) => {
                let page = done.get("address").and_then(|address| address.as_str());
                match page.map(open_in_browser) {
                    Some(Err(_)) => vec![Refusal::new(DID_NOT_WORK)],
                    _ => Vec::new(),
                }
            }
            Some((None, refused)) if !refused.is_empty() => refused,
            _ => vec![Refusal::new(DID_NOT_WORK)],
        };
        this.update(cx, |this, cx| then(this, refused, cx)).ok();
    })
}
