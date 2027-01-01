//! Submitting a template to Meta's review, and throwing it away.

use blank_whatsapp::{
    Function, Refusal, SaveTemplate, SavedTemplate, SubmitTemplate, Template, stops,
};
use gpui::{App, AsyncApp, Context, Entity, Task, prelude::*};

use super::{TemplateForm, draft::key_of};
use crate::{store::Store, whatsapp::Place};
/// What is said when nothing came back, or something nobody has words for.
fn did_not_work() -> Vec<Refusal> {
    vec![Refusal::new("That didn't work. Try again.")]
}

/// Runs one function. Gives what it gave, or what stood in the way.
pub fn run<F: Function>(
    store: &Store,
    with: &F::With,
    cx: &App,
) -> Task<Result<F::Gives, Vec<Refusal>>>
where
    F::Gives: Send + 'static,
{
    let asked = store.whatsapp_do::<F>(with, cx);
    cx.background_spawn(async move {
        let done = match asked {
            Some(asked) => asked.await.ok(),
            None => None,
        };
        let Some(done) = done else {
            return Err(did_not_work());
        };
        done.gave.ok_or_else(|| {
            let mut refused = done.refused;
            refused.retain(|refusal| !refusal.warns);
            if refused.is_empty() {
                refused = did_not_work();
            }
            refused
        })
    })
}

/// Saves a template and sends it to Meta. Gives it back with what is wrong when the workspace
/// found something that Meta would refuse.
pub async fn save_and_submit(
    store: &Entity<Store>,
    save: SaveTemplate,
    cx: &mut AsyncApp,
) -> Result<Option<SavedTemplate>, Vec<Refusal>> {
    let submit = SubmitTemplate {
        name: save.name.clone(),
        language: save.language.clone(),
    };
    let saved = store.update(cx, |store, cx| run::<SaveTemplate>(store, &save, cx));
    let saved = saved.await?;
    if stops(&saved.mistakes) {
        return Ok(Some(saved));
    }
    let sent = store.update(cx, |store, cx| run::<SubmitTemplate>(store, &submit, cx));
    sent.await.map(|_| None)
}

impl TemplateForm {
    /// Sends the template to Meta, or shows what is wrong with it.
    pub(super) fn submit(&mut self, cx: &mut Context<Self>) {
        if self.submitting.is_some() {
            return;
        }
        self.refused.clear();
        if self.mistakes.submit().is_some() {
            cx.notify();
            return;
        }
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let keeping = self.draft.hold();
        self.submitting = Some(cx.spawn(async move |this, cx| {
            if let Some(keeping) = keeping {
                keeping.await;
            }
            let to_send = this.update(cx, |this, _| {
                let template = this.to_send();
                (template.clone(), this.save_as(template))
            });
            let Ok((template, save)) = to_send else {
                return;
            };
            let key = key_of(&template);
            let submitted = save_and_submit(&store, save, cx).await;
            this.update(cx, |this, cx| {
                this.submitting = None;
                match submitted {
                    Ok(None) => this.frame.open(Place::Template { template: key }, cx),
                    Ok(Some(saved)) => this.sent_back(template, saved, cx),
                    Err(refused) => this.refused = refused,
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// The workspace found something the form could not know.
    fn sent_back(&mut self, sent: Template, saved: SavedTemplate, cx: &mut Context<Self>) {
        self.draft.saved(key_of(&sent), sent, saved.mistakes);
        self.take_over(saved.draft, cx);
    }
}
