//! The draft of a campaign. It is kept by itself while somebody writes.

use std::time::Duration;

use blank_whatsapp::{Refusal, SaveCampaign};
use gpui::{App, AsyncApp, Context, Entity, Task};

use super::{CampaignForm, written::Written};
use crate::{
    store::Store,
    whatsapp::{leaving::keep_trying, write::send::run},
};

/// How long after the last change a draft is kept.
const PAUSE: Duration = Duration::from_millis(700);
/// How long after it couldn't be kept or read it is tried again.
pub(super) const TRY_AGAIN: Duration = Duration::from_secs(5);

/// What a campaign is called that nobody gave a name.
pub const NO_NAME: &str = "No name";
/// How many numbers are tried behind a name that others have.
const MOST_NUMBERS: u32 = 50;

/// Saves a campaign when nobody can be asked for another name: while others have the name it
/// gets a number, such as `No name 2`. Gives what stood in the way.
pub async fn save_numbered(
    store: &Entity<Store>,
    save: &mut SaveCampaign,
    cx: &mut AsyncApp,
) -> Vec<Refusal> {
    let name = save.name.clone();
    let mut number = 1;
    loop {
        let refused = cx.update(|cx| run::<SaveCampaign>(store, save, cx)).await;
        if number == MOST_NUMBERS || !refused.iter().any(is_about_name) {
            return refused;
        }
        number += 1;
        save.name = format!("{name} {number}");
    }
}

/// Whether the name of the campaign is what stands in the way.
pub fn is_about_name(refusal: &Refusal) -> bool {
    refusal.at.as_deref() == Some("name")
}

/// The campaign as the workspace has it.
#[derive(Default)]
pub struct Draft {
    /// What it is called there. `None` while it isn't there.
    pub name: Option<String>,
    /// What is there.
    pub kept: Option<SaveCampaign>,
    /// The same as the form shows it.
    pub known: Option<Written>,
    /// The wait before it is kept.
    pause: Option<Task<()>>,
    /// Gives the name it has there, once it was kept.
    keeping: Option<Task<Option<String>>>,
    /// It was changed while it was being kept.
    again: bool,
    /// What the workspace didn't take, and why.
    refused: Option<(SaveCampaign, Vec<Refusal>)>,
    /// The workspace couldn't be reached or couldn't write it. It is tried again.
    pub failed: bool,
}

impl Draft {
    /// The workspace has it as `written`, under the name that is in it. It is what stood in
    /// the `form`.
    pub fn is_kept(&mut self, written: SaveCampaign, form: Written) {
        self.name = Some(written.name.clone());
        self.known = Some(Written {
            name: written.name.clone(),
            ..form
        });
        self.kept = Some(written);
        self.refused = None;
        self.failed = false;
    }

    /// The workspace said no to `written`.
    pub fn is_refused(&mut self, written: SaveCampaign, why: Vec<Refusal>) {
        self.refused = Some((written, why));
        self.failed = false;
    }

    /// Whether it is being kept right now.
    pub fn is_busy(&self) -> bool {
        self.keeping.is_some()
    }

    /// Keeps nothing more by itself. Gives what is being kept right now.
    pub fn hold(&mut self) -> Option<Task<Option<String>>> {
        self.pause = None;
        self.again = false;
        self.keeping.take()
    }

    /// What is wrong with `name`, as far as only the workspace knows.
    pub fn wrong_name(&self, name: &str) -> Vec<Refusal> {
        let refused = self.refused.iter();
        let refused = refused.filter(|(written, _)| written.name == name.trim());
        let refused = refused.flat_map(|(_, why)| why);
        let of_name = refused.filter(|why| is_about_name(why));
        of_name.cloned().collect()
    }

    /// Whether `written` still has to be kept and may be taken.
    fn is_due(&self, written: &SaveCampaign) -> bool {
        let refused = self.refused.as_ref().map(|(refused, _)| refused);
        self.kept.as_ref() != Some(written) && refused != Some(written)
    }
}

impl CampaignForm {
    /// Keeps the draft once nothing was changed for a moment.
    pub(super) fn keep_soon(&mut self, cx: &mut Context<Self>) {
        self.keep_after(PAUSE, cx);
    }

    fn keep_after(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.draft.pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| {
                this.draft.pause = None;
                this.keep(cx);
            })
            .ok();
        }));
    }

    /// What has to be kept, when something has to be. A scheduled campaign stays as it is
    /// until somebody says what becomes of it.
    fn to_keep(&self) -> Option<SaveCampaign> {
        let written = self.written.save(None);
        let empty = written.name.is_empty();
        let due = self.draft.is_due(&written) && !self.scheduled && !empty;
        due.then_some(written)
    }

    fn keep(&mut self, cx: &mut Context<Self>) {
        if self.finishing.is_some() {
            return;
        }
        if self.draft.keeping.is_some() {
            self.draft.again = true;
            return;
        }
        let Some(written) = self.to_keep() else {
            self.draft.failed = false;
            cx.notify();
            return;
        };
        let Some(store) = self.frame.store() else {
            return;
        };
        let save = SaveCampaign {
            was: self.draft.name.clone(),
            ..written.clone()
        };
        let form = self.written.clone();
        let asked = store.read(cx).whatsapp_do::<SaveCampaign>(&save, cx);
        self.draft.keeping = Some(cx.spawn(async move |this, cx| {
            let done = match asked {
                Some(asked) => asked.await.ok(),
                None => None,
            };
            let gave = done.as_ref().is_some_and(|done| done.gave.is_some());
            let name = gave.then(|| written.name.clone());
            this.update(cx, |this, cx| {
                this.draft.keeping = None;
                match done {
                    Some(done) if done.gave.is_some() => this.draft.is_kept(written, form),
                    // What is wrong with a field can only be put right there.
                    Some(done) if done.refused.iter().any(|why| why.at.is_some()) => {
                        this.draft.is_refused(written, done.refused);
                    }
                    _ => {
                        this.draft.failed = true;
                        this.keep_after(TRY_AGAIN, cx);
                    }
                }
                cx.notify();
                if std::mem::take(&mut this.draft.again) {
                    this.keep(cx);
                }
            })
            .ok();
            name
        }));
    }

    /// Nobody looks at the form any more: what was changed last is kept too, also without a
    /// name or with one that others have.
    pub(super) fn left(&mut self, cx: &mut App) {
        if self.scheduled || self.done || self.written == self.begun {
            return;
        }
        let mut written = self.written.save(None);
        if written.name.is_empty() {
            written.name = NO_NAME.to_string();
        }
        let Some(store) = self
            .frame
            .store()
            .filter(|_| self.draft.kept.as_ref() != Some(&written))
        else {
            return;
        };
        let (store, world) = (store.clone(), self.frame.world());
        written.was = self.draft.name.clone();
        let keeping = self.draft.hold();
        cx.spawn(async move |cx| {
            // What is being kept right now comes first, and may give it another name.
            if let Some(keeping) = keeping
                && let Some(name) = keeping.await
            {
                written.was = Some(name);
            }
            keep_trying((&store, world), cx, async |cx| {
                let refused = save_numbered(&store, &mut written.clone(), cx).await;
                refused.is_empty() || refused.iter().any(|why| why.at.is_some())
            })
            .await;
        })
        .detach();
    }
}
