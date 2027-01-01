//! Running a function for somebody who wrote something, and what stood in its way.

use blank_whatsapp::{Function, Refusal, stops};
use gpui::{App, AppContext, Entity, Task};

use crate::store::Store;

/// What is said when nothing came back, or something nobody has words for.
pub fn did_not_work() -> Refusal {
    Refusal::new("That didn't work. Try again.")
}

/// Runs one function. Gives what stood in the way, and nothing when it was done.
pub fn run<F: Function>(store: &Entity<Store>, with: &F::With, cx: &App) -> Task<Vec<Refusal>>
where
    F::Gives: Send + 'static,
{
    let asked = store.read(cx).whatsapp_do::<F>(with, cx);
    cx.background_spawn(async move {
        let done = match asked {
            Some(asked) => asked.await.ok(),
            None => None,
        };
        match done {
            Some(done) if done.gave.is_some() => Vec::new(),
            Some(done) if stops(&done.refused) => {
                let refused = done.refused.into_iter();
                refused.filter(|refusal| !refusal.warns).collect()
            }
            _ => vec![did_not_work()],
        }
    })
}
