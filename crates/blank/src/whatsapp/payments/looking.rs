//! Reading the accounts again and again while somebody is at Meta or a payment company to get
//! one going. That goes on when the page with the accounts is closed.

use std::time::Duration;

use blank_protocol::{Nothing, call};
use gpui::{App, Entity, Global, Task};

use crate::store::Store;

/// How often the accounts are read again, and how many times at most, which is a quarter of an
/// hour.
const LOOKS_EVERY: Duration = Duration::from_secs(5);
const LOOKS: usize = 180;

/// It is done once at a time, also with the page open in two windows.
struct Looking {
    _task: Task<()>,
}

impl Global for Looking {}

/// Begins to look, or begins anew. Ends once all accounts can take payments. Whoever shows them
/// hears what is different from the store.
pub(super) fn look_again(store: &Entity<Store>, cx: &mut App) {
    let world = store.read(cx).world();
    let store = store.downgrade();
    let task = cx.spawn(async move |cx| {
        for _ in 0..LOOKS {
            cx.background_executor().timer(LOOKS_EVERY).await;
            let asked = store.read_with(cx, |store, cx| {
                let here = store.world() == world;
                here.then(|| store.whatsapp_ask::<call::WhatsAppPaymentAccounts>(Nothing {}, cx))
            });
            let Ok(Some(asked)) = asked else {
                return;
            };
            let told = match asked {
                Some(asked) => asked.await.ok(),
                None => None,
            };
            // Without a connection it is tried the next time.
            if let Some(told) = told
                && told.terms_accepted
                && told.accounts.iter().all(|account| account.active)
            {
                return;
            }
        }
    });
    cx.set_global(Looking { _task: task });
}
