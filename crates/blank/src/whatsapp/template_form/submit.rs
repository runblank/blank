//! Submitting a template to Meta's review, and throwing it away.

use blank_protocol::{call, whatsapp::TemplateState};
use blank_whatsapp::{
    DeleteTemplate, Function, Refusal, SaveTemplate, SavedTemplate, SubmitTemplate, Template, stops,
};
use gpui::{App, AsyncApp, Context, Entity, Pixels, Task, Window, point, prelude::*, px};

use super::{
    TemplateForm,
    draft::{key_of, named},
    words::of_button,
};
use crate::{
    store::Store,
    whatsapp::{Place, TemplateKey},
};

/// How far under the top of the form a field stands that was brought into sight.
const ROOM_ABOVE: f32 = 24.0;
/// How high the first line of a button's fields is, with its labels.
const ROW_HEIGHT: f32 = 51.0;
/// A new button with less room under it than this is brought up, until it has the other.
const ROOM_UNDER_NEEDED: f32 = 70.0;
const ROOM_UNDER: f32 = 90.0;

/// What is said when nothing came back, or something nobody has words for.
pub fn did_not_work() -> Vec<Refusal> {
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

/// What became of a template that was to go to Meta.
pub enum Submitted {
    Sent,
    /// It is only a draft in the workspace so far, because of its own mistakes or because of
    /// what stood in the way.
    Kept(Box<SavedTemplate>, Vec<Refusal>),
}

/// Saves a template and sends it to Meta.
pub async fn save_and_submit(
    store: &Entity<Store>,
    save: SaveTemplate,
    cx: &mut AsyncApp,
) -> Result<Submitted, Vec<Refusal>> {
    let submit = SubmitTemplate {
        name: save.name.clone(),
        language: save.language.clone(),
    };
    let saved = store.update(cx, |store, cx| run::<SaveTemplate>(store, &save, cx));
    let saved = saved.await?;
    if stops(&saved.mistakes) {
        return Ok(Submitted::Kept(Box::new(saved), Vec::new()));
    }
    let sent = store.update(cx, |store, cx| run::<SubmitTemplate>(store, &submit, cx));
    Ok(match sent.await {
        Ok(_) => Submitted::Sent,
        Err(refused) => Submitted::Kept(Box::new(saved), refused),
    })
}

impl TemplateForm {
    /// Sends the template to Meta, or shows what is wrong with it.
    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.submitting.is_some() {
            return;
        }
        self.refused.clear();
        if self.mistakes.submit().is_some() {
            self.show_first(window, cx);
            return;
        }
        if self.on_its_way.is_some() {
            self.submit_due = true;
            cx.notify();
            return;
        }
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let keeping = self.draft.hold();
        self.submitting = Some(cx.spawn_in(window, async move |this, cx| {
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
            this.update_in(cx, |this, window, cx| {
                this.submitting = None;
                match submitted {
                    Ok(Submitted::Sent) => this.frame.open(Place::Template { template: key }, cx),
                    Ok(Submitted::Kept(saved, refused)) => {
                        this.say(refused);
                        this.sent_back(template, *saved, window, cx);
                    }
                    Err(refused) => this.say(refused),
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Says over the fields what stood in the way, and brings that into sight.
    fn say(&mut self, refused: Vec<Refusal>) {
        if !refused.is_empty() {
            self.scroll.set_offset(point(px(0.0), px(0.0)));
        }
        self.refused = refused;
    }

    /// The workspace found something the form could not know.
    fn sent_back(
        &mut self,
        sent: Template,
        saved: SavedTemplate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.saved(key_of(&sent), sent, saved.mistakes);
        self.take_over(saved.draft, cx);
        self.show_first(window, cx);
    }

    /// Brings the first field that has to be put right into sight, and holds it.
    pub(super) fn show_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.mistakes.first().and_then(|first| first.at.clone());
        cx.notify();
        if let Some(at) = first {
            self.go_to(at, Self::scroll_to, window, cx);
        }
    }

    /// Brings the field at `at` into sight and holds it, once it is drawn. `scroll` takes how
    /// far down in the window it stands.
    pub(super) fn go_to(
        &mut self,
        at: String,
        scroll: fn(&Self, Pixels),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        // The next frame draws it, so its place is known in the one after that.
        cx.on_next_frame(window, move |_, window, cx| {
            cx.on_next_frame(window, move |this, window, cx| {
                this.hold(&at, scroll, window, cx);
            });
        });
    }

    fn hold(
        &mut self,
        at: &str,
        scroll: fn(&Self, Pixels),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A sample stands among the others.
        let sample = at
            .strip_prefix("header_samples.")
            .map(|name| format!("header:{name}"))
            .or_else(|| at.strip_prefix("samples.").map(ToString::to_string));
        let place = if sample.is_some() { "samples" } else { at };
        let down = self.places.borrow().get(place).copied();
        if let Some(down) = down {
            scroll(self, down);
        }
        if let Some(sample) = sample {
            if let Some((fields, _)) = &self.samples {
                fields.update(cx, |fields, cx| fields.hold(&sample, window, cx));
            }
        } else if let Some((field, _)) = self.fields.get(at).filter(|_| !self.is_fixed(at)) {
            let focus = field.focus(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Whether `at` is the text of a button whose words are Meta's own.
    fn is_fixed(&self, at: &str) -> bool {
        let mut buttons = self.template.buttons.iter().enumerate();
        buttons.any(|(place, button)| {
            button.kind.own_text().is_some() && of_button(place, "text") == at
        })
    }

    /// Scrolls so that what stands at `down` is at the top.
    fn scroll_to(&self, down: Pixels) {
        self.scroll_by(down - self.scroll.bounds().top() - px(ROOM_ABOVE));
    }

    /// Scrolls so far that the row of a button at `down` can be seen, when it can't.
    pub(super) fn scroll_to_row(&self, down: Pixels) {
        let under = down + px(ROW_HEIGHT) - self.scroll.bounds().bottom();
        if under + px(ROOM_UNDER_NEEDED) > px(0.0) {
            self.scroll_by(under + px(ROOM_UNDER));
        }
    }

    fn scroll_by(&self, way: Pixels) {
        let now = self.scroll.offset();
        let most = -self.scroll.max_offset().y;
        let top = (now.y - way).clamp(most, px(0.0));
        self.scroll.set_offset(point(now.x, top));
    }

    /// Throws away what was written here.
    pub(super) fn discard(&mut self, cx: &mut Context<Self>) {
        self.frame.open(Place::Templates, cx);
        let keeping = self.draft.hold();
        let Some(store) = self.frame.store().cloned() else {
            return;
        };
        let opened = self.opened.take();
        let now = self.draft.key.clone();
        if keeping.is_none() && opened.as_ref() == Some(&self.draft.kept) {
            return;
        }
        cx.spawn(async move |_, cx| {
            let kept = match keeping {
                Some(keeping) => keeping.await,
                None => None,
            };
            let Some(now) = kept.or(now) else {
                return;
            };
            match opened {
                Some(opened) => put_back(&store, now, opened, cx).await,
                None => throw_away(&store, now, cx).await,
            }
        })
        .detach();
    }
}

/// Saves a draft as it was before the form was opened.
async fn put_back(store: &Entity<Store>, now: TemplateKey, before: Template, cx: &mut AsyncApp) {
    let save = SaveTemplate {
        was: Some((now.name, now.language)),
        ..SaveTemplate::from_form(before)
    };
    let saved = store.update(cx, |store, cx| run::<SaveTemplate>(store, &save, cx));
    saved.await.ok();
}

/// Deletes a draft. Templates are deleted by their name alone, in all their languages, so it
/// stays when there is another one of its name.
async fn throw_away(store: &Entity<Store>, draft: TemplateKey, cx: &mut AsyncApp) {
    let same = named(&draft.name);
    let found = store.update(cx, |store, cx| {
        store.whatsapp_ask::<call::WhatsAppTemplates>(same, cx)
    });
    let found = match found {
        Some(found) => found.await.ok(),
        None => None,
    };
    let Some(found) = found.map(|page| page.list) else {
        return;
    };
    let mut same = found.rows.iter().filter(|row| row.name == draft.name);
    let all_read = found.total <= found.rows.len() as u64;
    let only = same.all(|row| row.language == draft.language && row.state == TemplateState::Draft);
    if !all_read || !only {
        return;
    }
    let delete = DeleteTemplate {
        names: vec![draft.name],
        language: Some(draft.language),
    };
    let deleted = store.update(cx, |store, cx| run::<DeleteTemplate>(store, &delete, cx));
    deleted.await.ok();
}
